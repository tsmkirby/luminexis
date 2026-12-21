//! Native RAW decode and the input layout consumed by darktable's rawprepare.

use std::path::Path;
use std::sync::OnceLock;

use lx_rawspeed::common::{RawImage, RawImageType};
use lx_rawspeed::io::{self, Buffer};
use lx_rawspeed::metadata::{CameraMetadata, ColorFilterArray};
use lx_rawspeed::{Error, ErrorKind, Result, decoders};

/// Tightly packed, uncropped samples. Linear RAW uses RGBA with alpha zero.
pub enum RawPixels {
    MosaicU16(Vec<u16>),
    MosaicF32(Vec<f32>),
    LinearRgba(Vec<f32>),
}

pub struct RawInput {
    pub pixels: RawPixels,
    pub width: u32,
    pub height: u32,
    /// Left, top, right and bottom margins in uncropped pixel coordinates.
    pub crop: [u32; 4],
    pub black: u16,
    pub black_separate: [u16; 4],
    pub white: u32,
    /// Bayer filters at the uncropped origin, 9 for X-Trans, 0 for linear RAW.
    pub filters: u32,
    /// The loader's X-Trans pattern, before rawprepare adjusts it for crop.
    pub xtrans: Option<[[u8; 6]; 6]>,
    pub white_balance: [f32; 4],
    /// Sensor geometry supplied by RawSpeed for diagonal and non-square pixels.
    pub fuji_rotation_pos: u32,
    pub pixel_aspect_ratio: f32,
}

/// Decode with the bundled cameras.xml. A caller can handle an unsupported
/// format separately from loading the camera database.
pub fn decode(path: &Path) -> Result<RawInput> {
    static CAMERAS: OnceLock<Result<CameraMetadata>> = OnceLock::new();
    let cameras = CAMERAS
        .get_or_init(CameraMetadata::bundled)
        .as_ref()
        .map_err(Clone::clone)?;
    let bytes = io::read_file(path)?;
    let mut decoder = decoders::open(Buffer::new(&bytes)?, Some(cameras))?;
    decoder.state().options.fail_on_unknown = true;
    decoder.check_support(cameras)?;
    decoder.decode_raw()?;
    decoder.decode_metadata(cameras)?;
    RawInput::from_image(&mut decoder.state().image)
}

impl RawInput {
    /// Default diagonal-sensor history state for this decoded image.
    pub fn rotatepixels_defaults(&self) -> (lx_op_rotatepixels::Params, bool) {
        lx_op_rotatepixels::reload_defaults(self.fuji_rotation_pos)
    }

    fn from_image(image: &mut RawImage) -> Result<Self> {
        let size = image.uncropped_dimensions();
        let origin = image.crop_offset();
        let end = size - origin - image.dimensions;
        if image.black_level_separate.is_none() {
            image.calculate_black_areas()?;
        }
        let black_separate = image
            .black_level_separate
            .unwrap()
            .map(|level| level as u16);
        let black = if image.black_level == -1 {
            let total: f32 = black_separate.iter().copied().map(f32::from).sum();
            (total / 4.0).round() as u16
        } else {
            image.black_level as u16
        };
        let mut white = image.white_point.unwrap_or(65535) as u32;
        if image.data_type() == RawImageType::F32 && white == 1.0f32.to_bits() {
            white = 1;
        }
        let mut filters = 0;
        let mut xtrans = None;
        if image.is_cfa {
            filters = image.cfa.dcraw_filter()?;
            match filters {
                9 => {
                    let mut pattern = [[0; 6]; 6];
                    for (dest, src) in pattern
                        .as_flattened_mut()
                        .iter_mut()
                        .zip(image.cfa.colors())
                    {
                        *dest = *src as u8;
                    }
                    xtrans = Some(pattern);
                }
                0 => (),
                _ => filters = ColorFilterArray::shift_dcraw_filter(filters, origin),
            }
        }
        Ok(Self {
            pixels: pack_pixels(image)?,
            width: size.x as u32,
            height: size.y as u32,
            crop: [origin.x, origin.y, end.x, end.y].map(|value| value as u32),
            black,
            black_separate,
            white,
            filters,
            xtrans,
            white_balance: image.metadata.white_balance.unwrap_or([0.0; 4]),
            fuji_rotation_pos: image.metadata.fuji_rotation_pos,
            pixel_aspect_ratio: image.metadata.pixel_aspect_ratio as f32,
        })
    }
}

fn pack_pixels(image: &mut RawImage) -> Result<RawPixels> {
    let size = image.uncropped_dimensions();
    let area = size.area() as usize;
    let height = size.y as usize;
    let cpp = image.cpp();
    match (image.is_cfa, image.data_type(), cpp) {
        (true, RawImageType::U16, 1) => Ok(RawPixels::MosaicU16(image.take_packed_u16()?)),
        (true, RawImageType::F32, 1) => Ok(RawPixels::MosaicF32(image.take_packed_f32()?)),
        (false, RawImageType::F32, 4) => {
            let mut samples = image.take_packed_f32()?;
            for pixel in samples.chunks_exact_mut(4) {
                pixel[3] = 0.0;
            }
            Ok(RawPixels::LinearRgba(samples))
        }
        (false, ty, 1 | 3 | 4) => {
            let mut samples = Vec::with_capacity(area * 4);
            for y in 0..height {
                match ty {
                    RawImageType::U16 => {
                        append_rgba(&mut samples, image.u16_row(y, false)?, cpp, |v| {
                            // The shipped loader multiplies by a rounded f32 reciprocal.
                            f32::from(v) * (1.0f32 / 65535.0)
                        })
                    }
                    RawImageType::F32 => {
                        append_rgba(&mut samples, image.f32_row(y, false)?, cpp, |v| v)
                    }
                }
            }
            Ok(RawPixels::LinearRgba(samples))
        }
        _ => Err(Error::new(
            ErrorKind::RawDecoder,
            "Unsupported RAW component layout",
        )),
    }
}

fn append_rgba<T: Copy>(samples: &mut Vec<f32>, row: &[T], cpp: usize, convert: impl Fn(T) -> f32) {
    for pixel in row.chunks_exact(cpp) {
        let red = convert(pixel[0]);
        let rgb = if cpp == 1 {
            [red; 3]
        } else {
            [red, convert(pixel[1]), convert(pixel[2])]
        };
        samples.extend_from_slice(&[rgb[0], rgb[1], rgb[2], 0.0]);
    }
}
