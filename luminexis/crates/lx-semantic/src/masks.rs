//! Local adjustment layers stored with each Develop history snapshot.

use lx_mask::{Mode, Pos, Shape};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    pub id: u64,
    pub name: String,
    pub components: Vec<Component>,
    pub enabled: bool,
    pub invert: bool,
    pub opacity: f32,
    pub refine: f32,
    pub adjustments: Adjustments,
}

impl Layer {
    pub fn new(id: u64) -> Self {
        Self {
            id,
            name: format!("Mask {id}"),
            components: Vec::new(),
            enabled: true,
            invert: false,
            opacity: 1.0,
            refine: 0.0,
            adjustments: Adjustments::default(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Adjustments {
    pub exposure: f32,
    pub sharpening: f32,
    pub defringe: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Component {
    pub source: Source,
    pub mode: Mode,
    pub invert: bool,
}

impl Component {
    pub fn new(source: Source) -> Self {
        Self {
            source,
            mode: Mode::Add,
            invert: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Source {
    Geometry {
        shape: Shape,
    },
    Circle {
        center: Pos,
        radius: f32,
        feather: f32,
    },
    Ellipse {
        center: Pos,
        radii: Pos,
        feather: f32,
    },
    Path {
        points: Vec<Pos>,
        feather: f32,
    },
    Parametric {
        channel: u8,
        points: [f32; 4],
    },
    Details {
        threshold: f32,
    },
    Ai {
        kind: AiKind,
        map: Raster,
        #[serde(default)]
        depth: DepthRange,
    },
    Reuse {
        layer: u64,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiKind {
    Subject,
    Background,
    Sky,
    People,
    Object,
    Depth,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct DepthRange {
    pub near: f32,
    pub far: f32,
}

impl Default for DepthRange {
    fn default() -> Self {
        Self {
            near: 0.0,
            far: 0.45,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Raster {
    pub width: u32,
    pub height: u32,
    pub values: Arc<[u16]>,
}
