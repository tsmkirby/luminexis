//! Darktable 5.6.2 ashift parameter ABI, perspective warp and fitting primitives.

mod lsd;
pub use lsd::{detect, structure};
mod warp;
pub use warp::*;

pub mod simplex;

pub const PARAMS_SIZE: usize = 892;
pub const MAX_SAVED_LINES: usize = 50;

#[derive(Clone, Debug, PartialEq)]
pub struct Params {
    pub rotation: f32,
    pub lens_shift_v: f32,
    pub lens_shift_h: f32,
    pub shear: f32,
    pub focal_length: f32,
    pub crop_factor: f32,
    pub orthocorrection: f32,
    pub aspect: f32,
    pub mode: i32,
    pub crop_mode: i32,
    pub crop: [f32; 4],
    pub saved_lines: [[f32; 4]; MAX_SAVED_LINES],
    pub saved_line_count: i32,
    pub saved_quad: [f32; 8],
}

impl Params {
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let bytes: &[u8; PARAMS_SIZE] = bytes.try_into().ok()?;
        let word = |index: usize| {
            let offset = index * 4;
            u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
        };
        let float = |index| f32::from_bits(word(index));
        Some(Self {
            rotation: float(0),
            lens_shift_v: float(1),
            lens_shift_h: float(2),
            shear: float(3),
            focal_length: float(4),
            crop_factor: float(5),
            orthocorrection: float(6),
            aspect: float(7),
            mode: word(8) as i32,
            crop_mode: word(9) as i32,
            crop: std::array::from_fn(|index| float(10 + index)),
            saved_lines: std::array::from_fn(|line| {
                std::array::from_fn(|index| float(14 + line * 4 + index))
            }),
            saved_line_count: word(214) as i32,
            saved_quad: std::array::from_fn(|index| float(215 + index)),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Data {
    pub rotation: f32,
    pub lens_shift_v: f32,
    pub lens_shift_h: f32,
    pub shear: f32,
    pub focal_length: f32,
    pub orthocorrection: f32,
    pub aspect: f32,
    pub crop: [f32; 4],
}

/// Commit the v5 parameters for one pipe piece (ashift.c:5590–5628).
pub fn commit_params(params: &Params, focused: bool) -> Data {
    let (focal_length, orthocorrection, aspect) = if params.mode == 0 {
        (28.0, 0.0, 1.0)
    } else {
        (
            params.focal_length * params.crop_factor,
            params.orthocorrection,
            params.aspect,
        )
    };
    let crop = if focused || params.crop.iter().any(|edge| edge.is_nan()) {
        [0.0, 1.0, 0.0, 1.0]
    } else {
        params.crop
    };
    Data {
        rotation: params.rotation,
        lens_shift_v: params.lens_shift_v,
        lens_shift_h: params.lens_shift_h,
        shear: params.shear,
        focal_length,
        orthocorrection,
        aspect,
        crop,
    }
}

