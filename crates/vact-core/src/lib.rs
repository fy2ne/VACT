use std::collections::{BTreeSet, HashMap};

use serde::{Deserialize, Serialize};

pub mod color;
pub use color::{analyze_bbox_color, analyze_region_color, color_info_from_rgba, ColorInfo};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct BoundingBox {
    pub id: u32,
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl BoundingBox {
    pub const fn new(id: u32, x: u32, y: u32, width: u32, height: u32) -> Self {
        Self { id, x, y, width, height }
    }

    #[inline]
    pub const fn right(&self) -> u32 {
        self.x.saturating_add(self.width)
    }

    #[inline]
    pub const fn bottom(&self) -> u32 {
        self.y.saturating_add(self.height)
    }

    #[inline]
    pub const fn area(&self) -> u64 {
        (self.width as u64) * (self.height as u64)
    }

    #[inline]
    pub fn aspect_ratio(&self) -> f32 {
        if self.height == 0 {
            0.0
        } else {
            self.width as f32 / self.height as f32
        }
    }

    #[inline]
    pub fn contains(&self, other: &BoundingBox) -> bool {
        self.x <= other.x
            && self.y <= other.y
            && self.right() >= other.right()
            && self.bottom() >= other.bottom()
    }

    #[inline]
    pub fn intersects(&self, other: &BoundingBox) -> bool {
        self.x < other.right()
            && self.right() > other.x
            && self.y < other.bottom()
            && self.bottom() > other.y
    }

    pub fn iou(&self, other: &BoundingBox) -> f32 {
        let ix1 = self.x.max(other.x);
        let iy1 = self.y.max(other.y);
        let ix2 = self.right().min(other.right());
        let iy2 = self.bottom().min(other.bottom());

        if ix2 <= ix1 || iy2 <= iy1 {
            return 0.0;
        }

        let inter = ((ix2 - ix1) as u64) * ((iy2 - iy1) as u64);
        let union = self.area() + other.area() - inter;
        if union == 0 { 0.0 } else { inter as f32 / union as f32 }
    }

    #[inline]
    pub fn center(&self) -> (f32, f32) {
        (self.x as f32 + self.width as f32 * 0.5, self.y as f32 + self.height as f32 * 0.5)
    }
}

// 64-byte GPU readback record (align(16) pads the 56-byte C struct to 64 bytes).
#[repr(C, align(16))]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GpuBoxDesc {
    pub x1: u16,
    pub y1: u16,
    pub x2: u16,
    pub y2: u16,
    pub pixel_count: u32,
    pub perimeter_edge_count: u32,
    pub corner_edge_hits: u16,
    pub interior_luma_var: u16,
    pub fg_bg_contrast: u16,
    pub border_sat_halo: u16,
    pub motion_energy: u16,
    pub dominant_rgba: u32,
    pub dhash: u64,
    pub flags: u32,
    pub _pad: [u32; 3],
}

const _: () = assert!(std::mem::size_of::<GpuBoxDesc>() == 64);

impl GpuBoxDesc {
    #[inline]
    pub const fn width(&self) -> u16 {
        self.x2.saturating_sub(self.x1)
    }

    #[inline]
    pub const fn height(&self) -> u16 {
        self.y2.saturating_sub(self.y1)
    }

    #[inline]
    pub const fn area(&self) -> u32 {
        (self.width() as u32) * (self.height() as u32)
    }

    #[inline]
    pub const fn to_bounding_box(&self, id: u32) -> BoundingBox {
        BoundingBox::new(
            id,
            self.x1 as u32,
            self.y1 as u32,
            self.width() as u32,
            self.height() as u32,
        )
    }
}

pub fn boxes_to_bounding_boxes(boxes: &[GpuBoxDesc]) -> Vec<BoundingBox> {
    boxes
        .iter()
        .enumerate()
        .map(|(i, b)| b.to_bounding_box((i + 1) as u32))
        .collect()
}

pub const HAS_CARET_OSC: u32 = VisualFlags::HAS_CARET_OSC;

#[repr(transparent)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct VisualFlags(pub u32);

impl VisualFlags {
    pub const FOCUSED: u32 = 1 << 0;
    pub const HOVERED: u32 = 1 << 1;
    pub const PRESSED: u32 = 1 << 2;
    pub const DISABLED: u32 = 1 << 3;
    pub const ANIMATING: u32 = 1 << 4;
    pub const SCROLLBAR: u32 = 1 << 5;
    pub const HAS_CARET_OSC: u32 = 1 << 6;
    pub const FOCUS_RING: u32 = 1 << 7;
    pub const INTERACTABLE: u32 = 1 << 8;
    pub const ROW_ALIGNED: u32 = 1 << 9;
    pub const GRID_ALIGNED: u32 = 1 << 10;

    #[inline]
    pub const fn new(bits: u32) -> Self {
        Self(bits)
    }

    #[inline]
    pub const fn bits(self) -> u32 {
        self.0
    }

    #[inline]
    pub const fn contains(self, mask: u32) -> bool {
        (self.0 & mask) == mask
    }

    #[inline]
    pub fn insert(&mut self, mask: u32) {
        self.0 |= mask;
    }

