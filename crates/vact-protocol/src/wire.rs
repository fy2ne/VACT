use std::collections::HashMap;
use std::fmt;

use crate::diff::{DiffFrame, Mutation, NodePatch};
use crate::ipc::IpcMessage;
use crate::{NodeType, SceneGraph, SceneNode, Viewport};

pub const MAGIC: [u8; 4] = *b"VACT";
pub const WIRE_VERSION: u8 = 2;

const KIND_HANDSHAKE: u8 = 1;
const KIND_HANDSHAKE_ACK: u8 = 2;
const KIND_SNAPSHOT: u8 = 3;
const KIND_DIFF: u8 = 4;
const KIND_ACTION: u8 = 5;
const KIND_ACTION_RESULT: u8 = 6;
const KIND_ACTION_VERIFIED: u8 = 7;
const KIND_HEARTBEAT: u8 = 8;

const MUT_INSERT: u8 = 1;
const MUT_REMOVE: u8 = 2;
const MUT_UPDATE: u8 = 3;
const MUT_REPARENT: u8 = 4;
const MUT_MOVE_BATCH: u8 = 5;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WireError {
    TooShort,
    BadMagic,
    UnsupportedVersion(u8),
    UnknownKind(u8),
    InvalidUtf8,
    InvalidEnum(u8),
    CorruptData(&'static str),
}

impl fmt::Display for WireError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WireError::TooShort => write!(f, "frame too short"),
            WireError::BadMagic => write!(f, "bad magic"),
            WireError::UnsupportedVersion(v) => write!(f, "unsupported version {v}"),
            WireError::UnknownKind(k) => write!(f, "unknown message kind {k}"),
            WireError::InvalidUtf8 => write!(f, "invalid utf-8"),
            WireError::InvalidEnum(v) => write!(f, "invalid enum tag {v}"),
            WireError::CorruptData(msg) => write!(f, "corrupt data: {msg}"),
        }
    }
}

impl std::error::Error for WireError {}

#[inline]
pub fn is_vact_binary(buf: &[u8]) -> bool {
    buf.len() >= 8 && buf[0..4] == MAGIC && buf[4] == WIRE_VERSION
}

