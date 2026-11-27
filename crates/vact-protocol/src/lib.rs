use serde::{Deserialize, Serialize};

pub mod diff;
pub mod ipc;
pub mod scene;
pub mod wire;

pub const PROTOCOL_VERSION: &str = "VACT/2.0";

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum NodeType {
    Container,
    Button,
    InputField,
    Text,
    Image,
    List,
    Icon,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SceneNode {
    pub id: u32,
    #[serde(rename = "type")]
    pub node_type: NodeType,
    pub bounds: [i32; 4],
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
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub children: Vec<SceneNode>,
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

impl SceneNode {
    pub fn container(id: u32, bounds: [i32; 4]) -> Self {
        Self {
            id,
            node_type: NodeType::Container,
            bounds,
            label: None,
            value: None,
            focused: None,
            interactable: None,
            disabled: None,
            hovered: None,
            pressed: None,
            animating: None,
            velocity: None,
            motion: None,
            children: Vec::new(),
            source: None,
            class_name: None,
            phash: None,
            color: None,
            color_hex: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Viewport {
    #[serde(default)]
    pub origin_x: i32,
    #[serde(default)]
    pub origin_y: i32,
    pub width: u32,
    pub height: u32,
    pub scale_factor: f32,
}

impl Viewport {
    pub fn new(width: u32, height: u32, scale_factor: f32) -> Self {
        Self {
            origin_x: 0,
            origin_y: 0,
            width,
            height,
            scale_factor,
        }
    }

    pub fn with_origin(
        origin_x: i32,
        origin_y: i32,
        width: u32,
        height: u32,
        scale_factor: f32,
    ) -> Self {
        Self {
            origin_x,
            origin_y,
            width,
            height,
            scale_factor,
        }
    }
}

impl Default for Viewport {
    fn default() -> Self {
        Self::new(0, 0, 1.0)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SceneGraph {
    pub protocol: String,
    pub seq: u64,
    pub timestamp_us: u64,
    pub viewport: Viewport,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_window: Option<String>,
    pub root: SceneNode,
}

impl SceneGraph {
    pub fn new(
        seq: u64,
        timestamp_us: u64,
        viewport: Viewport,
        active_window: Option<String>,
        root: SceneNode,
    ) -> Self {
        Self {
            protocol: PROTOCOL_VERSION.to_string(),
            seq,
            timestamp_us,
            viewport,
            active_window,
            root,
        }
    }
}
