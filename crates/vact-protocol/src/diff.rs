use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use vact_core::phash::hamming_distance;

use crate::{NodeType, SceneGraph, SceneNode};

const TOMBSTONE_TTL_US: u64 = 300_000;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct NodePatch {
    #[serde(default)]
    pub dirty_mask: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bounds: Option<[i32; 4]>,
    #[serde(skip_serializing_if = "Option::is_none", rename = "type")]
    pub node_type: Option<NodeType>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub focused: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interactable: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hovered: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pressed: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub animating: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub velocity: Option<[i16; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub motion: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub class_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub phash: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color_hex: Option<String>,
}

impl NodePatch {
    pub const DIRTY_BOUNDS: u32 = 1 << 0;
    pub const DIRTY_TYPE: u32 = 1 << 1;
    pub const DIRTY_LABEL: u32 = 1 << 2;
    pub const DIRTY_VALUE: u32 = 1 << 3;
    pub const DIRTY_FOCUSED: u32 = 1 << 4;
    pub const DIRTY_INTERACTABLE: u32 = 1 << 5;
    pub const DIRTY_DISABLED: u32 = 1 << 6;
    pub const DIRTY_SOURCE: u32 = 1 << 7;
    pub const DIRTY_CLASS_NAME: u32 = 1 << 8;
    pub const DIRTY_PHASH: u32 = 1 << 9;
    pub const DIRTY_COLOR: u32 = 1 << 10;
    pub const DIRTY_COLOR_HEX: u32 = 1 << 11;
    pub const DIRTY_HOVERED: u32 = 1 << 12;
    pub const DIRTY_PRESSED: u32 = 1 << 13;
    pub const DIRTY_ANIMATING: u32 = 1 << 14;
    pub const DIRTY_VELOCITY: u32 = 1 << 15;
    pub const DIRTY_MOTION: u32 = 1 << 16;

    pub fn is_empty(&self) -> bool {
        self.dirty_mask == 0
            && self.bounds.is_none()
            && self.node_type.is_none()
            && self.label.is_none()
            && self.value.is_none()
            && self.focused.is_none()
            && self.interactable.is_none()
            && self.disabled.is_none()
            && self.hovered.is_none()
            && self.pressed.is_none()
            && self.animating.is_none()
            && self.velocity.is_none()
            && self.motion.is_none()
            && self.source.is_none()
            && self.class_name.is_none()
            && self.phash.is_none()
            && self.color.is_none()
            && self.color_hex.is_none()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Mutation {
    Insert {
        parent_id: u32,
        node: SceneNode,
    },
    Remove {
        id: u32,
    },
    Update {
        id: u32,
        patch: NodePatch,
    },
    Reparent {
        id: u32,
        new_parent_id: u32,
        index: u16,
    },
    MoveBatch {
        dx: i32,
        dy: i32,
        ids: Vec<u32>,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DiffFrame {
    pub seq: u64,
    pub ack_seq: u64,
    pub mutations: Vec<Mutation>,
}

impl DiffFrame {
    pub fn new(seq: u64, ack_seq: u64, mutations: Vec<Mutation>) -> Self {
        Self { seq, ack_seq, mutations }
    }

    pub fn is_empty(&self) -> bool {
        self.mutations.is_empty()
    }
}

pub fn diff_fields(prev: &SceneNode, curr: &SceneNode) -> NodePatch {
    let mut patch = NodePatch::default();

    if prev.bounds != curr.bounds {
        patch.dirty_mask |= NodePatch::DIRTY_BOUNDS;
        patch.bounds = Some(curr.bounds);
    }
    if prev.node_type != curr.node_type {
        patch.dirty_mask |= NodePatch::DIRTY_TYPE;
        patch.node_type = Some(curr.node_type.clone());
    }
    if prev.label != curr.label {
        patch.dirty_mask |= NodePatch::DIRTY_LABEL;
        patch.label = curr.label.clone();
    }
    if prev.value != curr.value {
        patch.dirty_mask |= NodePatch::DIRTY_VALUE;
        patch.value = curr.value.clone();
    }
    if prev.focused != curr.focused {
        patch.dirty_mask |= NodePatch::DIRTY_FOCUSED;
        patch.focused = curr.focused;
    }
    if prev.interactable != curr.interactable {
        patch.dirty_mask |= NodePatch::DIRTY_INTERACTABLE;
        patch.interactable = curr.interactable;
    }
    if prev.disabled != curr.disabled {
        patch.dirty_mask |= NodePatch::DIRTY_DISABLED;
        patch.disabled = curr.disabled;
    }
    if prev.hovered != curr.hovered {
        patch.dirty_mask |= NodePatch::DIRTY_HOVERED;
        patch.hovered = curr.hovered;
    }
    if prev.pressed != curr.pressed {
        patch.dirty_mask |= NodePatch::DIRTY_PRESSED;
        patch.pressed = curr.pressed;
    }
    if prev.animating != curr.animating {
        patch.dirty_mask |= NodePatch::DIRTY_ANIMATING;
        patch.animating = curr.animating;
    }
    if prev.velocity != curr.velocity {
        patch.dirty_mask |= NodePatch::DIRTY_VELOCITY;
        patch.velocity = curr.velocity;
    }
    if prev.motion != curr.motion {
        patch.dirty_mask |= NodePatch::DIRTY_MOTION;
        patch.motion = curr.motion;
    }
    if prev.source != curr.source {
        patch.dirty_mask |= NodePatch::DIRTY_SOURCE;
        patch.source = curr.source.clone();
    }
    if prev.class_name != curr.class_name {
        patch.dirty_mask |= NodePatch::DIRTY_CLASS_NAME;
        patch.class_name = curr.class_name.clone();
    }
    if prev.phash != curr.phash {
        patch.dirty_mask |= NodePatch::DIRTY_PHASH;
        patch.phash = curr.phash.clone();
    }
    if prev.color != curr.color {
        patch.dirty_mask |= NodePatch::DIRTY_COLOR;
        patch.color = curr.color.clone();
    }
    if prev.color_hex != curr.color_hex {
        patch.dirty_mask |= NodePatch::DIRTY_COLOR_HEX;
        patch.color_hex = curr.color_hex.clone();
    }

    patch
}

pub fn apply_patch(node: &mut SceneNode, patch: &NodePatch) {
    let m = patch.dirty_mask;
    if (m & NodePatch::DIRTY_BOUNDS) != 0 || patch.bounds.is_some() {
        if let Some(b) = patch.bounds {
            node.bounds = b;
        }
    }
    if (m & NodePatch::DIRTY_TYPE) != 0 || patch.node_type.is_some() {
        if let Some(t) = &patch.node_type {
            node.node_type = t.clone();
        }
    }
    if (m & NodePatch::DIRTY_LABEL) != 0 || patch.label.is_some() {
        node.label = patch.label.clone();
    }
    if (m & NodePatch::DIRTY_VALUE) != 0 || patch.value.is_some() {
        node.value = patch.value.clone();
    }
    if (m & NodePatch::DIRTY_FOCUSED) != 0 || patch.focused.is_some() {
        node.focused = patch.focused;
    }
    if (m & NodePatch::DIRTY_INTERACTABLE) != 0 || patch.interactable.is_some() {
        node.interactable = patch.interactable;
    }
    if (m & NodePatch::DIRTY_DISABLED) != 0 || patch.disabled.is_some() {
        node.disabled = patch.disabled;
    }
    if (m & NodePatch::DIRTY_HOVERED) != 0 || patch.hovered.is_some() {
        node.hovered = patch.hovered;
    }
    if (m & NodePatch::DIRTY_PRESSED) != 0 || patch.pressed.is_some() {
        node.pressed = patch.pressed;
    }
    if (m & NodePatch::DIRTY_ANIMATING) != 0 || patch.animating.is_some() {
        node.animating = patch.animating;
    }
    if (m & NodePatch::DIRTY_VELOCITY) != 0 || patch.velocity.is_some() {
        node.velocity = patch.velocity;
    }
    if (m & NodePatch::DIRTY_MOTION) != 0 || patch.motion.is_some() {
        node.motion = patch.motion;
    }
    if (m & NodePatch::DIRTY_SOURCE) != 0 || patch.source.is_some() {
        node.source = patch.source.clone();
    }
    if (m & NodePatch::DIRTY_CLASS_NAME) != 0 || patch.class_name.is_some() {
        node.class_name = patch.class_name.clone();
    }
    if (m & NodePatch::DIRTY_PHASH) != 0 || patch.phash.is_some() {
        node.phash = patch.phash.clone();
    }
    if (m & NodePatch::DIRTY_COLOR) != 0 || patch.color.is_some() {
        node.color = patch.color.clone();
    }
    if (m & NodePatch::DIRTY_COLOR_HEX) != 0 || patch.color_hex.is_some() {
        node.color_hex = patch.color_hex.clone();
    }
}

pub fn apply_diff(graph: &mut SceneGraph, diff: &DiffFrame) -> bool {
    for mut_op in &diff.mutations {
        match mut_op {
            Mutation::Remove { id } => {
                remove_node(&mut graph.root, *id);
            }
            Mutation::Insert { parent_id, node } => {
                if let Some(parent) = find_node_mut(&mut graph.root, *parent_id) {
                    parent.children.push(node.clone());
                } else {
                    graph.root.children.push(node.clone());
                }
            }
            Mutation::Reparent {
                id,
                new_parent_id,
                index,
            } => {
                if let Some(node) = take_node(&mut graph.root, *id) {
                    if let Some(parent) = find_node_mut(&mut graph.root, *new_parent_id) {
                        let pos = (*index as usize).min(parent.children.len());
                        parent.children.insert(pos, node);
                    }
                }
            }
            Mutation::Update { id, patch } => {
                if let Some(target) = find_node_mut(&mut graph.root, *id) {
                    apply_patch(target, patch);
                }
            }
            Mutation::MoveBatch { dx, dy, ids } => {
                let id_set: HashSet<u32> = ids.iter().copied().collect();
                shift_nodes(&mut graph.root, &id_set, *dx, *dy);
            }
        }
    }
    graph.seq = diff.seq;
    true
}

fn find_node_mut<'a>(node: &'a mut SceneNode, id: u32) -> Option<&'a mut SceneNode> {
    if node.id == id {
        return Some(node);
    }
    for c in &mut node.children {
        if let Some(found) = find_node_mut(c, id) {
            return Some(found);
        }
    }
    None
}

fn remove_node(parent: &mut SceneNode, id: u32) -> bool {
    if let Some(pos) = parent.children.iter().position(|c| c.id == id) {
        parent.children.remove(pos);
        return true;
    }
    for c in &mut parent.children {
        if remove_node(c, id) {
            return true;
        }
    }
    false
}

fn take_node(parent: &mut SceneNode, id: u32) -> Option<SceneNode> {
    if let Some(pos) = parent.children.iter().position(|c| c.id == id) {
        return Some(parent.children.remove(pos));
    }
    for c in &mut parent.children {
        if let Some(n) = take_node(c, id) {
            return Some(n);
        }
    }
    None
}

fn shift_nodes(node: &mut SceneNode, ids: &HashSet<u32>, dx: i32, dy: i32) {
    if ids.contains(&node.id) {
        node.bounds[0] += dx;
        node.bounds[1] += dy;
        node.bounds[2] += dx;
        node.bounds[3] += dy;
    }
    for c in &mut node.children {
        shift_nodes(c, ids, dx, dy);
    }
}

// ── Generational ID Helpers ──────────────────────────────────────────────────

#[inline]
pub const fn make_generational_id(generation: u8, slot: u32) -> u32 {
    ((generation as u32) << 24) | (slot & 0x00FF_FFFF)
}

#[inline]
pub const fn id_generation(id: u32) -> u8 {
    (id >> 24) as u8
}

#[inline]
pub const fn id_slot(id: u32) -> u32 {
    id & 0x00FF_FFFF
}

// ── Internal Flat Representation & Multi-Cue Matching ────────────────────────

#[derive(Clone, Debug)]
struct FlatNode<'a> {
    id: u32,
    parent_id: u32,
    #[allow(dead_code)]
    child_index: u16,
    node: &'a SceneNode,
}

#[derive(Clone, Debug)]
struct OwnedFlatNode {
    id: u32,
    parent_id: u32,
    #[allow(dead_code)]
    child_index: u16,
    node: SceneNode,
}

fn flatten_refs<'a>(
    node: &'a SceneNode,
    parent_id: u32,
    #[allow(dead_code)]
    child_index: u16,
    out: &mut Vec<FlatNode<'a>>,
) {
    out.push(FlatNode {
        id: node.id,
        parent_id,
        child_index,
        node,
    });
    for (idx, child) in node.children.iter().enumerate() {
        flatten_refs(child, node.id, idx.min(u16::MAX as usize) as u16, out);
    }
}

fn flatten_owned(node: &SceneNode, parent_id: u32, child_index: u16, out: &mut Vec<OwnedFlatNode>) {
    out.push(OwnedFlatNode {
        id: node.id,
        parent_id,
        child_index,
        node: SceneNode {
            children: Vec::new(),
            ..node.clone()
        },
    });
    for (idx, child) in node.children.iter().enumerate() {
        flatten_owned(child, node.id, idx.min(u16::MAX as usize) as u16, out);
    }
}

fn iou(a: [i32; 4], b: [i32; 4]) -> f32 {
    let ix1 = a[0].max(b[0]);
    let iy1 = a[1].max(b[1]);
    let ix2 = a[2].min(b[2]);
    let iy2 = a[3].min(b[3]);
    if ix2 <= ix1 || iy2 <= iy1 {
        return 0.0;
    }
    let inter = ((ix2 - ix1) as f64) * ((iy2 - iy1) as f64);
    let area_a = ((a[2] - a[0]).max(0) as f64) * ((a[3] - a[1]).max(0) as f64);
    let area_b = ((b[2] - b[0]).max(0) as f64) * ((b[3] - b[1]).max(0) as f64);
    let union = area_a + area_b - inter;
    if union <= 0.0 { 0.0 } else { (inter / union) as f32 }
}

fn parse_phash_hex(s: &Option<String>) -> Option<u64> {
    s.as_deref().and_then(|h| u64::from_str_radix(h.trim(), 16).ok())
}

fn label_similarity_lower(al: &str, bl: &str) -> f32 {
    if al.is_empty() || bl.is_empty() {
        return 0.0;
    }
    if al == bl {
        return 1.0;
    }
    if al.contains(bl) || bl.contains(al) {
        let min_len = al.len().min(bl.len()) as f32;
        let max_len = al.len().max(bl.len()) as f32;
        return 0.75 * (min_len / max_len);
    }
    0.0
}

fn label_similarity(a: &str, b: &str) -> f32 {
    let a = a.trim();
    let b = b.trim();
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    if a == b {
        return 1.0;
    }
    let al = a.to_lowercase();
    let bl = b.to_lowercase();
    if al == bl {
        return 0.95;
    }
    label_similarity_lower(&al, &bl)
}

fn type_penalty(a: &NodeType, b: &NodeType) -> f32 {
    if a == b {
        return 0.0;
    }
    use NodeType::*;
    let compatible = matches!(
        (a, b),
        (Icon, Button)
            | (Button, Icon)
            | (Text, Button)
            | (Button, Text)
            | (Text, InputField)
            | (InputField, Text)
            | (Icon, Image)
            | (Image, Icon)
            | (Container, List)
            | (List, Container)
    );
    if compatible { 0.12 } else { 0.35 }
}

fn composite_score(prev: &SceneNode, curr: &SceneNode, shift: (i32, i32)) -> f32 {
    let base_iou = iou(prev.bounds, curr.bounds);
    let shifted_bounds = [
        prev.bounds[0] + shift.0,
        prev.bounds[1] + shift.1,
        prev.bounds[2] + shift.0,
        prev.bounds[3] + shift.1,
    ];
    let best_iou = if shift == (0, 0) {
        base_iou
    } else {
        base_iou.max(iou(shifted_bounds, curr.bounds))
    };

    let mut weighted_sum = 0.60 * best_iou;
    let mut weight_total = 0.60f32;

    if let (Some(h1), Some(h2)) = (parse_phash_hex(&prev.phash), parse_phash_hex(&curr.phash)) {
        let sim = 1.0 - (hamming_distance(h1, h2) as f32 / 64.0);
        weighted_sum += 0.25 * sim;
        weight_total += 0.25;
    }

    if let (Some(l1), Some(l2)) = (&prev.label, &curr.label) {
        if !l1.trim().is_empty() && !l2.trim().is_empty() {
            let sim = label_similarity(l1, l2);
            weighted_sum += 0.25 * sim;
            weight_total += 0.25;
        }
    }

    let raw = weighted_sum / weight_total;
    (raw - type_penalty(&prev.node_type, &curr.node_type)).max(0.0)
}

struct MatchCue {
    bounds: [i32; 4],
    node_type: NodeType,
    phash: Option<u64>,
    label_lower: String,
}

impl MatchCue {
    fn from_node(n: &SceneNode) -> Self {
        Self {
            bounds: n.bounds,
            node_type: n.node_type.clone(),
            phash: parse_phash_hex(&n.phash),
            label_lower: n
                .label
                .as_deref()
                .map(|s| s.trim().to_lowercase())
                .unwrap_or_default(),
        }
    }
}

fn composite_score_cues(prev: &MatchCue, curr: &MatchCue, shift: (i32, i32), threshold: f32) -> f32 {
    let base_iou = iou(prev.bounds, curr.bounds);
    let best_iou = if shift == (0, 0) {
        base_iou
    } else {
        let shifted = [
            prev.bounds[0] + shift.0,
            prev.bounds[1] + shift.1,
            prev.bounds[2] + shift.0,
            prev.bounds[3] + shift.1,
        ];
        base_iou.max(iou(shifted, curr.bounds))
    };

    // Upper bound even if both phash and label match 100% is (0.60*best_iou + 0.50) / 1.10.
    // Skip string/hash work when geometry alone makes threshold unreachable.
    let pen = type_penalty(&prev.node_type, &curr.node_type);
    if (0.60 * best_iou + 0.50) / 1.10 - pen < threshold {
        return 0.0;
    }

    let mut weighted_sum = 0.60 * best_iou;
    let mut weight_total = 0.60f32;

    if let (Some(h1), Some(h2)) = (prev.phash, curr.phash) {
        let sim = 1.0 - (hamming_distance(h1, h2) as f32 / 64.0);
        weighted_sum += 0.25 * sim;
        weight_total += 0.25;
    }

    if !prev.label_lower.is_empty() && !curr.label_lower.is_empty() {
        let sim = label_similarity_lower(&prev.label_lower, &curr.label_lower);
        weighted_sum += 0.25 * sim;
        weight_total += 0.25;
    }

    ((weighted_sum / weight_total) - pen).max(0.0)
}

fn estimate_median_shift(prev: &[OwnedFlatNode], curr: &[FlatNode<'_>]) -> (i32, i32) {
    let mut dxs = Vec::new();
    let mut dys = Vec::new();

    // Index prev by (trimmed label, node_type) for O(1) lookup instead of O(N^2) scans.
    let mut by_label: HashMap<(&str, NodeType), [i32; 4]> = HashMap::with_capacity(prev.len());
    let mut prev_hashes: Vec<(u64, NodeType, [i32; 4])> = Vec::new();
    for p in prev {
        if p.id == 0 {
            continue;
        }
        if let Some(lbl) = p.node.label.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            by_label.entry((lbl, p.node.node_type.clone())).or_insert(p.node.bounds);
        }
        if let Some(h) = parse_phash_hex(&p.node.phash) {
            prev_hashes.push((h, p.node.node_type.clone(), p.node.bounds));
        }
    }

    for c in curr {
        if c.id == 0 {
            continue;
        }
        let c_label = c.node.label.as_deref().map(str::trim).unwrap_or("");
        let matched_bounds = if !c_label.is_empty() {
            by_label.get(&(c_label, c.node.node_type.clone())).copied()
        } else {
            None
        }
        .or_else(|| {
            let ch = parse_phash_hex(&c.node.phash)?;
            prev_hashes
                .iter()
                .find(|(ph, pt, _)| *pt == c.node.node_type && hamming_distance(*ph, ch) <= 4)
                .map(|(_, _, b)| *b)
        });

        if let Some(pb) = matched_bounds {
            let pcx = (pb[0] + pb[2]) / 2;
            let pcy = (pb[1] + pb[3]) / 2;
            let ccx = (c.node.bounds[0] + c.node.bounds[2]) / 2;
            let ccy = (c.node.bounds[1] + c.node.bounds[3]) / 2;
            dxs.push(ccx - pcx);
            dys.push(ccy - pcy);
        }
    }

    if dxs.len() < 2 {
        return (0, 0);
    }
    dxs.sort_unstable();
    dys.sort_unstable();
    (dxs[dxs.len() / 2], dys[dys.len() / 2])
}

fn match_nodes(
    prev: &[OwnedFlatNode],
    curr: &[FlatNode<'_>],
    threshold: f32,
    shift: (i32, i32),
) -> (HashMap<u32, u32>, HashSet<u32>) {
    let mut used_curr = vec![false; curr.len()];
    let mut used_prev = vec![false; prev.len()];
    let mut remap = HashMap::with_capacity(curr.len());
    let mut matched_prev_ids = HashSet::with_capacity(prev.len());

    // Fast path: O(N) exact match on (bounds, node_type, label) for static desktop nodes.
    let mut exact_prev: HashMap<([i32; 4], NodeType, Option<&str>), Vec<usize>> =
        HashMap::with_capacity(prev.len());
    for (pi, p) in prev.iter().enumerate() {
        if p.id == 0 {
            continue;
        }
        exact_prev
            .entry((p.node.bounds, p.node.node_type.clone(), p.node.label.as_deref()))
            .or_default()
            .push(pi);
    }
    for (ci, c) in curr.iter().enumerate() {
        if c.id == 0 {
            continue;
        }
        if let Some(list) = exact_prev.get_mut(&(c.node.bounds, c.node.node_type.clone(), c.node.label.as_deref())) {
            if let Some(pi) = list.pop() {
                used_curr[ci] = true;
                used_prev[pi] = true;
                remap.insert(c.id, prev[pi].id);
                matched_prev_ids.insert(prev[pi].id);
            }
        }
    }

    let rem_curr: Vec<(usize, MatchCue)> = curr
        .iter()
        .enumerate()
        .filter(|(ci, c)| c.id != 0 && !used_curr[*ci])
        .map(|(ci, c)| (ci, MatchCue::from_node(c.node)))
        .collect();
    let rem_prev: Vec<(usize, MatchCue)> = prev
        .iter()
        .enumerate()
        .filter(|(pi, p)| p.id != 0 && !used_prev[*pi])
        .map(|(pi, p)| (pi, MatchCue::from_node(&p.node)))
        .collect();

    if rem_curr.is_empty() || rem_prev.is_empty() {
        return (remap, matched_prev_ids);
    }

    let mut candidates: Vec<(f32, usize, usize)> = Vec::new();
    for (ci, ccue) in &rem_curr {
        for (pi, pcue) in &rem_prev {
            let score = composite_score_cues(pcue, ccue, shift, threshold);
            if score >= threshold {
                candidates.push((score, *ci, *pi));
            }
        }
    }

    // Best-score-first greedy matching prevents weak matches from stealing strong anchors.
    candidates.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));

    for (_score, ci, pi) in candidates {
        if used_curr[ci] || used_prev[pi] {
            continue;
        }
        used_curr[ci] = true;
        used_prev[pi] = true;
        remap.insert(curr[ci].id, prev[pi].id);
        matched_prev_ids.insert(prev[pi].id);
    }

    (remap, matched_prev_ids)
}