pub fn encode_ipc_binary(msg: &IpcMessage) -> Vec<u8> {
    let mut out = Vec::with_capacity(256);
    out.extend_from_slice(&MAGIC);
    out.push(WIRE_VERSION);
    let kind = match msg {
        IpcMessage::Handshake { .. } => KIND_HANDSHAKE,
        IpcMessage::HandshakeAck { .. } => KIND_HANDSHAKE_ACK,
        IpcMessage::Snapshot(_) => KIND_SNAPSHOT,
        IpcMessage::Diff(_) => KIND_DIFF,
        IpcMessage::Action { .. } => KIND_ACTION,
        IpcMessage::ActionResult { .. } => KIND_ACTION_RESULT,
        IpcMessage::ActionVerified { .. } => KIND_ACTION_VERIFIED,
        IpcMessage::Heartbeat { .. } => KIND_HEARTBEAT,
    };
    out.push(kind);
    out.extend_from_slice(&0u16.to_le_bytes());

    match msg {
        IpcMessage::Handshake {
            protocol,
            capabilities,
        } => {
            put_str(&mut out, protocol);
            put_u32(&mut out, capabilities.len() as u32);
            for cap in capabilities {
                put_str(&mut out, cap);
            }
        }
        IpcMessage::HandshakeAck { viewport } => {
            put_viewport(&mut out, viewport);
        }
        IpcMessage::Snapshot(sg) => {
            put_str(&mut out, &sg.protocol);
            put_u64(&mut out, sg.seq);
            put_u64(&mut out, sg.timestamp_us);
            put_viewport(&mut out, &sg.viewport);
            put_opt_str(&mut out, &sg.active_window);
            put_flat_subtree(&mut out, &sg.root);
        }
        IpcMessage::Diff(diff) => {
            put_u64(&mut out, diff.seq);
            put_u64(&mut out, diff.ack_seq);
            put_u32(&mut out, diff.mutations.len() as u32);
            for m in &diff.mutations {
                match m {
                    Mutation::Insert { parent_id, node } => {
                        out.push(MUT_INSERT);
                        put_u32(&mut out, *parent_id);
                        put_flat_subtree(&mut out, node);
                    }
                    Mutation::Remove { id } => {
                        out.push(MUT_REMOVE);
                        put_u32(&mut out, *id);
                    }
                    Mutation::Update { id, patch } => {
                        out.push(MUT_UPDATE);
                        put_u32(&mut out, *id);
                        put_patch(&mut out, patch);
                    }
                    Mutation::Reparent {
                        id,
                        new_parent_id,
                        index,
                    } => {
                        out.push(MUT_REPARENT);
                        put_u32(&mut out, *id);
                        put_u32(&mut out, *new_parent_id);
                        out.extend_from_slice(&index.to_le_bytes());
                    }
                    Mutation::MoveBatch { dx, dy, ids } => {
                        out.push(MUT_MOVE_BATCH);
                        put_i32(&mut out, *dx);
                        put_i32(&mut out, *dy);
                        put_u32(&mut out, ids.len() as u32);
                        for &id in ids {
                            put_u32(&mut out, id);
                        }
                    }
                }
            }
        }
        IpcMessage::Heartbeat { seq, timestamp_us } => {
            put_u64(&mut out, *seq);
            put_u64(&mut out, *timestamp_us);
        }
        IpcMessage::Action {
            req_id,
            action,
            target_id,
            text,
            delta_y,
            vk,
            label,
            action_result,
            expected_seq,
            expected_dhash,
            humanize,
            verify_ms,
        } => {
            put_u64(&mut out, *req_id);
            put_str(&mut out, action);
            put_u32(&mut out, *target_id);
            let mut flags = 0u16;
            if text.is_some() { flags |= 1 << 0; }
            if delta_y.is_some() { flags |= 1 << 1; }
            if vk.is_some() { flags |= 1 << 2; }
            if label.is_some() { flags |= 1 << 3; }
            if action_result.is_some() { flags |= 1 << 4; }
            if expected_seq.is_some() { flags |= 1 << 5; }
            if expected_dhash.is_some() { flags |= 1 << 6; }
            if humanize.is_some() { flags |= 1 << 7; }
            if verify_ms.is_some() { flags |= 1 << 8; }
            out.extend_from_slice(&flags.to_le_bytes());
            if let Some(s) = text { put_str(&mut out, s); }
            if let Some(d) = delta_y { put_i32(&mut out, *d); }
            if let Some(v) = vk { out.extend_from_slice(&v.to_le_bytes()); }
            if let Some(s) = label { put_str(&mut out, s); }
            if let Some(s) = action_result { put_str(&mut out, s); }
            if let Some(v) = expected_seq { put_u64(&mut out, *v); }
            if let Some(v) = expected_dhash { put_u64(&mut out, *v); }
            if let Some(b) = humanize { out.push(u8::from(*b)); }
            if let Some(v) = verify_ms { out.extend_from_slice(&v.to_le_bytes()); }
        }
        IpcMessage::ActionResult {
            req_id,
            action,
            target_id,
            route,
            ok,
            error,
        } => {
            put_u64(&mut out, *req_id);
            put_str(&mut out, action);
            put_u32(&mut out, *target_id);
            put_str(&mut out, route);
            out.push(u8::from(*ok));
            put_opt_str(&mut out, error);
        }
        IpcMessage::ActionVerified {
            req_id,
            action,
            target_id,
            ok,
            caused_deltas,
            target_changed,
            seq,
            error,
        } => {
            put_u64(&mut out, *req_id);
            put_str(&mut out, action);
            put_u32(&mut out, *target_id);
            out.push(u8::from(*ok));
            put_u32(&mut out, *caused_deltas);
            out.push(u8::from(*target_changed));
            put_u64(&mut out, *seq);
            put_opt_str(&mut out, error);
        }
    }

    out
}