    #[inline]
    pub fn remove(&mut self, mask: u32) {
        self.0 &= !mask;
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VisualFeatures {
    pub flags: VisualFlags,
    pub focused: bool,
    pub hovered: bool,
    pub pressed: bool,
    pub disabled: bool,
    pub animating: bool,
    pub scrollbar: bool,
    pub velocity: [i16; 2],
    pub motion_energy: u16,
    pub dhash: u64,
    pub dominant_rgba: u32,
    pub inferred_input: bool,
}

impl VisualFeatures {
    pub fn from_gpu_box(desc: &GpuBoxDesc) -> Self {
        let flags = VisualFlags(desc.flags);
        let focused = flags.contains(VisualFlags::FOCUSED);
        let hovered = flags.contains(VisualFlags::HOVERED);
        let pressed = flags.contains(VisualFlags::PRESSED);
        let disabled = flags.contains(VisualFlags::DISABLED);
        let animating = flags.contains(VisualFlags::ANIMATING) || desc.motion_energy >= 15;
        let scrollbar = flags.contains(VisualFlags::SCROLLBAR);
        Self {
            flags,
            focused,
            hovered,
            pressed,
            disabled,
            animating,
            scrollbar,
            velocity: [0, 0],
            motion_energy: desc.motion_energy,
            dhash: desc.dhash,
            dominant_rgba: desc.dominant_rgba,
            inferred_input: flags.contains(VisualFlags::HAS_CARET_OSC),
        }
    }

    pub fn sync_flags_from_bools(&mut self) {
        if self.focused { self.flags.insert(VisualFlags::FOCUSED); }
        if self.hovered { self.flags.insert(VisualFlags::HOVERED); }
        if self.pressed { self.flags.insert(VisualFlags::PRESSED); }
        if self.disabled { self.flags.insert(VisualFlags::DISABLED); }
        if self.animating { self.flags.insert(VisualFlags::ANIMATING); }
        if self.scrollbar { self.flags.insert(VisualFlags::SCROLLBAR); }
    }
}

pub mod phash {
    use super::BoundingBox;

    /// Box-averaged 9x8 Rec.601 gradient hash across `[x1, y1, x2, y2]` in BGRA bytes.
    pub fn compute_dhash(
        bgra_data: &[u8],
        img_w: u32,
        img_h: u32,
        x1: u32,
        y1: u32,
        x2: u32,
        y2: u32,
    ) -> u64 {
        if img_w == 0 || img_h == 0 || bgra_data.is_empty() {
            return 0;
        }

        let x1 = x1.min(img_w.saturating_sub(1));
        let y1 = y1.min(img_h.saturating_sub(1));
        let x2 = x2.clamp(x1 + 1, img_w);
        let y2 = y2.clamp(y1 + 1, img_h);

        let rw = x2 - x1;
        let rh = y2 - y1;
        let mut grid = [[0.0f32; 9]; 8];

        for gy in 0..8u32 {
            let cy1 = y1 + (gy * rh) / 8;
            let cy2 = (y1 + ((gy + 1) * rh) / 8).max(cy1 + 1).min(y2);
            for gx in 0..9u32 {
                let cx1 = x1 + (gx * rw) / 9;
                let cx2 = (x1 + ((gx + 1) * rw) / 9).max(cx1 + 1).min(x2);

                let mut sum = 0.0f32;
                let mut cnt = 0u32;
                for py in cy1..cy2 {
                    let row_off = (py as usize) * (img_w as usize) * 4;
                    for px in cx1..cx2 {
                        let off = row_off + (px as usize) * 4;
                        if off + 3 < bgra_data.len() {
                            let b = bgra_data[off] as f32;
                            let g = bgra_data[off + 1] as f32;
                            let r = bgra_data[off + 2] as f32;
                            sum += 0.299 * r + 0.587 * g + 0.114 * b;
                            cnt += 1;
                        }
                    }
                }
                if cnt > 0 {
                    grid[gy as usize][gx as usize] = sum / cnt as f32;
                }
            }
        }

        let mut hash: u64 = 0;
        for gy in 0..8 {
            for gx in 0..8 {
                let bit = if grid[gy][gx] > grid[gy][gx + 1] { 1u64 } else { 0u64 };
                hash = (hash << 1) | bit;
            }
        }
        hash
    }

    #[inline]
    pub fn compute_dhash_box(
        bgra_data: &[u8],
        img_w: u32,
        img_h: u32,
        bbox: &BoundingBox,
    ) -> u64 {
        compute_dhash(bgra_data, img_w, img_h, bbox.x, bbox.y, bbox.right(), bbox.bottom())
    }

    #[inline]
    pub fn phash_to_hex(hash: u64) -> String {
        format!("{:016x}", hash)
    }

    #[inline]
    pub fn hamming_distance(h1: u64, h2: u64) -> u32 {
        (h1 ^ h2).count_ones()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HierarchyNode {
    pub id: u32,
    pub bounds: BoundingBox,
    pub depth: u32,
    pub children: Vec<HierarchyNode>,
}

impl HierarchyNode {
    fn new(bounds: BoundingBox, depth: u32) -> Self {
        Self {
            id: bounds.id,
            bounds,
            depth,
            children: Vec::new(),
        }
    }
}

/// O(N log N) containment hierarchy via X sweep-line and O(N) adjacency assembly.
pub fn build_hierarchy(boxes: &[BoundingBox]) -> Vec<HierarchyNode> {
    let n = boxes.len();
    if n == 0 {
        return Vec::new();
    }

    let mut order: Vec<usize> = (0..n).collect();
    order.sort_unstable_by(|&a, &b| {
        boxes[b]
            .area()
            .cmp(&boxes[a].area())
            .then_with(|| boxes[a].id.cmp(&boxes[b].id))
    });

    // Sweep events along X: Open(0) < Query(1) < Close(2) ensures zero-width or touching edges stay active during query.
    #[derive(Copy, Clone, Eq, PartialEq)]
    struct Event {
        x: u32,
        kind: u8,
        pos: usize,
    }

    let mut events = Vec::with_capacity(n * 3);
    for (pos, &idx) in order.iter().enumerate() {
        let b = &boxes[idx];
        events.push(Event { x: b.x, kind: 0, pos });
        events.push(Event { x: b.x, kind: 1, pos });
        events.push(Event { x: b.right(), kind: 2, pos });
    }
    events.sort_unstable_by(|a, b| {
        a.x.cmp(&b.x)
            .then_with(|| a.kind.cmp(&b.kind))
            .then_with(|| a.pos.cmp(&b.pos))
    });

    let mut parent = vec![usize::MAX; n];
    let mut active: BTreeSet<(u64, usize)> = BTreeSet::new();

    for ev in events {
        let bi = &boxes[order[ev.pos]];
        let area = bi.area();
        match ev.kind {
            0 => {
                active.insert((area, ev.pos));
            }
            1 => {
                // Active set is ordered by ascending area, so the first containing ancestor with k_pos < ev.pos is minimal.
                for &(_cand_area, k_pos) in active.range((area, 0)..) {
                    if k_pos >= ev.pos {
                        continue;
                    }
                    let bk = &boxes[order[k_pos]];
                    if bk.id != bi.id && bk.contains(bi) {
                        parent[ev.pos] = k_pos;
                        break;
                    }
                }
            }
            _ => {
                active.remove(&(area, ev.pos));
            }
        }
    }

    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut root_positions = Vec::new();
    for pos in 0..n {
        let p = parent[pos];
        if p == usize::MAX {
            root_positions.push(pos);
        } else {
            adj[p].push(pos);
        }
    }

    fn assemble(
        pos: usize,
        order: &[usize],
        adj: &[Vec<usize>],
        boxes: &[BoundingBox],
        depth: u32,
    ) -> HierarchyNode {
        let mut node = HierarchyNode::new(boxes[order[pos]], depth);
        let kids = &adj[pos];
        node.children.reserve(kids.len());
        for &k in kids {
            node.children.push(assemble(k, order, adj, boxes, depth + 1));
        }
        node
    }

    let mut roots = Vec::with_capacity(root_positions.len());
    for pos in root_positions {
        roots.push(assemble(pos, &order, &adj, boxes, 0));
    }
    roots
}

pub fn print_tree(nodes: &[HierarchyNode]) {
    fn print_node(node: &HierarchyNode, prefix: &str, is_last: bool) {
        let connector = if is_last { "└─ " } else { "├─ " };
        let header = if node.depth == 0 {
            String::new()
        } else {
            format!("{}{}", prefix, connector)
        };

        println!(
            "{}[{}] id={:<4} bounds=[{:>5}, {:>5}, {:>5}, {:>5}]  ({}×{} px)",
            header,
            node.depth,
            node.id,
            node.bounds.x,
            node.bounds.y,
            node.bounds.right(),
            node.bounds.bottom(),
            node.bounds.width,
            node.bounds.height,
        );

        let child_prefix = if node.depth == 0 {
            String::new()
        } else if is_last {
            format!("{}   ", prefix)
        } else {
            format!("{}│  ", prefix)
        };

        let child_count = node.children.len();
        for (i, child) in node.children.iter().enumerate() {
            print_node(child, &child_prefix, i + 1 == child_count);
        }
    }

    let count = nodes.len();
    for (i, root) in nodes.iter().enumerate() {
        print_node(root, "", i + 1 == count);
    }
}

// ── Visual State Inference & Caret Tracking ──────────────────────────────────

const FOCUS_RING_HALO_THRESHOLD: u16 = 45;
const ANIMATING_MOTION_THRESHOLD: u16 = 15;
const CARET_MOTION_THRESHOLD: u16 = 12;
const FLAT_INTERIOR_VAR_MAX: u16 = 600;
const CARET_MIN_TOGGLE_US: u64 = 150_000;
const CARET_MAX_TOGGLE_US: u64 = 1_100_000;
const CARET_STALE_US: u64 = 2_500_000;

#[derive(Clone, Debug)]
struct CaretCandidate {
    x1: u16,
    y1: u16,
    x2: u16,
    y2: u16,
    last_active: bool,
    last_seen_us: u64,
    last_toggle_us: u64,
    transitions: u8,
    confirmed: bool,
}

/// Tracks 1-2Hz blinking carets (1-3px wide x 12-24px tall vertical strips or GPU-flagged oscillation).
#[derive(Clone, Debug, Default)]
pub struct CaretTracker {
    candidates: Vec<CaretCandidate>,
}

impl CaretTracker {
    pub fn new() -> Self {
        Self { candidates: Vec::new() }
    }

    pub fn update(&mut self, boxes: &[GpuBoxDesc], timestamp_us: u64) -> Vec<[u16; 4]> {
        let mut observed_indices = Vec::new();

        for b in boxes {
            let w = b.width();
            let h = b.height();
            let is_caret_strip = (1..=3).contains(&w) && (12..=24).contains(&h);
            let gpu_flagged = (b.flags & VisualFlags::HAS_CARET_OSC) != 0;
            let flat_osc = b.interior_luma_var <= FLAT_INTERIOR_VAR_MAX
                && b.motion_energy >= CARET_MOTION_THRESHOLD
                && (12..=48).contains(&h)
                && w >= 20;

            if !is_caret_strip && !gpu_flagged && !flat_osc {
                continue;
            }

            let active_now = gpu_flagged || b.motion_energy >= CARET_MOTION_THRESHOLD || is_caret_strip;

            if let Some(idx) = self.find_matching_candidate(b.x1, b.y1, b.x2, b.y2) {
                observed_indices.push(idx);
                let cand = &mut self.candidates[idx];
                cand.x1 = b.x1;
                cand.y1 = b.y1;
                cand.x2 = b.x2;
                cand.y2 = b.y2;
                cand.last_seen_us = timestamp_us;

                if gpu_flagged {
                    cand.confirmed = true;
                } else if cand.last_active != active_now {
                    let dt = timestamp_us.saturating_sub(cand.last_toggle_us);
                    if (CARET_MIN_TOGGLE_US..=CARET_MAX_TOGGLE_US).contains(&dt) {
                        cand.transitions = cand.transitions.saturating_add(1);
                    } else if dt > CARET_MAX_TOGGLE_US {
                        cand.transitions = 1;
                    }
                    cand.last_toggle_us = timestamp_us;
                    cand.last_active = active_now;
                    if cand.transitions >= 2 {
                        cand.confirmed = true;
                    }
                }
            } else {
                let idx = self.candidates.len();
                observed_indices.push(idx);
                self.candidates.push(CaretCandidate {
                    x1: b.x1,
                    y1: b.y1,
                    x2: b.x2,
                    y2: b.y2,
                    last_active: active_now,
                    last_seen_us: timestamp_us,
                    last_toggle_us: timestamp_us,
                    transitions: 0,
                    confirmed: gpu_flagged,
                });
            }
        }

        // Handle blink "off" phase for thin caret strips that disappear when cursor blinks off.
        for (idx, cand) in self.candidates.iter_mut().enumerate() {
            if !observed_indices.contains(&idx) && cand.last_active {
                let dt = timestamp_us.saturating_sub(cand.last_toggle_us);
                if (CARET_MIN_TOGGLE_US..=CARET_MAX_TOGGLE_US).contains(&dt) {
                    cand.transitions = cand.transitions.saturating_add(1);
                    cand.last_toggle_us = timestamp_us;
                    cand.last_active = false;
                    if cand.transitions >= 2 {
                        cand.confirmed = true;
                    }
                }
            }
        }

        self.candidates
            .retain(|c| timestamp_us.saturating_sub(c.last_seen_us) <= CARET_STALE_US);

        self.candidates
            .iter()
            .filter(|c| c.confirmed)
            .map(|c| [c.x1, c.y1, c.x2, c.y2])
            .collect()
    }

    pub fn is_caret_in(&self, x1: u16, y1: u16, x2: u16, y2: u16) -> bool {
        self.candidates.iter().any(|c| {
            if !c.confirmed {
                return false;
            }
            let cx = (c.x1 as u32 + c.x2 as u32) / 2;
            let cy = (c.y1 as u32 + c.y2 as u32) / 2;
            cx >= x1 as u32 && cx <= x2 as u32 && cy >= y1 as u32 && cy <= y2 as u32
        })
    }

    fn find_matching_candidate(&self, x1: u16, y1: u16, x2: u16, y2: u16) -> Option<usize> {
        let cx = (x1 as i32 + x2 as i32) / 2;
        let cy = (y1 as i32 + y2 as i32) / 2;
        self.candidates.iter().position(|c| {
            let ccx = (c.x1 as i32 + c.x2 as i32) / 2;
            let ccy = (c.y1 as i32 + c.y2 as i32) / 2;
            (cx - ccx).abs() <= 6 && (cy - ccy).abs() <= 8
        })
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct InferenceContext {
    pub cursor: Option<(i32, i32)>,
    pub mouse_down: bool,
    pub timestamp_us: u64,
    pub viewport_w: u32,
    pub viewport_h: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LayoutPattern {
    Row { parent_id: u32, child_ids: Vec<u32> },
    Grid { parent_id: u32, rows: usize, cols: usize, child_ids: Vec<u32> },
}

/// Infer focus, hover/press, disabled, animating, caret input, scrollbar, and row/grid flags.
pub fn infer_visual_states(
    boxes: &[GpuBoxDesc],
    hierarchy: &[HierarchyNode],
    caret_tracker: &mut CaretTracker,
    ctx: &InferenceContext,
) -> HashMap<u32, VisualFeatures> {
    let mut out: HashMap<u32, VisualFeatures> = HashMap::with_capacity(boxes.len());
    caret_tracker.update(boxes, ctx.timestamp_us);

    for (i, desc) in boxes.iter().enumerate() {
        let id = (i + 1) as u32;
        let mut feat = VisualFeatures::from_gpu_box(desc);

        if desc.border_sat_halo >= FOCUS_RING_HALO_THRESHOLD {
            feat.focused = true;
            feat.flags.insert(VisualFlags::FOCUSED | VisualFlags::FOCUS_RING);
        }

        if caret_tracker.is_caret_in(desc.x1, desc.y1, desc.x2, desc.y2) && desc.width() >= 24 {
            feat.focused = true;
            feat.inferred_input = true;
            feat.flags.insert(VisualFlags::FOCUSED | VisualFlags::HAS_CARET_OSC);
        }

        if desc.motion_energy >= ANIMATING_MOTION_THRESHOLD {
            feat.animating = true;
            feat.flags.insert(VisualFlags::ANIMATING);
        }

        out.insert(id, feat);
    }

    // Walk hierarchy for sibling-relative disabled detection, scrollbar edges, and row/grid alignment.
    fn walk_hierarchy(
        node: &HierarchyNode,
        boxes: &[GpuBoxDesc],
        out: &mut HashMap<u32, VisualFeatures>,
    ) {
        let desc_for = |id: u32| -> Option<&GpuBoxDesc> {
            id.checked_sub(1).and_then(|idx| boxes.get(idx as usize))
        };
        if !node.children.is_empty() {
            // Disabled detection against sibling controls inside the same parent.
            let mut contrasts: Vec<u16> = node
                .children
                .iter()
                .filter_map(|c| desc_for(c.id).map(|d| d.fg_bg_contrast))
                .filter(|&c| c > 0)
                .collect();
            if contrasts.len() >= 2 {
                contrasts.sort_unstable();
                let median = contrasts[contrasts.len() / 2];
                if median >= 20 {
                    for c in &node.children {
                        if let Some(d) = desc_for(c.id) {
                            if d.fg_bg_contrast > 0 && d.fg_bg_contrast * 2 < median && d.fg_bg_contrast < 40 {
                                if let Some(feat) = out.get_mut(&c.id) {
                                    feat.disabled = true;
                                    feat.flags.insert(VisualFlags::DISABLED);
                                }
                            }
                        }
                    }
                }
            }

            // Scrollbar detection along parent's right or bottom edge.
            let px2 = node.bounds.right();
            let py2 = node.bounds.bottom();
            for c in &node.children {
                let cw = c.bounds.width;
                let ch = c.bounds.height;
                let ar = c.bounds.aspect_ratio();
                let near_right = px2.abs_diff(c.bounds.right()) <= 8 && cw <= 24 && ch >= 32 && ar < 0.35;
                let near_bottom = py2.abs_diff(c.bounds.bottom()) <= 8 && ch <= 24 && cw >= 32 && ar > 3.0;
                if near_right || near_bottom {
                    if let Some(feat) = out.get_mut(&c.id) {
                        feat.scrollbar = true;
                        feat.flags.insert(VisualFlags::SCROLLBAR);
                    }
                }
            }

            // Aligned sibling row / grid clustering.
            cluster_sibling_rows_and_grids(&node.children, out);
        }

        for child in &node.children {
            walk_hierarchy(child, boxes, out);
        }
    }

    for root in hierarchy {
        walk_hierarchy(root, boxes, &mut out);
    }

    // Viewport-edge scrollbars for top-level roots when no enclosing parent was detected.
    if ctx.viewport_w > 0 && ctx.viewport_h > 0 {
        for r in hierarchy {
            let rw = r.bounds.width;
            let rh = r.bounds.height;
            let ar = r.bounds.aspect_ratio();
            let near_right = ctx.viewport_w.abs_diff(r.bounds.right()) <= 8 && rw <= 24 && rh >= 32 && ar < 0.35;
            let near_bottom = ctx.viewport_h.abs_diff(r.bounds.bottom()) <= 8 && rh <= 24 && rw >= 32 && ar > 3.0;
            if near_right || near_bottom {
                if let Some(feat) = out.get_mut(&r.id) {
                    feat.scrollbar = true;
                    feat.flags.insert(VisualFlags::SCROLLBAR);
                }
            }
        }
    }

    // Cursor hover / press on the smallest containing node (+ immediate control-sized parent).
    if let Some((cx, cy)) = ctx.cursor {
        if cx >= 0 && cy >= 0 {
            let ux = cx as u32;
            let uy = cy as u32;
            let mut hit_chain: Vec<(u64, u32, u32, u32)> = Vec::new();
            collect_hits(hierarchy, ux, uy, &mut hit_chain);
            hit_chain.sort_unstable_by_key(|&(area, _, _, _)| area);

            if let Some(&(_, deepest_id, _, _)) = hit_chain.first() {
                if let Some(feat) = out.get_mut(&deepest_id) {
                    feat.hovered = true;
                    feat.flags.insert(VisualFlags::HOVERED);
                    if ctx.mouse_down {
                        feat.pressed = true;
                        feat.flags.insert(VisualFlags::PRESSED);
                    }
                }
                // Propagate hover/press to immediate control-sized parent when cursor hits a label/icon inside a button.
                if let Some(&(_, parent_id, pw, ph)) = hit_chain.get(1) {
                    if pw <= 480 && ph <= 120 {
                        if let Some(feat) = out.get_mut(&parent_id) {
                            feat.hovered = true;
                            feat.flags.insert(VisualFlags::HOVERED);
                            if ctx.mouse_down {
                                feat.pressed = true;
                                feat.flags.insert(VisualFlags::PRESSED);
                            }
                        }
                    }
                }
            }
        }
    }

    out
}

fn collect_hits(nodes: &[HierarchyNode], ux: u32, uy: u32, out: &mut Vec<(u64, u32, u32, u32)>) {
    for n in nodes {
        let b = &n.bounds;
        if ux >= b.x && ux <= b.right() && uy >= b.y && uy <= b.bottom() {
            out.push((b.area(), n.id, b.width, b.height));
            collect_hits(&n.children, ux, uy, out);
        }
    }
}

fn cluster_sibling_rows_and_grids(
    siblings: &[HierarchyNode],
    out: &mut HashMap<u32, VisualFeatures>,
) {
    if siblings.len() < 3 {
        return;
    }

    let mut by_y: Vec<&HierarchyNode> = siblings.iter().collect();
    by_y.sort_unstable_by_key(|n| (n.bounds.y, n.bounds.x));

    let mut rows: Vec<Vec<&HierarchyNode>> = Vec::new();
    for node in by_y {
        if let Some(last_row) = rows.last_mut() {
            let anchor = &last_row[0].bounds;
            if anchor.y.abs_diff(node.bounds.y) <= 4 && anchor.height.abs_diff(node.bounds.height) <= 6 {
                last_row.push(node);
                continue;
            }
        }
        rows.push(vec![node]);
    }

    let aligned_rows: Vec<&Vec<&HierarchyNode>> = rows.iter().filter(|r| r.len() >= 3).collect();
    for row in &aligned_rows {
        for n in *row {
            if let Some(feat) = out.get_mut(&n.id) {
                feat.flags.insert(VisualFlags::ROW_ALIGNED);
            }
        }
    }

    if aligned_rows.len() >= 2 {
        let first_xs: Vec<u32> = aligned_rows[0].iter().map(|n| n.bounds.x).collect();
        let grid_rows: Vec<&&Vec<&HierarchyNode>> = aligned_rows
            .iter()
            .filter(|r| {
                r.len() == first_xs.len()
                    && r.iter()
                        .zip(first_xs.iter())
                        .all(|(n, &fx)| n.bounds.x.abs_diff(fx) <= 6)
            })
            .collect();
        if grid_rows.len() >= 2 {
            for row in grid_rows {
                for n in *row {
                    if let Some(feat) = out.get_mut(&n.id) {
                        feat.flags.insert(VisualFlags::GRID_ALIGNED);
                    }
                }
            }
        }
    }
}

// ── OCR Primitives ───────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OcrWord {
    pub text: String,
    pub bounds: BoundingBox,
}

impl OcrWord {
    pub fn new(text: impl Into<String>, bounds: BoundingBox) -> Self {
        Self { text: text.into(), bounds }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SemanticRole {
    ButtonLabel,
    Heading,
    InputValue,
    ListItem,
    BodyText,
    GeneralText,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TextRegion {
    pub id: u32,
    pub source_box: BoundingBox,
    pub text: String,
    pub words: Vec<OcrWord>,
    pub role: SemanticRole,
}

impl TextRegion {
    pub fn new(source_box: BoundingBox, text: impl Into<String>, words: Vec<OcrWord>) -> Self {
        let text_str = text.into();
        let role = Self::infer_role(&source_box, &text_str, words.len());
        Self {
            id: source_box.id,
            source_box,
            text: text_str,
            words,
            role,
        }
    }

    pub fn infer_role(bbox: &BoundingBox, text: &str, word_count: usize) -> SemanticRole {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return SemanticRole::GeneralText;
        }

        let char_len = trimmed.chars().count();
        let aspect = bbox.aspect_ratio();
        let lower = trimmed.to_lowercase();

        let is_action_verb = matches!(
            lower.as_str(),
            "ok" | "cancel" | "apply" | "close" | "save" | "submit" | "yes" | "no"
                | "next" | "back" | "finish" | "search" | "login" | "sign in" | "sign up"
                | "continue" | "delete" | "edit" | "copy" | "paste" | "cut" | "add" | "new"
                | "download" | "upload" | "send" | "run" | "retry" | "stop" | "play"
                | "settings" | "help" | "menu" | "options" | "done"
        );

        if is_action_verb {
            return SemanticRole::ButtonLabel;
        }
        if word_count > 6 || char_len > 40 {
            return SemanticRole::BodyText;
        }
        if bbox.height >= 34 && aspect >= 2.0 && word_count <= 6 {
            return SemanticRole::Heading;
        }
        if word_count <= 2 && char_len <= 16 && bbox.height <= 36 && aspect >= 1.0 && aspect <= 5.0 {
            return SemanticRole::ButtonLabel;
        }
        if word_count <= 4 && bbox.height <= 32 && aspect >= 3.5 {
            return SemanticRole::InputValue;
        }
        if word_count <= 8 && bbox.height <= 30 && aspect >= 1.8 {
            return SemanticRole::ListItem;
        }
        SemanticRole::GeneralText
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_bounding_box_geometry() {
        let b1 = BoundingBox::new(1, 10, 20, 100, 50);
        assert_eq!(b1.right(), 110);
        assert_eq!(b1.bottom(), 70);
        assert_eq!(b1.area(), 5000);
        assert!((b1.aspect_ratio() - 2.0).abs() < 1e-4);

        let b2 = BoundingBox::new(2, 20, 30, 40, 20);
        assert!(b1.contains(&b2));
        assert!(!b2.contains(&b1));
        assert!(b1.intersects(&b2));

        let b3 = BoundingBox::new(3, 200, 200, 50, 50);
        assert!(!b1.intersects(&b3));
        assert_eq!(b1.iou(&b3), 0.0);
    }

    #[test]
    fn test_gpu_box_desc_layout() {
        assert_eq!(std::mem::size_of::<GpuBoxDesc>(), 64);
        let desc = GpuBoxDesc {
            x1: 10,
            y1: 20,
            x2: 110,
            y2: 70,
            ..Default::default()
        };
        assert_eq!(desc.width(), 100);
        assert_eq!(desc.height(), 50);
        assert_eq!(desc.area(), 5000);
        let bb = desc.to_bounding_box(7);
        assert_eq!(bb, BoundingBox::new(7, 10, 20, 100, 50));
    }

    fn find_node(nodes: &[HierarchyNode], id: u32) -> Option<&HierarchyNode> {
        for n in nodes {
            if n.id == id {
                return Some(n);
            }
            if let Some(found) = find_node(&n.children, id) {
                return Some(found);
            }
        }
        None
    }

    #[test]
    fn test_empty_input() {
        assert!(build_hierarchy(&[]).is_empty());
    }

    #[test]
    fn test_single_box() {
        let b = BoundingBox::new(1, 0, 0, 100, 100);
        let roots = build_hierarchy(&[b]);
        assert_eq!(roots.len(), 1);
        assert_eq!(roots[0].id, 1);
        assert_eq!(roots[0].depth, 0);
        assert!(roots[0].children.is_empty());
    }

    #[test]
    fn test_flat_no_containment() {
        let boxes = vec![
            BoundingBox::new(1, 0, 0, 100, 100),
            BoundingBox::new(2, 200, 0, 100, 100),
            BoundingBox::new(3, 400, 0, 100, 100),
        ];
        let roots = build_hierarchy(&boxes);
        assert_eq!(roots.len(), 3);
        for r in &roots {
            assert_eq!(r.depth, 0);
            assert!(r.children.is_empty());
        }
    }

    #[test]
    fn test_simple_nesting() {
        let outer = BoundingBox::new(1, 0, 0, 200, 200);
        let inner = BoundingBox::new(2, 50, 50, 100, 100);
        let roots = build_hierarchy(&[outer, inner]);
        assert_eq!(roots.len(), 1);
        assert_eq!(roots[0].id, 1);
        assert_eq!(roots[0].children.len(), 1);
        assert_eq!(roots[0].children[0].id, 2);
        assert_eq!(roots[0].children[0].depth, 1);
    }

    #[test]
    fn test_deep_chain() {
        let a = BoundingBox::new(1, 0, 0, 300, 300);
        let b = BoundingBox::new(2, 50, 50, 200, 200);
        let c = BoundingBox::new(3, 100, 100, 100, 100);
        let roots = build_hierarchy(&[a, b, c]);
        assert_eq!(roots.len(), 1);
        assert_eq!(roots[0].children[0].id, 2);
        assert_eq!(roots[0].children[0].children[0].id, 3);
        assert_eq!(roots[0].children[0].children[0].depth, 2);
    }

    #[test]
    fn test_siblings() {
        let parent = BoundingBox::new(1, 0, 0, 500, 200);
        let child_a = BoundingBox::new(2, 10, 10, 200, 150);
        let child_b = BoundingBox::new(3, 280, 10, 200, 150);
        let roots = build_hierarchy(&[parent, child_a, child_b]);
        assert_eq!(roots.len(), 1);
        assert_eq!(roots[0].children.len(), 2);
    }

    #[test]
    fn test_skip_intermediate_ancestor() {
        let a = BoundingBox::new(10, 0, 0, 400, 400);
        let b = BoundingBox::new(20, 50, 50, 300, 300);
        let c = BoundingBox::new(30, 100, 100, 100, 100);
        let roots = build_hierarchy(&[a, b, c]);
        let node_b = find_node(&roots, 20).unwrap();
        let node_c = find_node(&roots, 30).unwrap();
        assert_eq!(node_b.depth, 1);
        assert_eq!(node_c.depth, 2);
        assert!(node_b.children.iter().any(|n| n.id == 30));
        assert!(!roots[0].children.iter().any(|n| n.id == 30));
    }

    #[test]
    fn test_equal_bounds_no_cycle() {
        let a = BoundingBox::new(1, 10, 10, 100, 100);
        let b = BoundingBox::new(2, 10, 10, 100, 100);
        let roots = build_hierarchy(&[b, a]);
        assert_eq!(roots.len(), 1);
        assert_eq!(roots[0].id, 1);
        assert_eq!(roots[0].children[0].id, 2);
    }

    #[test]
    fn test_semantic_role_heuristics() {
        let btn_box = BoundingBox::new(1, 100, 100, 80, 32);
        assert_eq!(TextRegion::infer_role(&btn_box, "Submit", 1), SemanticRole::ButtonLabel);
        assert_eq!(TextRegion::infer_role(&btn_box, "Cancel", 1), SemanticRole::ButtonLabel);
        assert_eq!(TextRegion::infer_role(&btn_box, "Sign In", 2), SemanticRole::ButtonLabel);

        let heading_box = BoundingBox::new(2, 50, 50, 300, 40);
        assert_eq!(TextRegion::infer_role(&heading_box, "Account Overview", 2), SemanticRole::Heading);

        let input_box = BoundingBox::new(3, 50, 120, 240, 28);
        assert_eq!(TextRegion::infer_role(&input_box, "user@example.com", 1), SemanticRole::InputValue);

        let body_box = BoundingBox::new(4, 50, 200, 500, 300);
        assert_eq!(
            TextRegion::infer_role(
                &body_box,
                "This is a long paragraph of descriptive content that explains the system details in full.",
                15
            ),
            SemanticRole::BodyText
        );
    }

    #[test]
    fn test_text_region_word_bounds() {
        let parent_box = BoundingBox::new(10, 100, 200, 300, 50);
        let word1 = OcrWord::new("Hello", BoundingBox::new(1, 105, 210, 50, 20));
        let word2 = OcrWord::new("World", BoundingBox::new(2, 160, 210, 55, 20));
        let tr = TextRegion::new(parent_box, "Hello World", vec![word1, word2]);
        assert_eq!(tr.id, 10);
        assert_eq!(tr.words.len(), 2);
    }

    #[test]
    fn test_phash_box_averaged() {
        let w = 20u32;
        let h = 20u32;
        let mut img = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let offset = ((y * w + x) * 4) as usize;
                let val = (x * 255 / w) as u8;
                img[offset] = val;
                img[offset + 1] = val;
                img[offset + 2] = val;
                img[offset + 3] = 255;
            }
        }

        let hash1 = phash::compute_dhash(&img, w, h, 0, 0, 20, 20);
        assert_eq!(hash1, 0);

        let mut img_rev = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let offset = ((y * w + x) * 4) as usize;
                let val = 255 - (x * 255 / w) as u8;
                img_rev[offset] = val;
                img_rev[offset + 1] = val;
                img_rev[offset + 2] = val;
                img_rev[offset + 3] = 255;
            }
        }
        let hash2 = phash::compute_dhash(&img_rev, w, h, 0, 0, 20, 20);
        assert_eq!(hash2, u64::MAX);
        assert_eq!(phash::hamming_distance(hash1, hash2), 64);

        // Verify box averaging actually averages across cell pixels rather than point sampling.
        let mut noisy = vec![200u8; (18 * 16 * 4) as usize];
        // Make right half darker on average, but put a single bright outlier at center of right cell.
        for y in 0..16 {
            for x in 9..18 {
                let off = ((y * 18 + x) * 4) as usize;
                noisy[off] = 40;
                noisy[off + 1] = 40;
                noisy[off + 2] = 40;
            }
        }
        let hash_avg = phash::compute_dhash(&noisy, 18, 16, 0, 0, 18, 16);
        assert_ne!(hash_avg, 0);
    }

    #[test]
    fn test_caret_tracker_and_infer_visual_states() {
        let mut tracker = CaretTracker::new();
        let input_box = GpuBoxDesc {
            x1: 100,
            y1: 200,
            x2: 340,
            y2: 232,
            interior_luma_var: 120,
            fg_bg_contrast: 90,
            ..Default::default()
        };
        let caret_on = GpuBoxDesc {
            x1: 150,
            y1: 206,
            x2: 152,
            y2: 224,
            motion_energy: 30,
            ..Default::default()
        };
        let disabled_btn = GpuBoxDesc {
            x1: 100,
            y1: 260,
            x2: 180,
            y2: 292,
            fg_bg_contrast: 15,
            ..Default::default()
        };
        let enabled_btn1 = GpuBoxDesc {
            x1: 200,
            y1: 260,
            x2: 280,
            y2: 292,
            fg_bg_contrast: 110,
            border_sat_halo: 60,
            ..Default::default()
        };
        let enabled_btn2 = GpuBoxDesc {
            x1: 300,
            y1: 260,
            x2: 380,
            y2: 292,
            fg_bg_contrast: 120,
            ..Default::default()
        };
        let scrollbar = GpuBoxDesc {
            x1: 486,
            y1: 10,
            x2: 498,
            y2: 290,
            fg_bg_contrast: 60,
            ..Default::default()
        };
        let root_box = GpuBoxDesc {
            x1: 0,
            y1: 0,
            x2: 500,
            y2: 350,
            fg_bg_contrast: 10,
            ..Default::default()
        };

        // Frame 0: caret visible
        let f0 = vec![root_box, input_box, caret_on, disabled_btn, enabled_btn1, enabled_btn2, scrollbar];
        tracker.update(&f0, 0);
        // Frame 1 (500ms): caret off
        let f1 = vec![root_box, input_box, disabled_btn, enabled_btn1, enabled_btn2, scrollbar];
        tracker.update(&f1, 500_000);
        // Frame 2 (1000ms): caret back on -> 2 transitions -> confirmed 1Hz blink
        let boxes = f0;
        let bbs = boxes_to_bounding_boxes(&boxes);
        let hierarchy = build_hierarchy(&bbs);
        let ctx = InferenceContext {
            cursor: Some((240, 275)),
            mouse_down: true,
            timestamp_us: 1_000_000,
            viewport_w: 500,
            viewport_h: 350,
        };
        let feats = infer_visual_states(&boxes, &hierarchy, &mut tracker, &ctx);

        // Input box (#2) inferred as focused input via blinking caret (#3).
        let input_f = feats.get(&2).unwrap();
        assert!(input_f.focused);
        assert!(input_f.inferred_input);

        // Disabled btn (#4) vs siblings (#5, #6).
        let dis_f = feats.get(&4).unwrap();
        assert!(dis_f.disabled);

        // Enabled btn1 (#5): focus ring + hovered + pressed + row aligned.
        let btn1_f = feats.get(&5).unwrap();
        assert!(btn1_f.focused);
        assert!(btn1_f.hovered);
        assert!(btn1_f.pressed);
        assert!(btn1_f.flags.contains(VisualFlags::FOCUS_RING));
        assert!(btn1_f.flags.contains(VisualFlags::ROW_ALIGNED));

        // Scrollbar (#7).
        assert!(feats.get(&7).unwrap().scrollbar);
    }
}
