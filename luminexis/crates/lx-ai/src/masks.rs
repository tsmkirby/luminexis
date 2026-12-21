//! Full-resolution mask components for the native blend pipeline.

use lx_blend::{BlendError, MaskPlane, Roi};
use lx_mask::{Shape, WeightContext};

use crate::depth::{self, Depth};
use crate::landscape::{self, Group, Scene};
use crate::runtime::{Error, Result};
use crate::sam::{Embedding, Prompt, Sam};
use crate::sam3::{self, Piece};
use crate::sky::{self, Decode, Frame, Prior, Times};
use crate::{Mask, Rgb8, Subject, refine};

impl Mask {
    /// Borrow a full-resolution mask in the producer's coordinate system.
    pub fn plane(&self, roi: Roi) -> std::result::Result<MaskPlane<'_>, BlendError> {
        if (roi.width, roi.height) != (self.width, self.height) {
            return Err(BlendError::IncompatibleRoi);
        }
        MaskPlane::new(roi, &self.data)
    }
}

/// Run BiRefNet and snap its matte to the picture. Use a single result for
/// both the subject and its background complement.
pub fn subject(model: &mut Subject, picture: &Rgb8, size: (usize, usize)) -> Result<Mask> {
    let mask = model.mask(picture)?;
    Ok(guided_matte(&mask, picture, size))
}

pub fn background(subject: &Mask) -> Mask {
    byte_matte(subject, |v| 255 - v)
}

/// Decode SAM clicks and boxes from a cached embedding. Prompt positions
/// are fractions of image width and height, respectively.
pub fn object(
    sam: &mut Sam,
    embedding: &Embedding,
    prompts: &[Prompt],
    picture: &Rgb8,
    size: (usize, usize),
) -> Result<Mask> {
    let (mask, _) = sam.decode(embedding, prompts)?;
    Ok(guided_matte(&mask, picture, size))
}

/// Produce the sky component from EoMT's prior, optionally using SAM for
/// the outline. A scene with no sky returns a zero-weight plane.
pub fn sky(
    prior: &Prior,
    frame: &Frame<'_>,
    picks: &[([f32; 2], bool)],
    decode: Option<&mut Decode>,
    size: (usize, usize),
    times: &mut Times,
) -> Result<Mask> {
    match sky::find(prior, frame, picks, decode, size, times)? {
        sky::Found::Sky { matte, .. } => Ok(byte_matte(&matte, |v| v)),
        sky::Found::None(_) => Ok(empty(size)),
    }
}

/// Produce one landscape component from a shared EoMT scene.
/// For groups capped by sky, pass the unquantized, unpicked matte from
/// [`landscape::found_sky`].
pub fn landscape(
    scene: &Scene,
    group: Group,
    frame: &Frame<'_>,
    size: (usize, usize),
    sky: Option<&Mask>,
) -> Mask {
    match landscape::find(scene, group, frame, size, sky) {
        landscape::Found::Shape { matte, .. } => byte_matte(&matte, |v| v),
        landscape::Found::None(_) => empty(size),
    }
}

/// Draw SAM 3 pieces returned by [`sam3::find`] at the full photo dimensions.
pub fn people_parts(pieces: &[Piece], picture: (usize, usize), size: (usize, usize)) -> Mask {
    let data = sam3::draw(pieces, picture, size);
    byte_matte(&Mask::new(size.0, size.1, data), |v| v)
}

/// Produce GreyCard's normalized 16-bit depth map for reuse by range edits.
pub fn depth_map(model: &mut Depth, picture: &Rgb8, size: (usize, usize)) -> Result<Vec<u16>> {
    let raw = model.raw(picture)?;
    let edged = depth::upsample(
        &raw.normalized(),
        &picture.luma(),
        picture.width,
        picture.height,
    )?;
    Ok(depth::to_u16(&edged.resampled(size.0, size.1)))
}