pub fn decode_ipc_binary(buf: &[u8]) -> Result<IpcMessage, WireError> {
    if buf.len() < 8 {
        return Err(WireError::TooShort);
    }
    if buf[0..4] != MAGIC {
        return Err(WireError::BadMagic);
    }
    if buf[4] != WIRE_VERSION {
        return Err(WireError::UnsupportedVersion(buf[4]));
    }
    let kind = buf[5];
    let mut r = Reader { buf, pos: 8 };

    match kind {
        KIND_HANDSHAKE => {
            let protocol = r.get_str()?;
            let count = r.get_u32()? as usize;
            let mut capabilities = Vec::with_capacity(count.min(4096));
            for _ in 0..count {
                capabilities.push(r.get_str()?);
            }
            Ok(IpcMessage::Handshake {
                protocol,
                capabilities,
            })
        }
        KIND_HANDSHAKE_ACK => {
            let viewport = r.get_viewport()?;
            Ok(IpcMessage::HandshakeAck { viewport })
        }
        KIND_SNAPSHOT => {
            let protocol = r.get_str()?;
            let seq = r.get_u64()?;
            let timestamp_us = r.get_u64()?;
            let viewport = r.get_viewport()?;
            let active_window = r.get_opt_str()?;
            let root = r.get_flat_subtree()?;
            Ok(IpcMessage::Snapshot(SceneGraph {
                protocol,
                seq,
                timestamp_us,
                viewport,
                active_window,
                root,
            }))
        }
        KIND_DIFF => {
            let seq = r.get_u64()?;
            let ack_seq = r.get_u64()?;
            let count = r.get_u32()? as usize;
            let mut mutations = Vec::with_capacity(count.min(65536));
            for _ in 0..count {
                let tag = r.get_u8()?;
                let m = match tag {
                    MUT_INSERT => {
                        let parent_id = r.get_u32()?;
                        let node = r.get_flat_subtree()?;
                        Mutation::Insert { parent_id, node }
                    }
                    MUT_REMOVE => Mutation::Remove { id: r.get_u32()? },
                    MUT_UPDATE => {
                        let id = r.get_u32()?;
                        let patch = r.get_patch()?;
                        Mutation::Update { id, patch }
                    }
                    MUT_REPARENT => {
                        let id = r.get_u32()?;
                        let new_parent_id = r.get_u32()?;
                        let index = r.get_u16()?;
                        Mutation::Reparent {
                            id,
                            new_parent_id,
                            index,
                        }
                    }
                    MUT_MOVE_BATCH => {
                        let dx = r.get_i32()?;
                        let dy = r.get_i32()?;
                        let n = r.get_u32()? as usize;
                        let mut ids = Vec::with_capacity(n.min(65536));
                        for _ in 0..n {
                            ids.push(r.get_u32()?);
                        }
                        Mutation::MoveBatch { dx, dy, ids }
                    }
                    other => return Err(WireError::InvalidEnum(other)),
                };
                mutations.push(m);
            }
            Ok(IpcMessage::Diff(DiffFrame::new(seq, ack_seq, mutations)))
        }
        KIND_HEARTBEAT => {
            let seq = r.get_u64()?;
            let timestamp_us = r.get_u64()?;
            Ok(IpcMessage::Heartbeat { seq, timestamp_us })
        }
        KIND_ACTION => {
            let req_id = r.get_u64()?;
            let action = r.get_str()?;
            let target_id = r.get_u32()?;
            let flags = r.get_u16()?;
            let text = if flags & (1 << 0) != 0 { Some(r.get_str()?) } else { None };
            let delta_y = if flags & (1 << 1) != 0 { Some(r.get_i32()?) } else { None };
            let vk = if flags & (1 << 2) != 0 { Some(r.get_u16()?) } else { None };
            let label = if flags & (1 << 3) != 0 { Some(r.get_str()?) } else { None };
            let action_result = if flags & (1 << 4) != 0 { Some(r.get_str()?) } else { None };
            let expected_seq = if flags & (1 << 5) != 0 { Some(r.get_u64()?) } else { None };
            let expected_dhash = if flags & (1 << 6) != 0 { Some(r.get_u64()?) } else { None };
            let humanize = if flags & (1 << 7) != 0 { Some(r.get_u8()? != 0) } else { None };
            let verify_ms = if flags & (1 << 8) != 0 { Some(r.get_u16()?) } else { None };
            Ok(IpcMessage::Action {
                req_id,
                action,
                target_id,
                text,
                delta_y,
                vk,
                label,
                action_result,
                expected_seq,
                expected_dhash,
                humanize,
                verify_ms,
            })
        }
        KIND_ACTION_RESULT => {
            let req_id = r.get_u64()?;
            let action = r.get_str()?;
            let target_id = r.get_u32()?;
            let route = r.get_str()?;
            let ok = r.get_u8()? != 0;
            let error = r.get_opt_str()?;
            Ok(IpcMessage::ActionResult {
                req_id,
                action,
                target_id,
                route,
                ok,
                error,
            })
        }
        KIND_ACTION_VERIFIED => {
            let req_id = r.get_u64()?;
            let action = r.get_str()?;
            let target_id = r.get_u32()?;
            let ok = r.get_u8()? != 0;
            let caused_deltas = r.get_u32()?;
            let target_changed = r.get_u8()? != 0;
            let seq = r.get_u64()?;
            let error = r.get_opt_str()?;
            Ok(IpcMessage::ActionVerified {
                req_id,
                action,
                target_id,
                ok,
                caused_deltas,
                target_changed,
                seq,
                error,
            })
        }
        other => Err(WireError::UnknownKind(other)),
    }
}