// ── StateTracker ─────────────────────────────────────────────────────────────

#[derive(Clone, Debug)]
struct Tombstone {
    id: u32,
    node: SceneNode,
    removed_at_us: u64,
}

#[derive(Debug)]
pub enum FrameOutput {
    Snapshot(SceneGraph),
    Diff(DiffFrame),
    Unchanged { seq: u64, timestamp_us: u64 },
}

pub struct StateTracker {
    prev: Option<SceneGraph>,
    slot_gens: Vec<u8>,
    free_slots: Vec<u32>,
    next_slot: u32,
    iou_threshold: f32,
    tombstones: Vec<Tombstone>,
}

impl StateTracker {
    pub fn new() -> Self {
        Self {
            prev: None,
            slot_gens: vec![0], // slot 0 unused; id=0 is strictly reserved for virtual root
            free_slots: Vec::new(),
            next_slot: 1,
            iou_threshold: 0.5,
            tombstones: Vec::new(),
        }
    }

    pub fn process_frame(&mut self, current: SceneGraph) -> FrameOutput {
        self.process_frame_with_hint(current, None)
    }

    pub fn process_frame_with_hint(
        &mut self,
        mut current: SceneGraph,
        move_hint: Option<(i32, i32)>,
    ) -> FrameOutput {
        if self.prev.is_none() {
            self.assign_initial_ids(&mut current.root);
            self.prev = Some(current.clone());
            return FrameOutput::Snapshot(current);
        }

        let prev_ref = self.prev.as_ref().unwrap();
        let prev_seq = prev_ref.seq;
        let active_changed = prev_ref.active_window != current.active_window
            || prev_ref.viewport != current.viewport;

        let mut prev_flat = Vec::new();
        flatten_owned(&prev_ref.root, 0, 0, &mut prev_flat);

        let mut curr_flat = Vec::new();
        flatten_refs(&current.root, 0, 0, &mut curr_flat);

        let shift = move_hint.unwrap_or_else(|| estimate_median_shift(&prev_flat, &curr_flat));
        let (mut remap, matched_prev_ids) =
            match_nodes(&prev_flat, &curr_flat, self.iou_threshold, shift);

        let curr_ts = current.timestamp_us;

        // Purge expired tombstones and recycle their generational slots.
        let mut i = 0;
        while i < self.tombstones.len() {
            if curr_ts.saturating_sub(self.tombstones[i].removed_at_us) > TOMBSTONE_TTL_US {
                let expired = self.tombstones.swap_remove(i);
                self.retire_id(expired.id);
            } else {
                i += 1;
            }
        }

        // Revive recently tombstoned nodes (brief occlusion / flicker) before minting new IDs.
        let mut revived_tomb_indices = Vec::new();
        for c in &curr_flat {
            if c.id == 0 || remap.contains_key(&c.id) {
                continue;
            }
            let mut best_score = 0.65f32;
            let mut best_ti: Option<usize> = None;
            for (ti, tomb) in self.tombstones.iter().enumerate() {
                if revived_tomb_indices.contains(&ti) {
                    continue;
                }
                let score = composite_score(&tomb.node, c.node, shift);
                if score > best_score {
                    best_score = score;
                    best_ti = Some(ti);
                }
            }
            if let Some(ti) = best_ti {
                remap.insert(c.id, self.tombstones[ti].id);
                revived_tomb_indices.push(ti);
            }
        }
        revived_tomb_indices.sort_unstable_by(|a, b| b.cmp(a));
        for ti in revived_tomb_indices {
            self.tombstones.swap_remove(ti);
        }

        // Push newly unmatched previous nodes into the 300ms tombstone cache.
        for p in &prev_flat {
            if p.id != 0 && !matched_prev_ids.contains(&p.id) {
                self.tombstones.push(Tombstone {
                    id: p.id,
                    node: p.node.clone(),
                    removed_at_us: curr_ts,
                });
            }
        }

        // Rewrite current IDs in-place (preserving id=0 strictly for virtual root).
        self.apply_stable_ids(&mut current.root, &remap);

        let curr_seq = current.seq;
        let mutations = compute_diff(&prev_flat, &current.root);

        if mutations.is_empty() && !active_changed {
            self.prev = Some(current);
            return FrameOutput::Unchanged {
                seq: curr_seq,
                timestamp_us: curr_ts,
            };
        }

        self.prev = Some(current);
        FrameOutput::Diff(DiffFrame::new(curr_seq, prev_seq, mutations))
    }