/// Run the existing mask engine's depth range over the depth map. Adjusting
/// range limits only recomputes the weights.
pub fn depth_range(map: &[u16], shape: &Shape, size: (usize, usize)) -> Result<Mask> {
    if !matches!(shape, Shape::Depth { .. }) || size.0.checked_mul(size.1) != Some(map.len()) {
        return Err(Error::Shape(
            "depth range requires a matching depth plane".into(),
        ));
    }
    let data = map
        .iter()
        .map(|&v| {
            let ctx = WeightContext {
                sample: None,
                depth: Some(f32::from(v) / 65535.0),
                aspect: size.1 as f32 / size.0 as f32,
                maps: &|_| None,
            };
            shape.weight(0.0, 0.0, &ctx)
        })
        .collect();
    Ok(Mask::new(size.0, size.1, data))
}

fn guided_matte(mask: &Mask, picture: &Rgb8, size: (usize, usize)) -> Mask {
    let radius = (picture.width / 256).max(2);
    let refined = refine(
        mask,
        &picture.luma(),
        picture.width,
        picture.height,
        radius,
        1e-3,
    );
    byte_matte(&refined.resampled(size.0, size.1), |v| v)
}

fn byte_matte(mask: &Mask, transform: impl Fn(u8) -> u8) -> Mask {
    let data = mask
        .to_u8()
        .into_iter()
        .map(|v| f32::from(transform(v)) / 255.0)
        .collect();
    Mask::new(mask.width, mask.height, data)
}

fn empty((width, height): (usize, usize)) -> Mask {
    Mask::new(width, height, vec![0.0; width * height])
}

#[cfg(test)]
mod tests {
    use super::*;
    use lx_mask::WeightMapRef;

    #[test]
    fn mask_plane_requires_matching_registration() {
        let mask = Mask::new(2, 1, vec![0.25, 0.75]);
        let roi = Roi {
            x: 5,
            y: 8,
            width: 2,
            height: 1,
            scale: 1.0,
        };
        assert!(mask.plane(roi).is_ok());
        let transposed = Roi {
            width: 1,
            height: 2,
            ..roi
        };
        assert!(matches!(
            mask.plane(transposed),
            Err(BlendError::IncompatibleRoi)
        ));
    }

    #[test]
    fn ai_plane_combines_with_drawn_and_parametric_weights() {
        use lx_blend::{BlendMode, MaskCombine, compose_mask, raw};

        let roi = Roi {
            x: 5,
            y: 8,
            width: 2,
            height: 1,
            scale: 0.5,
        };
        let ai = Mask::new(2, 1, vec![0.25, 0.75]);
        let drawn = MaskPlane::new(roi, &[0.5, 0.0]).unwrap();
        let range = MaskPlane::new(roi, &[0.5, 1.0]).unwrap();
        let components = [
            (ai.plane(roi).unwrap(), MaskCombine::Add),
            (drawn, MaskCombine::Subtract),
            (range, MaskCombine::Intersect),
        ];
        let mut weights = [0.0; 2];
        let layer = compose_mask(roi, &components, &mut weights).unwrap();
        let mut output = [1.0; 2];
        raw::blend(
            &[0.0; 2],
            roi,
            &mut output,
            roi,
            layer,
            BlendMode::NORMAL,
            false,
        )
        .unwrap();
        assert_eq!(
            output.map(f32::to_bits),
            [0.0625f32, 0.75].map(f32::to_bits)
        );

        let wrong_roi = Roi { x: 6, ..roi };
        assert_eq!(
            compose_mask(wrong_roi, &components, &mut weights).unwrap_err(),
            BlendError::IncompatibleRoi
        );
        assert_eq!(weights.map(f32::to_bits), output.map(f32::to_bits));
    }

    #[test]
    fn depth_range_keeps_open_endpoints_and_is_reversible() {
        let reference = WeightMapRef {
            id: "depth".into(),
            width: 3,
            height: 1,
        };
        let values = [0, 32768, 65535];
        let shape = |near, far| Shape::Depth {
            near,
            far,
            near_feather: 0.0,
            far_feather: 0.0,
            map: reference.clone(),
        };
        assert_eq!(
            depth_range(&values, &shape(0.0, 1.0), (3, 1)).unwrap().data,
            [1.0; 3]
        );
        let middle = depth_range(&values, &shape(0.75, 0.25), (3, 1)).unwrap();
        assert_eq!(middle.data, [0.0, 1.0, 0.0]);
    }
}