// ── Encoding Helpers ─────────────────────────────────────────────────────────

#[inline]
fn put_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

#[inline]
fn put_i32(out: &mut Vec<u8>, v: i32) {
    out.extend_from_slice(&v.to_le_bytes());
}

#[inline]
fn put_u64(out: &mut Vec<u8>, v: u64) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn put_str(out: &mut Vec<u8>, s: &str) {
    let bytes = s.as_bytes();
    put_u32(out, bytes.len() as u32);
    out.extend_from_slice(bytes);
}

fn put_opt_str(out: &mut Vec<u8>, s: &Option<String>) {
    match s {
        Some(v) => {
            out.push(1);
            put_str(out, v);
        }
        None => out.push(0),
    }
}

fn put_opt_bool(out: &mut Vec<u8>, v: Option<bool>) {
    match v {
        None => out.push(0),
        Some(false) => out.push(1),
        Some(true) => out.push(2),
    }
}

fn put_viewport(out: &mut Vec<u8>, vp: &Viewport) {
    put_i32(out, vp.origin_x);
    put_i32(out, vp.origin_y);
    put_u32(out, vp.width);
    put_u32(out, vp.height);
    out.extend_from_slice(&vp.scale_factor.to_le_bytes());
}

fn node_type_to_u8(nt: &NodeType) -> u8 {
    match nt {
        NodeType::Container => 0,
        NodeType::Button => 1,
        NodeType::InputField => 2,
        NodeType::Text => 3,
        NodeType::Image => 4,
        NodeType::List => 5,
        NodeType::Icon => 6,
    }
}

fn u8_to_node_type(v: u8) -> Result<NodeType, WireError> {
    match v {
        0 => Ok(NodeType::Container),
        1 => Ok(NodeType::Button),
        2 => Ok(NodeType::InputField),
        3 => Ok(NodeType::Text),
        4 => Ok(NodeType::Image),
        5 => Ok(NodeType::List),
        6 => Ok(NodeType::Icon),
        _ => Err(WireError::InvalidEnum(v)),
    }
}

fn pack_opt_bool_bits(bits: &mut u16, shift: u8, v: Option<bool>) {
    if let Some(b) = v {
        *bits |= 1u16 << shift;
        if b {
            *bits |= 1u16 << (shift + 1);
        }
    }
}

fn unpack_opt_bool_bits(bits: u16, shift: u8) -> Option<bool> {
    if (bits & (1u16 << shift)) == 0 {
        None
    } else {
        Some((bits & (1u16 << (shift + 1))) != 0)
    }
}

struct StringPool<'a> {
    list: Vec<&'a str>,
    map: HashMap<&'a str, u32>,
}

impl<'a> StringPool<'a> {
    fn new() -> Self {
        Self {
            list: Vec::new(),
            map: HashMap::new(),
        }
    }

    fn intern(&mut self, s: &'a Option<String>) -> u32 {
        let Some(text) = s.as_deref() else {
            return u32::MAX;
        };
        if let Some(&idx) = self.map.get(text) {
            return idx;
        }
        let idx = self.list.len() as u32;
        self.list.push(text);
        self.map.insert(text, idx);
        idx
    }
}