    pub fn reset(&mut self) {
        self.prev = None;
        self.tombstones.clear();
    }

    pub fn current_scene(&self) -> Option<&SceneGraph> {
        self.prev.as_ref()
    }

    fn mint_id(&mut self) -> u32 {
        if let Some(slot) = self.free_slots.pop() {
            let gen = self.slot_gens[slot as usize];
            return make_generational_id(gen, slot);
        }
        let slot = self.next_slot;
        self.next_slot = self.next_slot.saturating_add(1);
        let gen = 1u8;
        if (slot as usize) >= self.slot_gens.len() {
            self.slot_gens.resize(slot as usize + 1, gen);
        } else {
            self.slot_gens[slot as usize] = gen;
        }
        make_generational_id(gen, slot)
    }

    fn retire_id(&mut self, id: u32) {
        if id == 0 {
            return;
        }
        let slot = id_slot(id);
        if slot == 0 || (slot as usize) >= self.slot_gens.len() {
            return;
        }
        let g = self.slot_gens[slot as usize];
        self.slot_gens[slot as usize] = if g == u8::MAX { 1 } else { g + 1 };
        self.free_slots.push(slot);
    }

    fn assign_initial_ids(&mut self, node: &mut SceneNode) {
        if node.id != 0 {
            node.id = self.mint_id();
        }
        for child in &mut node.children {
            self.assign_initial_ids(child);
        }
    }

