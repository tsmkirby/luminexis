//! Native RAW decode and the input layout consumed by darktable's rawprepare.

use std::path::Path;
use std::sync::OnceLock;

use lx_rawspeed::common::{RawImage, RawImageType};
use lx_rawspeed::io::{self, Buffer};
use lx_rawspeed::metadata::{CameraMetadata, ColorFilterArray};
use lx_rawspeed::{Error, ErrorKind, Result, decoders};

mod source;
pub use source::{RawSource, open};
pub use lx_camdata::lens::{Database as LensDatabase, DatabaseSources as LensDatabaseSources, load as load_lens_database};

/// Tightly packed, uncropped samples. Four-channel inputs carry the decoder's
/// RGB samples, including the input transfer curve for LDR rasters.
pub enum RawPixels {
    MosaicU16(Vec<u16>),
    MosaicF32(Vec<f32>),
    LinearRgba(Vec<f32>),
    /// Uncropped, interleaved Foveon sensor values. The stock darktable
    /// pipeline has no input buffer for this layout.
    FoveonRgbU16(Vec<[u16; 3]>),
    /// An import that can supply history even though its RAW loader rejected
    /// the pixel data.
    Unavailable(Error),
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
    decode_rawspeed(&io::read_file(path)?, lx_par::threads(), |_, _| ()).map(|(input, ())| input)
}

fn decode_rawspeed<M>(
    bytes: &[u8],
    workers: usize,
    metadata: impl FnOnce(&[u8], &RawImage) -> M,
) -> Result<(RawInput, M)> {
    static CAMERAS: OnceLock<Result<CameraMetadata>> = OnceLock::new();
    let cameras = CAMERAS
        .get_or_init(CameraMetadata::bundled)
        .as_ref()
        .map_err(Clone::clone)?;
    let mut decoder = decoders::open(Buffer::new(bytes)?, Some(cameras))?;
    decoder.state().options.fail_on_unknown = true;
    decoder.check_support(cameras)?;
    let mut corrected_black = None;
    if let Err(error) = decoder.decode_raw() {
        if !inject_lossy_fuji_raf(&mut *decoder, bytes, workers, &error)? {
            corrected_black = inject_iiq_sv2(&mut *decoder, bytes, workers, &error)?;
            if corrected_black.is_none() {
                return Err(error);
            }
        }
    }
    decoder.decode_metadata(cameras)?;
    let image = &mut decoder.state().image;
    if let Some(black) = corrected_black {
        // The samples have 16 bits and their black is already subtracted.
        // cameras.xml gives the level of the 14-bit samples, so this is
        // LibRaw's 0xfffc - black for the other compressed IIQ formats.
        let white = (image.white_point.unwrap_or(16383) * 4 - black).max(1);
        image.black_level = 0;
        image.black_level_separate = None;
        image.black_areas.clear();
        image.white_point = Some(white);
    }
    let metadata = metadata(bytes, image);
    Ok((RawInput::from_image(image)?, metadata))
}