fn put_flat_subtree(out: &mut Vec<u8>, root: &SceneNode) {
    struct Entry<'a> {
        parent_idx: i32,
        node: &'a SceneNode,
    }

    fn collect<'a>(node: &'a SceneNode, parent_idx: i32, entries: &mut Vec<Entry<'a>>) {
        let my_idx = entries.len() as i32;
        entries.push(Entry { parent_idx, node });
        for c in &node.children {
            collect(c, my_idx, entries);
        }
    }

    let mut entries = Vec::new();
    collect(root, -1, &mut entries);

    let mut pool = StringPool::new();
    let mut str_indices = Vec::with_capacity(entries.len());
    for e in &entries {
        let n = e.node;
        str_indices.push([
            pool.intern(&n.label),
            pool.intern(&n.value),
            pool.intern(&n.source),
            pool.intern(&n.class_name),
            pool.intern(&n.phash),
            pool.intern(&n.color),
            pool.intern(&n.color_hex),
        ]);
    }

    put_u32(out, pool.list.len() as u32);
    for s in pool.list {
        put_str(out, s);
    }

    put_u32(out, entries.len() as u32);
    for (i, e) in entries.iter().enumerate() {
        let n = e.node;
        put_u32(out, n.id);
        put_i32(out, e.parent_idx);
        out.push(node_type_to_u8(&n.node_type));

        let mut state_bits = 0u16;
        pack_opt_bool_bits(&mut state_bits, 0, n.focused);
        pack_opt_bool_bits(&mut state_bits, 2, n.interactable);
        pack_opt_bool_bits(&mut state_bits, 4, n.disabled);
        pack_opt_bool_bits(&mut state_bits, 6, n.hovered);
        pack_opt_bool_bits(&mut state_bits, 8, n.pressed);
        pack_opt_bool_bits(&mut state_bits, 10, n.animating);
        if n.velocity.is_some() {
            state_bits |= 1 << 12;
        }
        if n.motion.is_some() {
            state_bits |= 1 << 13;
        }
        out.extend_from_slice(&state_bits.to_le_bytes());

        for coord in n.bounds {
            put_i32(out, coord);
        }
        let vel = n.velocity.unwrap_or([0, 0]);
        out.extend_from_slice(&vel[0].to_le_bytes());
        out.extend_from_slice(&vel[1].to_le_bytes());
        out.push(n.motion.unwrap_or(0));

        for idx in str_indices[i] {
            put_u32(out, idx);
        }
    }
}

fn put_patch(out: &mut Vec<u8>, p: &NodePatch) {
    let mut mask = p.dirty_mask;
    if p.bounds.is_some() { mask |= NodePatch::DIRTY_BOUNDS; }
    if p.node_type.is_some() { mask |= NodePatch::DIRTY_TYPE; }
    if p.label.is_some() { mask |= NodePatch::DIRTY_LABEL; }
    if p.value.is_some() { mask |= NodePatch::DIRTY_VALUE; }
    if p.focused.is_some() { mask |= NodePatch::DIRTY_FOCUSED; }
    if p.interactable.is_some() { mask |= NodePatch::DIRTY_INTERACTABLE; }
    if p.disabled.is_some() { mask |= NodePatch::DIRTY_DISABLED; }
    if p.source.is_some() { mask |= NodePatch::DIRTY_SOURCE; }
    if p.class_name.is_some() { mask |= NodePatch::DIRTY_CLASS_NAME; }
    if p.phash.is_some() { mask |= NodePatch::DIRTY_PHASH; }
    if p.color.is_some() { mask |= NodePatch::DIRTY_COLOR; }
    if p.color_hex.is_some() { mask |= NodePatch::DIRTY_COLOR_HEX; }
    if p.hovered.is_some() { mask |= NodePatch::DIRTY_HOVERED; }
    if p.pressed.is_some() { mask |= NodePatch::DIRTY_PRESSED; }
    if p.animating.is_some() { mask |= NodePatch::DIRTY_ANIMATING; }
    if p.velocity.is_some() { mask |= NodePatch::DIRTY_VELOCITY; }
    if p.motion.is_some() { mask |= NodePatch::DIRTY_MOTION; }

    put_u32(out, mask);
    if mask & NodePatch::DIRTY_BOUNDS != 0 {
        let b = p.bounds.unwrap_or([0; 4]);
        for c in b {
            put_i32(out, c);
        }
    }
    if mask & NodePatch::DIRTY_TYPE != 0 {
        out.push(node_type_to_u8(p.node_type.as_ref().unwrap_or(&NodeType::Container)));
    }
    if mask & NodePatch::DIRTY_LABEL != 0 { put_opt_str(out, &p.label); }
    if mask & NodePatch::DIRTY_VALUE != 0 { put_opt_str(out, &p.value); }
    if mask & NodePatch::DIRTY_FOCUSED != 0 { put_opt_bool(out, p.focused); }
    if mask & NodePatch::DIRTY_INTERACTABLE != 0 { put_opt_bool(out, p.interactable); }
    if mask & NodePatch::DIRTY_DISABLED != 0 { put_opt_bool(out, p.disabled); }
    if mask & NodePatch::DIRTY_SOURCE != 0 { put_opt_str(out, &p.source); }
    if mask & NodePatch::DIRTY_CLASS_NAME != 0 { put_opt_str(out, &p.class_name); }
    if mask & NodePatch::DIRTY_PHASH != 0 { put_opt_str(out, &p.phash); }
    if mask & NodePatch::DIRTY_COLOR != 0 { put_opt_str(out, &p.color); }
    if mask & NodePatch::DIRTY_COLOR_HEX != 0 { put_opt_str(out, &p.color_hex); }
    if mask & NodePatch::DIRTY_HOVERED != 0 { put_opt_bool(out, p.hovered); }
    if mask & NodePatch::DIRTY_PRESSED != 0 { put_opt_bool(out, p.pressed); }
    if mask & NodePatch::DIRTY_ANIMATING != 0 { put_opt_bool(out, p.animating); }
    if mask & NodePatch::DIRTY_VELOCITY != 0 {
        match p.velocity {
            Some([vx, vy]) => {
                out.push(1);
                out.extend_from_slice(&vx.to_le_bytes());
                out.extend_from_slice(&vy.to_le_bytes());
            }
            None => out.push(0),
        }
    }
    if mask & NodePatch::DIRTY_MOTION != 0 {
        match p.motion {
            Some(v) => {
                out.push(1);
                out.push(v);
            }
            None => out.push(0),
        }
    }
}

