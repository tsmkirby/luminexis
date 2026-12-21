//! Native darktable blending primitives.
//!
//! The pipeline supplies module outputs and registered mask planes. Multiple
//! module instances in a layer can borrow the same plane for their blend.

pub mod channel_display;
pub mod display;
pub mod drawn;
pub mod lab;
pub mod mask_profile;
pub mod ranges;
pub mod refinement;
pub mod raw;
pub mod rgb_mask;
pub mod scene;

mod color;
mod parametric;
mod rsqrt_table;

// The same Intel reciprocal table used to reproduce the shipped RCD object.
#[allow(dead_code)]
#[path = "../../lx-op-demosaic-rcd/src/rcp_table.rs"]
mod reciprocal;

/// Color spaces supported by the four-channel blend operators.
#[derive(Clone, Copy, Debug)]
pub enum ColorSpace {
    SceneRgb,
    DisplayRgb,
    Lab,
}

/// Pixel region in a pipeline stage's coordinate system.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Roi {
    pub x: i32,
    pub y: i32,
    pub width: usize,
    pub height: usize,
    pub scale: f32,
}

impl Roi {
    /// Whether a blend can sample every output pixel directly from this input.
    pub fn contains(self, output: Self) -> bool {
        self.offset_of(output).is_some()
    }

    fn area(self) -> Option<usize> {
        self.width.checked_mul(self.height)
    }

    fn offset_of(self, other: Self) -> Option<(usize, usize)> {
        let x = usize::try_from(i64::from(other.x) - i64::from(self.x)).ok()?;
        let y = usize::try_from(i64::from(other.y) - i64::from(self.y)).ok()?;
        (self.scale == other.scale
            && x.checked_add(other.width)? <= self.width
            && y.checked_add(other.height)? <= self.height)
            .then_some((x, y))
    }
}

/// A tightly packed weight plane registered to one module output ROI.
#[derive(Clone, Copy, Debug)]
pub struct MaskPlane<'a> {
    roi: Roi,
    weights: &'a [f32],
}

impl<'a> MaskPlane<'a> {
    pub fn new(roi: Roi, weights: &'a [f32]) -> Result<Self, BlendError> {
        if roi.area() != Some(weights.len()) {
            return Err(BlendError::BufferSize);
        }
        Ok(Self { roi, weights })
    }

    pub fn roi(self) -> Roi {
        self.roi
    }

    pub fn weights(self) -> &'a [f32] {
        self.weights
    }
}

/// How a registered component combines with the accumulated layer weights.
#[derive(Clone, Copy, Debug)]
pub enum MaskCombine {
    Add,
    Subtract,
    Intersect,
}

/// Combine aligned AI, drawn or parametric planes in layer order, starting
/// from zero coverage. Apply consumer opacity after composing the layer.
pub fn compose_mask<'a>(
    roi: Roi,
    components: &[(MaskPlane<'_>, MaskCombine)],
    weights: &'a mut [f32],
) -> Result<MaskPlane<'a>, BlendError> {
    if roi.area() != Some(weights.len()) {
        return Err(BlendError::BufferSize);
    }
    if components.iter().any(|(plane, _)| plane.roi != roi) {
        return Err(BlendError::IncompatibleRoi);
    }
    weights.fill(0.0);
    for (plane, combine) in components {
        match combine {
            MaskCombine::Add => {
                for (weight, &component) in weights.iter_mut().zip(plane.weights) {
                    *weight = *weight + component - *weight * component;
                }
            }
            MaskCombine::Subtract => {
                for (weight, &component) in weights.iter_mut().zip(plane.weights) {
                    *weight *= 1.0 - component;
                }
            }
            MaskCombine::Intersect => {
                for (weight, &component) in weights.iter_mut().zip(plane.weights) {
                    *weight *= component;
                }
            }
        }
    }
    Ok(MaskPlane { roi, weights })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BlendError {
    BufferSize,
    IncompatibleRoi,
}

impl std::fmt::Display for BlendError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::BufferSize => "buffer length differs from the ROI area",
            Self::IncompatibleRoi => "input, output and mask regions are incompatible",
        })
    }
}

impl std::error::Error for BlendError {}

/// darktable's serialized mode byte and reverse flag.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BlendMode(u32);

impl BlendMode {
    pub const NORMAL: Self = Self(0x18);
    pub const REVERSE: u32 = 0x80000000;

    pub const fn from_bits(bits: u32) -> Self {
        Self(bits)
    }

    pub const fn bits(self) -> u32 {
        self.0
    }

    pub const fn reversed(self) -> bool {
        self.0 & Self::REVERSE != 0
    }
}
