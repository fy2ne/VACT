use serde::{Deserialize, Serialize};

use crate::{diff::DiffFrame, SceneGraph, Viewport};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum IpcMessage {
    Handshake {
        protocol: String,
        capabilities: Vec<String>,
    },
    HandshakeAck {
        viewport: Viewport,
    },
    Snapshot(SceneGraph),
    Diff(DiffFrame),
    Heartbeat {
        seq: u64,
        timestamp_us: u64,
    },
    Action {
        #[serde(default)]
        req_id: u64,
        action: String,
        target_id: u32,
        #[serde(skip_serializing_if = "Option::is_none")]
        text: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        delta_y: Option<i32>,
        #[serde(skip_serializing_if = "Option::is_none")]
        vk: Option<u16>,
        #[serde(skip_serializing_if = "Option::is_none")]
        label: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        action_result: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        expected_seq: Option<u64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        expected_dhash: Option<u64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        humanize: Option<bool>,
        #[serde(skip_serializing_if = "Option::is_none")]
        verify_ms: Option<u16>,
    },
    ActionResult {
        #[serde(default)]
        req_id: u64,
        action: String,
        target_id: u32,
        route: String,
        ok: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    ActionVerified {
        #[serde(default)]
        req_id: u64,
        action: String,
        target_id: u32,
        ok: bool,
        caused_deltas: u32,
        target_changed: bool,
        seq: u64,
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
}