// ── Decoding Helpers ─────────────────────────────────────────────────────────

struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], WireError> {
        if self.pos.saturating_add(n) > self.buf.len() {
            return Err(WireError::TooShort);
        }
        let slice = &self.buf[self.pos..self.pos + n];
        self.pos += n;
        Ok(slice)
    }

    fn get_u8(&mut self) -> Result<u8, WireError> {
        Ok(self.take(1)?[0])
    }

    fn get_u16(&mut self) -> Result<u16, WireError> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }

    fn get_i16(&mut self) -> Result<i16, WireError> {
        Ok(i16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }

    fn get_u32(&mut self) -> Result<u32, WireError> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    fn get_i32(&mut self) -> Result<i32, WireError> {
        Ok(i32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    fn get_u64(&mut self) -> Result<u64, WireError> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }

    fn get_f32(&mut self) -> Result<f32, WireError> {
        Ok(f32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    fn get_str(&mut self) -> Result<String, WireError> {
        let len = self.get_u32()? as usize;
        let bytes = self.take(len)?;
        std::str::from_utf8(bytes)
            .map(|s| s.to_string())
            .map_err(|_| WireError::InvalidUtf8)
    }

    fn get_opt_str(&mut self) -> Result<Option<String>, WireError> {
        match self.get_u8()? {
            0 => Ok(None),
            1 => Ok(Some(self.get_str()?)),
            other => Err(WireError::InvalidEnum(other)),
        }
    }

    fn get_opt_bool(&mut self) -> Result<Option<bool>, WireError> {
        match self.get_u8()? {
            0 => Ok(None),
            1 => Ok(Some(false)),
            2 => Ok(Some(true)),
            other => Err(WireError::InvalidEnum(other)),
        }
    }

    fn get_viewport(&mut self) -> Result<Viewport, WireError> {
        let origin_x = self.get_i32()?;
        let origin_y = self.get_i32()?;
        let width = self.get_u32()?;
        let height = self.get_u32()?;
        let scale_factor = self.get_f32()?;
        Ok(Viewport {
            origin_x,
            origin_y,
            width,
            height,
            scale_factor,
        })
    }

    fn get_flat_subtree(&mut self) -> Result<SceneNode, WireError> {
        let str_count = self.get_u32()? as usize;
        let mut strings = Vec::with_capacity(str_count.min(65536));
        for _ in 0..str_count {
            strings.push(self.get_str()?);
        }

        let node_count = self.get_u32()? as usize;
        if node_count == 0 {
            return Err(WireError::CorruptData("empty flat node table"));
        }

        let resolve_str = |idx: u32| -> Result<Option<String>, WireError> {
            if idx == u32::MAX {
                Ok(None)
            } else {
                strings
                    .get(idx as usize)
                    .cloned()
                    .map(Some)
                    .ok_or(WireError::CorruptData("string index out of bounds"))
            }
        };

        let mut nodes: Vec<(i32, SceneNode)> = Vec::with_capacity(node_count.min(65536));
        for _ in 0..node_count {
            let id = self.get_u32()?;
            let parent_idx = self.get_i32()?;
            let node_type = u8_to_node_type(self.get_u8()?)?;
            let state_bits = self.get_u16()?;
            let bounds = [
                self.get_i32()?,
                self.get_i32()?,
                self.get_i32()?,
                self.get_i32()?,
            ];
            let vx = self.get_i16()?;
            let vy = self.get_i16()?;
            let motion_val = self.get_u8()?;

            let label = resolve_str(self.get_u32()?)?;
            let value = resolve_str(self.get_u32()?)?;
            let source = resolve_str(self.get_u32()?)?;
            let class_name = resolve_str(self.get_u32()?)?;
            let phash = resolve_str(self.get_u32()?)?;
            let color = resolve_str(self.get_u32()?)?;
            let color_hex = resolve_str(self.get_u32()?)?;

            let node = SceneNode {
                id,
                node_type,
                bounds,
                label,
                value,
                focused: unpack_opt_bool_bits(state_bits, 0),
                interactable: unpack_opt_bool_bits(state_bits, 2),
                disabled: unpack_opt_bool_bits(state_bits, 4),
                hovered: unpack_opt_bool_bits(state_bits, 6),
                pressed: unpack_opt_bool_bits(state_bits, 8),
                animating: unpack_opt_bool_bits(state_bits, 10),
                velocity: if state_bits & (1 << 12) != 0 { Some([vx, vy]) } else { None },
                motion: if state_bits & (1 << 13) != 0 { Some(motion_val) } else { None },
                children: Vec::new(),
                source,
                class_name,
                phash,
                color,
                color_hex,
            };
            nodes.push((parent_idx, node));
        }

        // Reverse-order attachment guarantees parent_idx < current index in pre-order table.
        for i in (1..nodes.len()).rev() {
            let (parent_idx, node) = nodes.swap_remove(i);
            if parent_idx < 0 || (parent_idx as usize) >= i {
                return Err(WireError::CorruptData("invalid parent index"));
            }
            nodes[parent_idx as usize].1.children.push(node);
        }
        // Reverse children back into original pre-order sequence.
        fn reverse_children(n: &mut SceneNode) {
            n.children.reverse();
            for c in &mut n.children {
                reverse_children(c);
            }
        }
        let (_, mut root) = nodes.into_iter().next().unwrap();
        reverse_children(&mut root);
        Ok(root)
    }

    fn get_patch(&mut self) -> Result<NodePatch, WireError> {
        let mask = self.get_u32()?;
        let mut p = NodePatch {
            dirty_mask: mask,
            ..Default::default()
        };
        if mask & NodePatch::DIRTY_BOUNDS != 0 {
            p.bounds = Some([
                self.get_i32()?,
                self.get_i32()?,
                self.get_i32()?,
                self.get_i32()?,
            ]);
        }
        if mask & NodePatch::DIRTY_TYPE != 0 {
            p.node_type = Some(u8_to_node_type(self.get_u8()?)?);
        }
        if mask & NodePatch::DIRTY_LABEL != 0 { p.label = self.get_opt_str()?; }
        if mask & NodePatch::DIRTY_VALUE != 0 { p.value = self.get_opt_str()?; }
        if mask & NodePatch::DIRTY_FOCUSED != 0 { p.focused = self.get_opt_bool()?; }
        if mask & NodePatch::DIRTY_INTERACTABLE != 0 { p.interactable = self.get_opt_bool()?; }
        if mask & NodePatch::DIRTY_DISABLED != 0 { p.disabled = self.get_opt_bool()?; }
        if mask & NodePatch::DIRTY_SOURCE != 0 { p.source = self.get_opt_str()?; }
        if mask & NodePatch::DIRTY_CLASS_NAME != 0 { p.class_name = self.get_opt_str()?; }
        if mask & NodePatch::DIRTY_PHASH != 0 { p.phash = self.get_opt_str()?; }
        if mask & NodePatch::DIRTY_COLOR != 0 { p.color = self.get_opt_str()?; }
        if mask & NodePatch::DIRTY_COLOR_HEX != 0 { p.color_hex = self.get_opt_str()?; }
        if mask & NodePatch::DIRTY_HOVERED != 0 { p.hovered = self.get_opt_bool()?; }
        if mask & NodePatch::DIRTY_PRESSED != 0 { p.pressed = self.get_opt_bool()?; }
        if mask & NodePatch::DIRTY_ANIMATING != 0 { p.animating = self.get_opt_bool()?; }
        if mask & NodePatch::DIRTY_VELOCITY != 0 {
            p.velocity = match self.get_u8()? {
                0 => None,
                1 => Some([self.get_i16()?, self.get_i16()?]),
                other => return Err(WireError::InvalidEnum(other)),
            };
        }
        if mask & NodePatch::DIRTY_MOTION != 0 {
            p.motion = match self.get_u8()? {
                0 => None,
                1 => Some(self.get_u8()?),
                other => return Err(WireError::InvalidEnum(other)),
            };
        }
        Ok(p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PROTOCOL_VERSION;

    #[test]
    fn test_binary_roundtrip_all_variants() {
        let mut child = SceneNode::container(100, [-500, 100, -300, 140]);
        child.node_type = NodeType::Button;
        child.label = Some("Save".into());
        child.focused = Some(true);
        child.hovered = Some(true);
        child.pressed = Some(false);
        child.animating = Some(true);
        child.velocity = Some([-4, 8]);
        child.motion = Some(77);
        child.source = Some("ocr".into());
        child.color = Some("blue".into());
        child.color_hex = Some("#0000FF".into());

        let mut root = SceneNode::container(0, [-1920, 0, 1920, 1080]);
        root.children.push(child.clone());

        let sg = SceneGraph::new(
            42,
            1_700_000_000,
            Viewport::with_origin(-1920, 0, 3840, 1080, 1.5),
            Some("Editor".into()),
            root,
        );

        let messages = vec![
            IpcMessage::Handshake {
                protocol: PROTOCOL_VERSION.into(),
                capabilities: vec!["binary".into(), "deltas".into()],
            },
            IpcMessage::HandshakeAck {
                viewport: Viewport::with_origin(-1920, 0, 3840, 1080, 1.5),
            },
            IpcMessage::Snapshot(sg),
            IpcMessage::Diff(DiffFrame::new(
                43,
                42,
                vec![
                    Mutation::Insert {
                        parent_id: 0,
                        node: child,
                    },
                    Mutation::Remove { id: 99 },
                    Mutation::Reparent {
                        id: 100,
                        new_parent_id: 200,
                        index: 2,
                    },
                    Mutation::MoveBatch {
                        dx: 0,
                        dy: -60,
                        ids: vec![10, 11, 12],
                    },
                    Mutation::Update {
                        id: 100,
                        patch: NodePatch {
                            dirty_mask: NodePatch::DIRTY_FOCUSED | NodePatch::DIRTY_LABEL,
                            focused: None,
                            label: Some("Saved".into()),
                            ..Default::default()
                        },
                    },
                ],
            )),
            IpcMessage::Heartbeat {
                seq: 44,
                timestamp_us: 1_700_050_000,
            },
            IpcMessage::Action {
                req_id: 7,
                action: "CLICK".into(),
                target_id: 100,
                text: None,
                delta_y: None,
                vk: None,
                label: Some("Save".into()),
                action_result: None,
                expected_seq: Some(43),
                expected_dhash: Some(0xdeadbeef),
                humanize: Some(false),
                verify_ms: Some(80),
            },
            IpcMessage::ActionResult {
                req_id: 7,
                action: "CLICK".into(),
                target_id: 100,
                route: "direct".into(),
                ok: true,
                error: None,
            },
            IpcMessage::ActionVerified {
                req_id: 7,
                action: "CLICK".into(),
                target_id: 100,
                ok: true,
                caused_deltas: 2,
                target_changed: true,
                seq: 44,
                error: None,
            },
        ];

        for msg in messages {
            let bytes = encode_ipc_binary(&msg);
            assert!(is_vact_binary(&bytes));
            let decoded = decode_ipc_binary(&bytes).expect("decode failed");
            assert_eq!(decoded, msg);
        }
    }

    #[test]
    fn test_binary_corrupt_header() {
        assert_eq!(decode_ipc_binary(&[0, 1, 2]), Err(WireError::TooShort));
        assert_eq!(decode_ipc_binary(b"NOPE\x02\x01\x00\x00"), Err(WireError::BadMagic));
        assert_eq!(
            decode_ipc_binary(b"VACT\x01\x01\x00\x00"),
            Err(WireError::UnsupportedVersion(1))
        );
    }
}
