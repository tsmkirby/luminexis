//! Local adjustment layers stored with each Develop history snapshot.

use lx_mask::{Mode, Pos, Shape};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    pub id: u64,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<u64>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub group: bool,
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
            parent: None,
            group: false,
            components: Vec::new(),
            enabled: true,
            invert: false,
            opacity: 1.0,
            refine: 0.0,
            adjustments: Adjustments::default(),
        }
    }

    pub fn group(id: u64) -> Self {
        Self { name: format!("Group {id}"), group: true, ..Self::new(id) }
    }

    pub fn has_coverage(&self) -> bool {
        self.group || !self.components.is_empty()
    }
}

fn is_false(value: &bool) -> bool { !value }

/// Stable tree order. The catalogue order stays independent so moving a node
/// never moves a raster consumer ahead of its source.
pub fn tree_order(layers: &[Layer]) -> Vec<(usize, usize, bool)> {
    let mut children = std::collections::HashMap::<Option<u64>, Vec<usize>>::new();
    for (index, layer) in layers.iter().enumerate() {
        children.entry(layer.parent).or_default().push(index);
    }
    let mut ordered = Vec::with_capacity(layers.len());
    let mut pending: Vec<_> = children.remove(&None).unwrap_or_default().into_iter()
        .rev().map(|index| (index, 0, true)).collect();
    while let Some((index, depth, ancestors_enabled)) = pending.pop() {
        let layer = &layers[index];
        let enabled = ancestors_enabled && layer.enabled;
        ordered.push((index, depth, enabled));
        if layer.group {
            pending.extend(children.remove(&Some(layer.id)).unwrap_or_default().into_iter()
                .rev().map(|index| (index, depth + 1, enabled)));
        }
    }
    ordered
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Adjustments {
    pub exposure: f32,
    pub sharpening: f32,
    pub defringe: f32,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub local: BTreeMap<String, f32>,
}

impl Adjustments {
    pub fn local_value(&self, key: &str) -> f32 {
        self.local.get(key).copied().unwrap_or_default()
    }

    pub fn set_local_value(&mut self, key: &str, value: f32) {
        if value == 0.0 {
            self.local.remove(key);
        } else {
            self.local.insert(key.into(), value);
        }
    }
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