    fn apply_stable_ids(&mut self, node: &mut SceneNode, remap: &HashMap<u32, u32>) {
        if node.id != 0 {
            if let Some(&stable_id) = remap.get(&node.id) {
                node.id = stable_id;
            } else {
                node.id = self.mint_id();
            }
        }
        for child in &mut node.children {
            self.apply_stable_ids(child, remap);
        }
    }
}

impl Default for StateTracker {
    fn default() -> Self {
        Self::new()
    }
}

// ── Structural Diff Computation ──────────────────────────────────────────────

fn clone_new_subtree(node: &SceneNode, prev_ids: &HashSet<u32>) -> SceneNode {
    let mut copy = SceneNode {
        children: Vec::new(),
        ..node.clone()
    };
    for c in &node.children {
        if !prev_ids.contains(&c.id) {
            copy.children.push(clone_new_subtree(c, prev_ids));
        }
    }
    copy
}

fn compute_diff(prev: &[OwnedFlatNode], curr_root: &SceneNode) -> Vec<Mutation> {
    let mut curr_flat = Vec::new();
    flatten_refs(curr_root, 0, 0, &mut curr_flat);

    let prev_map: HashMap<u32, &OwnedFlatNode> = prev.iter().map(|n| (n.id, n)).collect();
    let prev_ids: HashSet<u32> = prev.iter().map(|n| n.id).collect();
    let curr_ids: HashSet<u32> = curr_flat.iter().map(|n| n.id).collect();

    let mut mutations = Vec::new();

    // 1. Remove: prune redundant child removes when an ancestor is also removed.
    let removed_ids: HashSet<u32> = prev
        .iter()
        .filter(|p| !curr_ids.contains(&p.id))
        .map(|p| p.id)
        .collect();
    for p in prev {
        if removed_ids.contains(&p.id) && !removed_ids.contains(&p.parent_id) {
            mutations.push(Mutation::Remove { id: p.id });
        }
    }

    // 2. Insert: only emit topmost new nodes, keeping their new subtrees intact.
    for c in &curr_flat {
        if !prev_map.contains_key(&c.id) {
            let parent_is_new = c.parent_id != 0 && !prev_map.contains_key(&c.parent_id);
            if !parent_is_new {
                mutations.push(Mutation::Insert {
                    parent_id: c.parent_id,
                    node: clone_new_subtree(c.node, &prev_ids),
                });
            }
        }
    }

    // 3. Reparent + 4. MoveBatch + 5. Update.
    let mut move_groups: HashMap<(i32, i32), Vec<u32>> = HashMap::new();
    let mut pending_updates: Vec<(u32, NodePatch)> = Vec::new();

    for c in &curr_flat {
        if let Some(p) = prev_map.get(&c.id) {
            if c.id != 0 && p.parent_id != c.parent_id {
                mutations.push(Mutation::Reparent {
                    id: c.id,
                    new_parent_id: c.parent_id,
                    index: c.child_index,
                });
            }

            let patch = diff_fields(&p.node, c.node);
            if !patch.is_empty() {
                if patch.dirty_mask == NodePatch::DIRTY_BOUNDS {
                    let dx = c.node.bounds[0] - p.node.bounds[0];
                    let dy = c.node.bounds[1] - p.node.bounds[1];
                    let is_pure_shift = c.node.bounds[2] - p.node.bounds[2] == dx
                        && c.node.bounds[3] - p.node.bounds[3] == dy
                        && (dx != 0 || dy != 0);
                    if is_pure_shift {
                        move_groups.entry((dx, dy)).or_default().push(c.id);
                        continue;
                    }
                }
                pending_updates.push((c.id, patch));
            }
        }
    }

    let mut sorted_moves: Vec<((i32, i32), Vec<u32>)> = move_groups.into_iter().collect();
    sorted_moves.sort_unstable_by_key(|(k, _)| *k);

    for ((dx, dy), ids) in sorted_moves {
        if ids.len() >= 2 {
            mutations.push(Mutation::MoveBatch { dx, dy, ids });
        } else {
            let id = ids[0];
            if let Some(c) = curr_flat.iter().find(|n| n.id == id) {
                mutations.push(Mutation::Update {
                    id,
                    patch: NodePatch {
                        dirty_mask: NodePatch::DIRTY_BOUNDS,
                        bounds: Some(c.node.bounds),
                        ..Default::default()
                    },
                });
            }
        }
    }

    for (id, patch) in pending_updates {
        mutations.push(Mutation::Update { id, patch });
    }

    mutations
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{NodeType, SceneGraph, SceneNode, Viewport, PROTOCOL_VERSION};

    fn viewport() -> Viewport {
        Viewport::new(1920, 1080, 1.0)
    }

    fn make_node(id: u32, node_type: NodeType, bounds: [i32; 4]) -> SceneNode {
        let mut n = SceneNode::container(id, bounds);
        n.node_type = node_type;
        n
    }

    fn make_graph(seq: u64, root: SceneNode) -> SceneGraph {
        SceneGraph {
            protocol: PROTOCOL_VERSION.to_string(),
            seq,
            timestamp_us: seq * 16_000,
            viewport: viewport(),
            active_window: None,
            root,
        }
    }

    #[test]
    fn test_virtual_root_zero_preserved_and_generational_ids() {
        let mut tracker = StateTracker::new();
        let mut root = make_node(0, NodeType::Container, [0, 0, 1920, 1080]);
        root.children.push(make_node(5, NodeType::Button, [10, 10, 90, 40]));

        match tracker.process_frame(make_graph(1, root)) {
            FrameOutput::Snapshot(g) => {
                assert_eq!(g.root.id, 0);
                let cid = g.root.children[0].id;
                assert_ne!(cid, 0);
                assert_eq!(id_generation(cid), 1);
                assert_eq!(id_slot(cid), 1);
            }
            _ => panic!("expected snapshot"),
        }
    }

    #[test]
    fn test_unchanged_frame_returns_unchanged() {
        let mut tracker = StateTracker::new();
        let mut root = make_node(0, NodeType::Container, [0, 0, 1920, 1080]);
        root.children.push(make_node(2, NodeType::Button, [100, 100, 200, 130]));
        tracker.process_frame(make_graph(1, root.clone()));

        match tracker.process_frame(make_graph(2, root)) {
            FrameOutput::Unchanged { seq, .. } => assert_eq!(seq, 2),
            other => panic!("expected Unchanged, got {other:?}"),
        }
    }

    #[test]
    fn test_dirty_mask_clears_none_fields() {
        let mut tracker = StateTracker::new();
        let mut btn = make_node(10, NodeType::Button, [100, 100, 200, 130]);
        btn.focused = Some(true);
        btn.hovered = Some(true);
        let mut root1 = make_node(0, NodeType::Container, [0, 0, 1920, 1080]);
        root1.children.push(btn.clone());
        let snap = match tracker.process_frame(make_graph(1, root1)) {
            FrameOutput::Snapshot(g) => g,
            _ => panic!("expected snapshot"),
        };

        let mut btn2 = btn;
        btn2.focused = None;
        btn2.hovered = None;
        let mut root2 = make_node(0, NodeType::Container, [0, 0, 1920, 1080]);
        root2.children.push(btn2);

        let diff = match tracker.process_frame(make_graph(2, root2)) {
            FrameOutput::Diff(d) => d,
            other => panic!("expected Diff, got {other:?}"),
        };

        let mut replica = snap;
        apply_diff(&mut replica, &diff);
        assert_eq!(replica.root.children[0].focused, None);
        assert_eq!(replica.root.children[0].hovered, None);
    }

    #[test]
    fn test_insert_preserves_subtree_and_applies() {
        let mut tracker = StateTracker::new();
        let root1 = make_node(0, NodeType::Container, [0, 0, 1920, 1080]);
        let mut replica = match tracker.process_frame(make_graph(1, root1)) {
            FrameOutput::Snapshot(g) => g,
            _ => panic!("expected snapshot"),
        };

        let mut modal = make_node(20, NodeType::Container, [300, 300, 700, 500]);
        modal.children.push(make_node(21, NodeType::Button, [350, 400, 450, 440]));
        let mut root2 = make_node(0, NodeType::Container, [0, 0, 1920, 1080]);
        root2.children.push(modal);

        let diff = match tracker.process_frame(make_graph(2, root2)) {
            FrameOutput::Diff(d) => d,
            other => panic!("expected Diff, got {other:?}"),
        };
        assert_eq!(diff.mutations.len(), 1);
        match &diff.mutations[0] {
            Mutation::Insert { parent_id, node } => {
                assert_eq!(*parent_id, 0);
                assert_eq!(node.children.len(), 1);
            }
            other => panic!("expected Insert, got {other:?}"),
        }

        apply_diff(&mut replica, &diff);
        assert_eq!(replica.root.children.len(), 1);
        assert_eq!(replica.root.children[0].children.len(), 1);
    }

    #[test]
    fn test_move_hint_and_move_batch() {
        let mut tracker = StateTracker::new();
        let mut root1 = make_node(0, NodeType::Container, [0, 0, 1920, 1080]);
        let mut b1 = make_node(10, NodeType::Button, [100, 200, 200, 240]);
        b1.label = Some("Item A".into());
        let mut b2 = make_node(11, NodeType::Button, [100, 260, 200, 300]);
        b2.label = Some("Item B".into());
        root1.children.push(b1.clone());
        root1.children.push(b2.clone());

        let mut replica = match tracker.process_frame(make_graph(1, root1)) {
            FrameOutput::Snapshot(g) => g,
            _ => panic!("expected snapshot"),
        };
        let id1 = replica.root.children[0].id;
        let id2 = replica.root.children[1].id;

        // Scroll up by 120px (zero IoU with original positions, preserved by move_hint).
        b1.bounds = [100, 80, 200, 120];
        b2.bounds = [100, 140, 200, 180];
        let mut root2 = make_node(0, NodeType::Container, [0, 0, 1920, 1080]);
        root2.children.push(b1);
        root2.children.push(b2);

        let diff = match tracker.process_frame_with_hint(make_graph(2, root2), Some((0, -120))) {
            FrameOutput::Diff(d) => d,
            other => panic!("expected Diff, got {other:?}"),
        };

        assert!(diff.mutations.iter().any(|m| matches!(
            m,
            Mutation::MoveBatch { dx: 0, dy: -120, ids } if ids.contains(&id1) && ids.contains(&id2)
        )));

        apply_diff(&mut replica, &diff);
        assert_eq!(replica.root.children[0].bounds, [100, 80, 200, 120]);
        assert_eq!(replica.root.children[1].bounds, [100, 140, 200, 180]);
    }

    #[test]
    fn test_reparent_and_icon_to_button_promotion() {
        let mut tracker = StateTracker::new();
        let mut icon = make_node(10, NodeType::Icon, [100, 100, 132, 132]);
        icon.phash = Some("0123456789abcdef".into());
        let mut root1 = make_node(0, NodeType::Container, [0, 0, 1920, 1080]);
        root1.children.push(icon);

        let mut replica = match tracker.process_frame(make_graph(1, root1)) {
            FrameOutput::Snapshot(g) => g,
            _ => panic!("expected snapshot"),
        };
        let stable_id = replica.root.children[0].id;

        let mut btn = make_node(10, NodeType::Button, [100, 100, 132, 132]);
        btn.phash = Some("0123456789abcdef".into());
        let mut panel = make_node(20, NodeType::Container, [50, 50, 300, 300]);
        panel.children.push(btn);
        let mut root2 = make_node(0, NodeType::Container, [0, 0, 1920, 1080]);
        root2.children.push(panel);

        let diff = match tracker.process_frame(make_graph(2, root2)) {
            FrameOutput::Diff(d) => d,
            other => panic!("expected Diff, got {other:?}"),
        };

        assert!(diff
            .mutations
            .iter()
            .any(|m| matches!(m, Mutation::Reparent { id, .. } if *id == stable_id)));

        apply_diff(&mut replica, &diff);
        assert_eq!(replica.root.children.len(), 1);
        assert_eq!(replica.root.children[0].children[0].id, stable_id);
        assert_eq!(replica.root.children[0].children[0].node_type, NodeType::Button);
    }

    #[test]
    fn test_tombstone_revives_within_300ms_and_retires_after() {
        let mut tracker = StateTracker::new();
        let mut root1 = make_node(0, NodeType::Container, [0, 0, 1920, 1080]);
        let mut btn = make_node(2, NodeType::Button, [100, 100, 200, 140]);
        btn.label = Some("Save".into());
        root1.children.push(btn.clone());

        let snap = match tracker.process_frame(make_graph(1, root1)) {
            FrameOutput::Snapshot(g) => g,
            _ => panic!("expected snapshot"),
        };
        let orig_id = snap.root.children[0].id;

        // Frame 2 at 50ms: occluded
        let mut g2 = make_graph(2, make_node(0, NodeType::Container, [0, 0, 1920, 1080]));
        g2.timestamp_us = 50_000;
        tracker.process_frame(g2);

        // Frame 3 at 200ms: reappears -> revives orig_id
        let mut root3 = make_node(0, NodeType::Container, [0, 0, 1920, 1080]);
        root3.children.push(btn.clone());
        let mut g3 = make_graph(3, root3);
        g3.timestamp_us = 200_000;
        tracker.process_frame(g3);
        assert_eq!(tracker.current_scene().unwrap().root.children[0].id, orig_id);

        // Occlude again at 250ms, then wait >300ms (600ms) -> slot recycled with gen=2
        let mut g4 = make_graph(4, make_node(0, NodeType::Container, [0, 0, 1920, 1080]));
        g4.timestamp_us = 250_000;
        tracker.process_frame(g4);

        let mut root5 = make_node(0, NodeType::Container, [0, 0, 1920, 1080]);
        root5.children.push(btn);
        let mut g5 = make_graph(5, root5);
        g5.timestamp_us = 600_000;
        tracker.process_frame(g5);
        let new_id = tracker.current_scene().unwrap().root.children[0].id;
        assert_ne!(new_id, orig_id);
        assert_eq!(id_generation(new_id), 2);
    }

    #[test]
    fn test_replaced_node_with_reused_raw_id() {
        let mut tracker = StateTracker::new();
        let mut root1 = make_node(0, NodeType::Container, [0, 0, 1920, 1080]);
        root1.children.push(make_node(2, NodeType::Button, [100, 100, 200, 130]));
        tracker.process_frame(make_graph(1, root1));

        let mut root2 = make_node(0, NodeType::Container, [0, 0, 1920, 1080]);
        root2.children.push(make_node(2, NodeType::Button, [500, 500, 600, 530]));
        match tracker.process_frame(make_graph(2, root2)) {
            FrameOutput::Diff(d) => {
                assert!(d.mutations.iter().any(|m| matches!(m, Mutation::Remove { .. })));
                assert!(d.mutations.iter().any(|m| matches!(m, Mutation::Insert { .. })));
            }
            other => panic!("expected Diff, got {other:?}"),
        }
    }
}