/// RawSpeed accepts only lossless Fuji compressed RAF (`version == 1`).
/// Lossy files (`version == 0`, including the corpus X-S10) fail the header
/// check; LibRaw already unpacks that layout, so keep RawSpeed metadata and
/// fill the mosaic from the LibRaw decoder.
fn inject_lossy_fuji_raf(
    decoder: &mut dyn decoders::RawDecoder,
    bytes: &[u8],
    workers: usize,
    error: &Error,
) -> Result<bool> {
    if error.message != "compressed RAF header check" || !bytes.starts_with(b"FUJIFILMCCD-RAW") {
        return Ok(false);
    }
    let Ok(raf) = lx_libraw::decoders::fuji::Raf::open(bytes) else {
        return Ok(false);
    };
    if raf.decoder != lx_libraw::decoders::fuji::Decoder::Compressed {
        return Ok(false);
    }
    let pixels = raf.unpack_with_workers(workers.max(1)).map_err(|unpack| {
        Error::new(
            ErrorKind::RawDecoder,
            format!("lossy Fuji RAF unpack failed: {unpack}"),
        )
    })?;
    let width = raf.width;
    let height = raf.height;
    if pixels.len() != width.saturating_mul(height) {
        return Err(Error::new(
            ErrorKind::RawDecoder,
            "lossy Fuji RAF mosaic size mismatch",
        ));
    }
    let image = &mut decoder.state().image;
    let cfa = image.cfa.clone();
    let mode = image.metadata.mode.clone();
    if !image.is_allocated()
        || image.dimensions.x as usize != width
        || image.dimensions.y as usize != height
    {
        *image = RawImage::new(RawImageType::U16);
        image.dimensions = lx_rawspeed::adt::Point::new(width as i32, height as i32);
        image.is_cfa = true;
        image.cfa = cfa;
        image.metadata.mode = mode;
        image.create_data()?;
    }
    for y in 0..height {
        image
            .u16_row_mut(y, false)?
            .copy_from_slice(&pixels[y * width..(y + 1) * width]);
    }
    let state = decoder.state();
    if let Some(value) = state
        .hints
        .get("pixel_aspect_ratio")
        .and_then(|v| v.split_ascii_whitespace().next())
    {
        state.image.metadata.pixel_aspect_ratio = value
            .parse()
            .unwrap_or(state.image.metadata.pixel_aspect_ratio);
    }
    if state.options.interpolate_bad_pixels {
        state.image.fix_bad_pixels()?;
    }
    Ok(true)
}

/// RawSpeed knows only IIQ format 3. LibRaw unpacks format 6 (Sv2) and applies
/// the file's black, defect, flat-field and quadrant corrections to it. Keep
/// RawSpeed's camera, crop and colour matrix. Returns the subtracted black.
fn inject_iiq_sv2(
    decoder: &mut dyn decoders::RawDecoder,
    bytes: &[u8],
    workers: usize,
    error: &Error,
) -> Result<Option<i32>> {
    if error.message != "Unsupported RawFormat: 6" {
        return Ok(None);
    }
    let failed = |error: lx_libraw::Error| {
        Error::new(
            ErrorKind::RawDecoder,
            format!("Phase One IIQ Sv2 unpack failed: {error}"),
        )
    };
    let iiq = lx_libraw::decoders::phase_one::Iiq::open(bytes).map_err(failed)?;
    if !iiq.is_sv2() {
        return Ok(None);
    }
    let [red, green, blue] = iiq
        .white_balance()
        .ok_or_else(|| Error::new(ErrorKind::RawDecoder, "No white balance found"))?;
    let workers = workers.max(1);
    let mut pixels = iiq.unpack_with_workers(workers).map_err(failed)?;
    iiq.correct_sensor(&mut pixels, workers).map_err(failed)?;
    let image = &mut decoder.state().image;
    let cfa = image.cfa.clone();
    let mode = image.metadata.mode.clone();
    *image = RawImage::new(RawImageType::U16);
    image.dimensions = lx_rawspeed::adt::Point::new(iiq.width as i32, iiq.height as i32);
    image.is_cfa = true;
    image.cfa = cfa;
    image.metadata.mode = mode;
    image.create_data()?;
    for (y, row) in pixels.chunks_exact(iiq.width).enumerate() {
        image.u16_row_mut(y, false)?.copy_from_slice(row);
    }
    image.metadata.white_balance = Some([red, green, blue, 0.0]);
    Ok(Some(iiq.black() as i32))
}

/// Decode the LibRaw formats accepted by darktable's RAW input loader.
/// Sigma X3F has three-channel sensor data and the loader requires a Bayer
/// buffer. Its native sensor data is available through `lx_libraw::decoders::x3f`.
pub fn decode_libraw(path: &Path, workers: usize) -> Result<RawInput> {
    let ext = path.extension().and_then(|ext| ext.to_str());
    if ext.is_some_and(|ext| ext.eq_ignore_ascii_case("x3f")) {
        return Err(Error::new(
            ErrorKind::RawDecoder,
            "Sigma X3F has no Bayer RAW input",
        ));
    }
    if !ext.is_some_and(|ext| ext.eq_ignore_ascii_case("cr3")) {
        return Err(Error::new(
            ErrorKind::RawDecoder,
            "Unsupported LibRaw RAW input",
        ));
    }

    decode_cr3(&io::read_file(path)?, workers, |_| ()).map(|(input, ())| input)
}

