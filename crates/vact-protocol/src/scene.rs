use std::collections::{HashMap, HashSet};
use std::time::{SystemTime, UNIX_EPOCH};

use vact_core::{HierarchyNode, SemanticRole, TextRegion, VisualFeatures, VisualFlags};

use crate::{NodeType, SceneGraph, SceneNode, Viewport};

pub fn build_scene_graph(
    hierarchy: &[HierarchyNode],
    text_regions: &[TextRegion],
    viewport_width: u32,
    viewport_height: u32,
    seq: u64,
    active_window: Option<String>,
) -> SceneGraph {
    static EMPTY_FEATURES: std::sync::OnceLock<HashMap<u32, VisualFeatures>> =
        std::sync::OnceLock::new();
    let empty = EMPTY_FEATURES.get_or_init(HashMap::new);
    build_scene_graph_v2(
        hierarchy,
        text_regions,
        empty,
        viewport_width,
        viewport_height,
        [0, 0],
        1.0,
        seq,
        active_window,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn build_scene_graph_v2(
    hierarchy: &[HierarchyNode],
    text_regions: &[TextRegion],
    features: &HashMap<u32, VisualFeatures>,
    viewport_width: u32,
    viewport_height: u32,
    origin: [i32; 2],
    scale_factor: f32,
    seq: u64,
    active_window: Option<String>,
) -> SceneGraph {
    let text_map: HashMap<u32, &TextRegion> = text_regions.iter().map(|tr| (tr.id, tr)).collect();

    let viewport = Viewport::with_origin(
        origin[0],
        origin[1],
        viewport_width,
        viewport_height,
        scale_factor,
    );

    let timestamp_us = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_micros() as u64)
        .unwrap_or(0);

    let mut used_ids = HashSet::new();
    let mut max_id = 0u32;
    let root_nodes: Vec<SceneNode> = hierarchy
        .iter()
        .map(|node| convert_node(node, &text_map, features, origin, &mut used_ids, &mut max_id))
        .collect();

    let mut root = match root_nodes.len() {
        1 => root_nodes.into_iter().next().unwrap(),
        _ => {
            let mut virtual_root = SceneNode::container(
                0,
                [
                    origin[0],
                    origin[1],
                    origin[0].saturating_add(viewport_width as i32),
                    origin[1].saturating_add(viewport_height as i32),
                ],
            );
            virtual_root.children = root_nodes;
            virtual_root
        }
    };

    // Insert unassociated OCR lines under their smallest enclosing container so they are never dropped.
    let mut next_synth_id = max_id.saturating_add(1).max(1);
    for tr in text_regions {
        if used_ids.contains(&tr.id) || tr.text.trim().is_empty() {
            continue;
        }
        let synth_id = if tr.id > 0 && !used_ids.contains(&tr.id) {
            tr.id
        } else {
            while used_ids.contains(&next_synth_id) {
                next_synth_id = next_synth_id.saturating_add(1);
            }
            let id = next_synth_id;
            next_synth_id = next_synth_id.saturating_add(1);
            id
        };
        used_ids.insert(synth_id);

        let b = &tr.source_box;
        let bounds = [
            origin[0].saturating_add(b.x as i32),
            origin[1].saturating_add(b.y as i32),
            origin[0].saturating_add(b.right() as i32),
            origin[1].saturating_add(b.bottom() as i32),
        ];
        let mut ocr_node = classify_text_node(synth_id, bounds, tr, Vec::new());
        if let Some(feat) = features.get(&tr.id) {
            apply_visual_features(&mut ocr_node, feat);
        }

        if root.id != 0 && !bounds_contains(root.bounds, bounds) && !point_in_bounds(root.bounds, center_of(bounds)) {
            let old_root = std::mem::replace(
                &mut root,
                SceneNode::container(
                    0,
                    [
                        origin[0],
                        origin[1],
                        origin[0].saturating_add(viewport_width as i32),
                        origin[1].saturating_add(viewport_height as i32),
                    ],
                ),
            );
            root.children.push(old_root);
        }

        insert_under_smallest_container(&mut root, ocr_node);
    }

    SceneGraph::new(seq, timestamp_us, viewport, active_window, root)
}

fn convert_node(
    node: &HierarchyNode,
    text_map: &HashMap<u32, &TextRegion>,
    features: &HashMap<u32, VisualFeatures>,
    origin: [i32; 2],
    used_ids: &mut HashSet<u32>,
    max_id: &mut u32,
) -> SceneNode {
    used_ids.insert(node.id);
    if node.id > *max_id {
        *max_id = node.id;
    }

    let bbox = &node.bounds;
    let bounds = [
        origin[0].saturating_add(bbox.x as i32),
        origin[1].saturating_add(bbox.y as i32),
        origin[0].saturating_add(bbox.right() as i32),
        origin[1].saturating_add(bbox.bottom() as i32),
    ];

    let children: Vec<SceneNode> = node
        .children
        .iter()
        .map(|child| convert_node(child, text_map, features, origin, used_ids, max_id))
        .collect();

    let has_children = !children.is_empty();
    let mut scene_node = if let Some(tr) = text_map.get(&node.id) {
        classify_text_node(node.id, bounds, tr, children)
    } else {
        classify_untextured_node(node.id, bounds, bbox, has_children, children)
    };

    if let Some(feat) = features.get(&node.id) {
        apply_visual_features(&mut scene_node, feat);
    }

    scene_node
}

fn apply_visual_features(node: &mut SceneNode, feat: &VisualFeatures) {
    if feat.focused {
        node.focused = Some(true);
    }
    if feat.hovered {
        node.hovered = Some(true);
    }
    if feat.pressed {
        node.pressed = Some(true);
    }
    if feat.disabled {
        node.disabled = Some(true);
    }
    if feat.animating {
        node.animating = Some(true);
    }
    if feat.velocity != [0, 0] {
        node.velocity = Some(feat.velocity);
    }
    if feat.motion_energy > 0 {
        node.motion = Some(feat.motion_energy.min(255) as u8);
    }
    if feat.dhash != 0 && node.phash.is_none() {
        node.phash = Some(vact_core::phash::phash_to_hex(feat.dhash));
    }
    if feat.dominant_rgba != 0 && node.color.is_none() {
        let info = vact_core::color::color_info_from_rgba(feat.dominant_rgba);
        node.color = Some(info.name);
        node.color_hex = Some(info.hex);
    }
    if feat.inferred_input {
        node.node_type = NodeType::InputField;
        node.interactable = Some(true);
    } else if feat.flags.contains(VisualFlags::INTERACTABLE) && node.interactable.is_none() {
        node.interactable = Some(true);
    }
}

fn classify_text_node(
    id: u32,
    bounds: [i32; 4],
    tr: &TextRegion,
    children: Vec<SceneNode>,
) -> SceneNode {
    let text = tr.text.trim().to_string();
    let mut node = SceneNode::container(id, bounds);
    node.children = children;
    node.source = Some("ocr".to_string());

    match tr.role {
        SemanticRole::ButtonLabel => {
            node.node_type = NodeType::Button;
            node.label = Some(text);
            node.interactable = Some(true);
        }
        SemanticRole::InputValue => {
            node.node_type = NodeType::InputField;
            node.label = Some(text.clone());
            node.value = Some(text);
            node.interactable = Some(true);
        }
        SemanticRole::ListItem => {
            node.node_type = NodeType::List;
            node.label = Some(text);
        }
        SemanticRole::Heading | SemanticRole::BodyText | SemanticRole::GeneralText => {
            node.node_type = NodeType::Text;
            node.label = Some(text);
        }
    }
    node
}

fn classify_untextured_node(
    id: u32,
    bounds: [i32; 4],
    bbox: &vact_core::BoundingBox,
    has_children: bool,
    children: Vec<SceneNode>,
) -> SceneNode {
    let mut node = SceneNode::container(id, bounds);
    node.children = children;
    node.node_type = if has_children {
        NodeType::Container
    } else if is_icon_sized(bbox) {
        NodeType::Icon
    } else {
        NodeType::Image
    };
    node
}

fn bounds_contains(outer: [i32; 4], inner: [i32; 4]) -> bool {
    outer[0] <= inner[0] && outer[1] <= inner[1] && outer[2] >= inner[2] && outer[3] >= inner[3]
}

fn center_of(b: [i32; 4]) -> [i32; 2] {
    [(b[0] + b[2]) / 2, (b[1] + b[3]) / 2]
}

fn point_in_bounds(b: [i32; 4], pt: [i32; 2]) -> bool {
    pt[0] >= b[0] && pt[0] <= b[2] && pt[1] >= b[1] && pt[1] <= b[3]
}

fn bounds_area(b: [i32; 4]) -> i64 {
    let w = (b[2] - b[0]).max(0) as i64;
    let h = (b[3] - b[1]).max(0) as i64;
    w * h
}

fn insert_under_smallest_container(root: &mut SceneNode, child: SceneNode) {
    let target_bounds = child.bounds;
    let target_center = center_of(target_bounds);

    // Prefer full containment in a container/list; fall back to center containment, then root.
    if !try_insert_full(root, &child, target_bounds) {
        if !try_insert_center(root, &child, target_center) {
            root.children.push(child);
            return;
        }
    }

    fn try_insert_full(parent: &mut SceneNode, child: &SceneNode, tb: [i32; 4]) -> bool {
        let mut best_idx: Option<usize> = None;
        let mut best_area = i64::MAX;
        for (i, c) in parent.children.iter().enumerate() {
            if matches!(c.node_type, NodeType::Container | NodeType::List)
                && bounds_contains(c.bounds, tb)
            {
                let a = bounds_area(c.bounds);
                if a < best_area {
                    best_area = a;
                    best_idx = Some(i);
                }
            }
        }
        if let Some(idx) = best_idx {
            if !try_insert_full(&mut parent.children[idx], child, tb) {
                parent.children[idx].children.push(child.clone());
            }
            return true;
        }
        false
    }

    fn try_insert_center(parent: &mut SceneNode, child: &SceneNode, pt: [i32; 2]) -> bool {
        let mut best_idx: Option<usize> = None;
        let mut best_area = i64::MAX;
        for (i, c) in parent.children.iter().enumerate() {
            if matches!(c.node_type, NodeType::Container | NodeType::List)
                && point_in_bounds(c.bounds, pt)
            {
                let a = bounds_area(c.bounds);
                if a < best_area {
                    best_area = a;
                    best_idx = Some(i);
                }
            }
        }
        if let Some(idx) = best_idx {
            if !try_insert_center(&mut parent.children[idx], child, pt) {
                parent.children[idx].children.push(child.clone());
            }
            return true;
        }
        false
    }
}

pub fn enrich_scene_graph_colors(
    graph: &mut SceneGraph,
    bgra_data: &[u8],
    img_w: u32,
    img_h: u32,
) {
    if bgra_data.is_empty() || img_w == 0 || img_h == 0 {
        return;
    }
    let ox = graph.viewport.origin_x;
    let oy = graph.viewport.origin_y;
    enrich_node_color(&mut graph.root, bgra_data, img_w, img_h, ox, oy);
}

fn enrich_node_color(
    node: &mut SceneNode,
    bgra_data: &[u8],
    img_w: u32,
    img_h: u32,
    origin_x: i32,
    origin_y: i32,
) {
    if node.id > 0 {
        let lx1 = (node.bounds[0] - origin_x).max(0) as u32;
        let ly1 = (node.bounds[1] - origin_y).max(0) as u32;
        let lx2 = (node.bounds[2] - origin_x).max(0) as u32;
        let ly2 = (node.bounds[3] - origin_y).max(0) as u32;
        if lx2 > lx1 && ly2 > ly1 {
            let info = vact_core::color::analyze_region_color(
                bgra_data, img_w, img_h, lx1, ly1, lx2, ly2,
            );
            node.color = Some(info.name);
            node.color_hex = Some(info.hex);
        }
    }

    for child in &mut node.children {
        enrich_node_color(child, bgra_data, img_w, img_h, origin_x, origin_y);
    }
}

#[inline]
fn is_icon_sized(bbox: &vact_core::BoundingBox) -> bool {
    bbox.width <= 48 && bbox.height <= 48 && {
        let ar = bbox.aspect_ratio();
        ar >= 0.5 && ar <= 2.0
    }
}

pub fn print_scene_graph(graph: &SceneGraph) {
    println!(
        "── VACT/2.0 Scene Graph  seq={}  active_window={:?}  viewport={}×{}@{},{} ──",
        graph.seq,
        graph.active_window,
        graph.viewport.width,
        graph.viewport.height,
        graph.viewport.origin_x,
        graph.viewport.origin_y,
    );
    print_node(&graph.root, "", true);
}

fn print_node(node: &SceneNode, prefix: &str, is_last: bool) {
    let connector = if prefix.is_empty() {
        String::new()
    } else if is_last {
        format!("{}└─ ", prefix)
    } else {
        format!("{}├─ ", prefix)
    };

    let type_str = format!("{:?}", node.node_type);
    let label_str = match &node.label {
        Some(l) => format!("  label={:?}", l),
        None => String::new(),
    };
    let value_str = match &node.value {
        Some(v) => format!("  value={:?}", v),
        None => String::new(),
    };
    let interactive_str = if node.interactable == Some(true) {
        "  *interactive"
    } else {
        ""
    };

    println!(
        "{connector}[{type_str:<12}] id={id:<4}  bounds=[{x1}, {y1}, {x2}, {y2}]{label}{value}{interactive}",
        connector = connector,
        type_str = type_str,
        id = node.id,
        x1 = node.bounds[0],
        y1 = node.bounds[1],
        x2 = node.bounds[2],
        y2 = node.bounds[3],
        label = label_str,
        value = value_str,
        interactive = interactive_str,
    );

    let child_prefix = if prefix.is_empty() {
        String::new()
    } else if is_last {
        format!("{}   ", prefix)
    } else {
        format!("{}│  ", prefix)
    };

    let n = node.children.len();
    for (i, child) in node.children.iter().enumerate() {
        print_node(child, &child_prefix, i + 1 == n);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vact_core::{BoundingBox, HierarchyNode, OcrWord, SemanticRole, TextRegion, VisualFlags};

    fn leaf_node(id: u32, x: u32, y: u32, w: u32, h: u32) -> HierarchyNode {
        HierarchyNode {
            id,
            bounds: BoundingBox::new(id, x, y, w, h),
            depth: 0,
            children: vec![],
        }
    }

    fn parent_node(
        id: u32,
        x: u32,
        y: u32,
        w: u32,
        h: u32,
        children: Vec<HierarchyNode>,
    ) -> HierarchyNode {
        HierarchyNode {
            id,
            bounds: BoundingBox::new(id, x, y, w, h),
            depth: 0,
            children,
        }
    }

    fn text_region_with_role(
        id: u32,
        x: u32,
        y: u32,
        w: u32,
        h: u32,
        text: &str,
        role: SemanticRole,
    ) -> TextRegion {
        let bbox = BoundingBox::new(id, x, y, w, h);
        TextRegion {
            id: bbox.id,
            source_box: bbox,
            text: text.to_string(),
            words: vec![OcrWord::new(text, BoundingBox::new(0, x, y, w, h))],
            role,
        }
    }

    #[test]
    fn test_empty_hierarchy() {
        let sg = build_scene_graph(&[], &[], 1920, 1080, 1, None);
        assert_eq!(sg.root.id, 0);
        assert_eq!(sg.root.node_type, NodeType::Container);
        assert_eq!(sg.root.bounds, [0, 0, 1920, 1080]);
        assert!(sg.root.children.is_empty());
        assert_eq!(sg.seq, 1);
        assert_eq!(sg.viewport.width, 1920);
        assert_eq!(sg.viewport.height, 1080);
        assert_eq!(sg.viewport.scale_factor, 1.0);
        assert_eq!(sg.protocol, "VACT/2.0");
    }

    #[test]
    fn test_single_root_no_text() {
        let nodes = vec![leaf_node(1, 0, 0, 1920, 1080)];
        let sg = build_scene_graph(&nodes, &[], 1920, 1080, 2, None);
        assert_eq!(sg.root.id, 1);
        assert_eq!(sg.root.node_type, NodeType::Image);
        assert!(sg.root.children.is_empty());
    }

    #[test]
    fn test_button_classification() {
        let nodes = vec![leaf_node(5, 100, 100, 80, 32)];
        let trs = vec![text_region_with_role(
            5,
            100,
            100,
            80,
            32,
            "Submit",
            SemanticRole::ButtonLabel,
        )];
        let sg = build_scene_graph(&nodes, &trs, 1920, 1080, 3, None);
        assert_eq!(sg.root.id, 5);
        assert_eq!(sg.root.node_type, NodeType::Button);
        assert_eq!(sg.root.label, Some("Submit".to_string()));
        assert_eq!(sg.root.interactable, Some(true));
        assert_eq!(sg.root.value, None);
    }

    #[test]
    fn test_input_field_classification() {
        let nodes = vec![leaf_node(7, 200, 300, 300, 28)];
        let trs = vec![text_region_with_role(
            7,
            200,
            300,
            300,
            28,
            "user@example.com",
            SemanticRole::InputValue,
        )];
        let sg = build_scene_graph(&nodes, &trs, 1920, 1080, 4, None);
        assert_eq!(sg.root.id, 7);
        assert_eq!(sg.root.node_type, NodeType::InputField);
        assert_eq!(sg.root.value, Some("user@example.com".to_string()));
    }

    #[test]
    fn test_heading_and_list_item() {
        let nodes = vec![leaf_node(9, 50, 50, 400, 40)];
        let trs = vec![text_region_with_role(
            9,
            50,
            50,
            400,
            40,
            "Account Settings",
            SemanticRole::Heading,
        )];
        let sg = build_scene_graph(&nodes, &trs, 1920, 1080, 5, None);
        assert_eq!(sg.root.node_type, NodeType::Text);

        let nodes2 = vec![leaf_node(11, 0, 100, 300, 24)];
        let trs2 = vec![text_region_with_role(
            11,
            0,
            100,
            300,
            24,
            "Inbox",
            SemanticRole::ListItem,
        )];
        let sg2 = build_scene_graph(&nodes2, &trs2, 1920, 1080, 6, None);
        assert_eq!(sg2.root.node_type, NodeType::List);
    }

    #[test]
    fn test_icon_vs_image_heuristic() {
        let sg_icon = build_scene_graph(&[leaf_node(20, 10, 10, 24, 24)], &[], 1920, 1080, 7, None);
        assert_eq!(sg_icon.root.node_type, NodeType::Icon);
        let sg_img = build_scene_graph(&[leaf_node(21, 0, 0, 400, 300)], &[], 1920, 1080, 8, None);
        assert_eq!(sg_img.root.node_type, NodeType::Image);
        let sg_wide = build_scene_graph(&[leaf_node(22, 0, 0, 100, 20)], &[], 1920, 1080, 9, None);
        assert_eq!(sg_wide.root.node_type, NodeType::Image);
    }

    #[test]
    fn test_multi_root_wrapping() {
        let nodes = vec![leaf_node(1, 0, 0, 400, 300), leaf_node(2, 500, 0, 400, 300)];
        let sg = build_scene_graph(&nodes, &[], 1920, 1080, 10, None);
        assert_eq!(sg.root.id, 0);
        assert_eq!(sg.root.bounds, [0, 0, 1920, 1080]);
        assert_eq!(sg.root.children.len(), 2);
    }

    #[test]
    fn test_bounds_and_negative_origin() {
        let nodes = vec![leaf_node(1, 100, 200, 300, 150)];
        let sg = build_scene_graph_v2(
            &nodes,
            &[],
            &HashMap::new(),
            1920,
            1080,
            [-1920, 0],
            1.5,
            11,
            None,
        );
        assert_eq!(sg.root.bounds, [-1820, 200, -1520, 350]);
        assert_eq!(sg.viewport.origin_x, -1920);
        assert_eq!(sg.viewport.scale_factor, 1.5);
    }

    #[test]
    fn test_standalone_ocr_inserted_into_smallest_container() {
        let inner = parent_node(2, 100, 100, 300, 200, vec![leaf_node(3, 120, 120, 24, 24)]);
        let outer = parent_node(1, 0, 0, 1920, 1080, vec![inner]);
        let standalone_tr = text_region_with_role(
            10001,
            150,
            150,
            120,
            24,
            "Unboxed Label",
            SemanticRole::GeneralText,
        );

        let sg = build_scene_graph(&[outer], &[standalone_tr], 1920, 1080, 1, None);
        let inner_node = sg.root.children.iter().find(|n| n.id == 2).unwrap();
        assert!(inner_node
            .children
            .iter()
            .any(|n| n.label.as_deref() == Some("Unboxed Label")));
    }

    #[test]
    fn test_visual_features_applied() {
        let nodes = vec![leaf_node(5, 50, 50, 200, 30)];
        let mut feats = HashMap::new();
        feats.insert(
            5,
            VisualFeatures {
                flags: VisualFlags::new(VisualFlags::FOCUSED | VisualFlags::HOVERED),
                focused: true,
                hovered: true,
                pressed: false,
                disabled: false,
                animating: true,
                scrollbar: false,
                velocity: [3, -2],
                motion_energy: 42,
                dhash: 0x0123456789abcdef,
                dominant_rgba: u32::from_le_bytes([0, 0, 255, 255]),
                inferred_input: true,
            },
        );

        let sg = build_scene_graph_v2(
            &nodes,
            &[],
            &feats,
            1920,
            1080,
            [0, 0],
            1.25,
            1,
            Some("Editor".into()),
        );
        assert_eq!(sg.root.node_type, NodeType::InputField);
        assert_eq!(sg.root.focused, Some(true));
        assert_eq!(sg.root.hovered, Some(true));
        assert_eq!(sg.root.animating, Some(true));
        assert_eq!(sg.root.velocity, Some([3, -2]));
        assert_eq!(sg.root.motion, Some(42));
        assert_eq!(sg.root.color.as_deref(), Some("blue"));
        assert_eq!(sg.root.phash.as_deref(), Some("0123456789abcdef"));
    }

    #[test]
    fn test_json_wire_format() {
        let nodes = vec![parent_node(
            1,
            0,
            0,
            1920,
            1080,
            vec![leaf_node(2, 100, 100, 80, 32)],
        )];
        let trs = vec![text_region_with_role(
            2,
            100,
            100,
            80,
            32,
            "Send",
            SemanticRole::ButtonLabel,
        )];
        let sg = build_scene_graph(&nodes, &trs, 1920, 1080, 42, Some("Discord".to_string()));
        let json = serde_json::to_string(&sg).unwrap();
        assert!(json.contains("\"VACT/2.0\""));
        assert!(json.contains("\"origin_x\":0"));
        assert!(json.contains("\"BUTTON\""));
        assert!(!json.contains("\"focused\""));
    }
}