fn decode_foveon(bytes: &[u8]) -> Result<RawInput> {
    use lx_libraw::decoders::x3f::X3f;

    let decoder = X3f::open(bytes)
        .map_err(|error| Error::new(ErrorKind::RawDecoder, error.to_string()))?;
    let raw = decoder.unpack()
        .map_err(|error| Error::new(ErrorKind::RawDecoder, error.to_string()))?;
    let sizes = raw.sizes;
    Ok(RawInput {
        pixels: RawPixels::FoveonRgbU16(raw.pixels),
        width: sizes.raw_width as u32,
        height: sizes.raw_height as u32,
        crop: [
            sizes.left as u32,
            sizes.top as u32,
            (sizes.raw_width - sizes.left - sizes.width) as u32,
            (sizes.raw_height - sizes.top - sizes.height) as u32,
        ],
        black: decoder.black as u16,
        black_separate: [decoder.black as u16; 4],
        white: decoder.maximum,
        filters: 0,
        xtrans: None,
        white_balance: [1.0; 4],
        fuji_rotation_pos: 0,
        pixel_aspect_ratio: 1.0,
    })
}

fn decode_cr3<M: Send>(
    bytes: &[u8],
    workers: usize,
    metadata: impl FnOnce(&lx_libraw::decoders::cr3::Cr3<'_>) -> M + Send,
) -> Result<(RawInput, M)> {
    use lx_libraw::decoders::cr3::Cr3;

    let cr3 = Cr3::open(bytes, 0)
        .map_err(|error| Error::new(ErrorKind::RawDecoder, error.to_string()))?;
    let (raw, metadata) = if workers > 1 {
        std::thread::scope(|scope| {
            let read_metadata = scope.spawn(|| metadata(&cr3));
            let raw = cr3.unpack(workers - 1);
            (raw, read_metadata.join().expect("CR3 metadata thread panicked"))
        })
    } else {
        let metadata = metadata(&cr3);
        (cr3.unpack(workers), metadata)
    };
    let raw = raw.map_err(|error| Error::new(ErrorKind::RawDecoder, error.to_string()))?;
    let color = raw.color;
    let bayer = raw.sizes.bayer;
    if color.cam_mul[0] == 0.0 || color.cam_mul[0].is_nan() || raw.idata.colors != 3 {
        return Err(Error::new(
            ErrorKind::RawDecoder,
            "Unsupported LibRaw Bayer data",
        ));
    }
    let width = u32::from(bayer.raw_width);
    let height = u32::from(bayer.raw_height);
    let left = u32::from(bayer.left_margin);
    let top = u32::from(bayer.top_margin);
    let filters = raw.idata.filters;
    let white = if color.linear_max[0] != 0 {
        color.linear_max[0] as u32
    } else {
        color.maximum
    };
    let input = RawInput {
        pixels: RawPixels::MosaicU16(raw.mosaic.pixels),
        width,
        height,
        crop: [
            left,
            top,
            width - left - u32::from(bayer.width),
            height - top - u32::from(bayer.height),
        ],
        black: color.black as u16,
        black_separate: color.cblack.map(|black| (color.black + black) as u16),
        white,
        filters: filters & !((filters & 0x5555_5555) << 1),
        xtrans: None,
        white_balance: color.cam_mul,
        // darktable's LibRaw loader leaves these at dt_image_init's defaults
        // (src/common/image.c): no Fuji diagonal rotation, square pixels.
        fuji_rotation_pos: 0,
        pixel_aspect_ratio: 1.0,
    };
    Ok((input, metadata))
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
