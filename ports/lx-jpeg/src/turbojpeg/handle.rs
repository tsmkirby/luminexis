//! Persistent state for the TurboJPEG 3 packed-image API.

use std::{cell::RefCell, fmt};

use super::*;
use crate::decoder::{read_header_or_tables, CodingTables};

thread_local! {
    static LAST_ERROR: RefCell<String> = RefCell::new(String::from("No error"));
}

/// TurboJPEG handle capabilities.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i32)]
pub enum Init {
    Compress,
    Decompress,
    Transform,
}

/// A TurboJPEG diagnostic. Warning status is also available on the handle.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HandleError {
    pub message: String,
    pub warning: bool,
}

impl fmt::Display for HandleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for HandleError {}

type HandleResult<T> = std::result::Result<T, HandleError>;

const NAMES: [&str; 26] = [
    "STOPONWARNING",
    "BOTTOMUP",
    "NOREALLOC",
    "QUALITY",
    "SUBSAMP",
    "JPEGWIDTH",
    "JPEGHEIGHT",
    "PRECISION",
    "COLORSPACE",
    "FASTUPSAMPLE",
    "FASTDCT",
    "OPTIMIZE",
    "PROGRESSIVE",
    "SCANLIMIT",
    "ARITHMETIC",
    "LOSSLESS",
    "LOSSLESSPSV",
    "LOSSLESSPT",
    "RESTARTBLOCKS",
    "RESTARTROWS",
    "XDENSITY",
    "YDENSITY",
    "DENSITYUNITS",
    "MAXMEMORY",
    "MAXPIXELS",
    "SAVEMARKERS",
];
const SUBSAMPLING: [Subsampling; 9] = [
    Subsampling::S444,
    Subsampling::S422,
    Subsampling::S420,
    Subsampling::Gray,
    Subsampling::S440,
    Subsampling::S411,
    Subsampling::S441,
    Subsampling::S410,
    Subsampling::S24,
];
const COLORS: [ColorSpace; 5] = [
    ColorSpace::Rgb,
    ColorSpace::YCbCr,
    ColorSpace::Gray,
    ColorSpace::Cmyk,
    ColorSpace::Ycck,
];
const DECOMPRESS: &str = "Instance has not been initialized for decompression";
const COMPRESS: &str = "Instance has not been initialized for compression";

/// Reusable TurboJPEG settings and packed-image operations. Dropping the handle
/// releases the retained tables and metadata.
pub struct Handle {
    init: Init,
    sampling_count: i32,
    params: [i32; NAMES.len()],
    scale: (u8, u8),
    crop: Region,
    tables: CodingTables,
    profile: Option<Vec<u8>>,
    error: Option<HandleError>,
    warning: bool,
}

impl Handle {
    /// Creates a handle using the 3.2.1 header's API version.
    pub fn new(init: Init) -> Self {
        Self::new_version(init as i32, 3002001).expect("valid TurboJPEG version")
    }

    /// Creates a handle with the supplied numeric initialization mode and API version.
    /// The legacy tj3Init entry point uses version 3001000.
    pub fn new_version(init: i32, version: i32) -> HandleResult<Self> {
        let init = match (init, version) {
            (0, 1000000..=999999999) => Init::Compress,
            (1, 1000000..=999999999) => Init::Decompress,
            (2, 1000000..=999999999) => Init::Transform,
            _ => {
                let message = String::from("tj3Init(): Invalid argument");
                LAST_ERROR.set(message.clone());
                return Err(HandleError {
                    message,
                    warning: false,
                });
            }
        };
        Ok(Self {
            init,
            sampling_count: if version >= 3002000 { 9 } else { 7 },
            params: [
                0, 0, 0, -1, -1, -1, -1, 8, -1, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 1, 1, 0, 0, 0, 2,
            ],
            scale: (1, 1),
            crop: Region::default(),
            tables: CodingTables::default(),
            profile: None,
            error: None,
            warning: false,
        })
    }

    /// Returns a numeric TJPARAM value, or -1 for an unknown parameter.
    pub fn get(&self, param: i32) -> i32 {
        self.params.get(param as usize).copied().unwrap_or(-1)
    }

    /// Sets a numeric TJPARAM value using the handle's capabilities and API version.
    pub fn set(&mut self, param: i32, value: i32) -> HandleResult<()> {
        self.begin_call();
        let function = "tj3Set";
        let Some(name) = NAMES.get(param as usize) else {
            return self.fail(function, "Invalid parameter");
        };
        let mode = match (param, self.init) {
            (2 | 3 | 11 | 18 | 19, Init::Decompress) => {
                Some("is not applicable to decompression instances.")
            }
            (5 | 6 | 9 | 13, Init::Compress) => Some("is not applicable to compression instances."),
            (5 | 6, _) | (8 | 12 | 14..=17 | 20..=22, Init::Decompress) => {
                Some("is read-only in decompression instances.")
            }
            _ => None,
        };
        if let Some(mode) = mode {
            return self.fail(function, &format!("TJPARAM_{name} {mode}"));
        }
        let (min, max) = match param {
            3 => (1, 100),
            4 => (0, self.sampling_count - 1),
            7 => (2, 16),
            8 => (-1, 4),
            13 | 24 => (0, i32::MAX),
            16 => (1, 7),
            17 => (0, 15),
            18 | 19 => (0, 65535),
            20 | 21 => (1, 65535),
            22 => (0, 2),
            23 => (
                0,
                (c_ulong::MAX / 2 / (1024 * 1024)).min(i32::MAX as c_ulong) as i32,
            ),
            25 => (0, 4),
            _ => (0, 1),
        };
        if !(min..=max).contains(&value) {
            return self.fail(function, "Parameter value out of range");
        }
        self.params[param as usize] = value;
        if value != 0 {
            match param {
                18 => self.params[19] = 0,
                19 => self.params[18] = 0,
                _ => {}
            }
        }
        Ok(())
    }

    /// Reads and clears the instance message, falling back to the thread's message.
    pub fn error_str(&mut self) -> String {
        self.error
            .take()
            .map_or_else(|| LAST_ERROR.with_borrow(Clone::clone), |e| e.message)
    }

    /// Returns TJERR_WARNING (0) or TJERR_FATAL (1).
    pub fn error_code(&self) -> i32 {
        i32::from(!self.warning)
    }

    /// Returns the thread's message as tj3GetErrorStr(NULL) would.
    pub fn global_error_str() -> String {
        LAST_ERROR.with_borrow(Clone::clone)
    }

    fn begin_call(&mut self) {
        self.error = None;
        self.warning = false;
    }

    fn diagnose<T>(&mut self, message: String, warning: bool, global: bool) -> HandleResult<T> {
        if global {
            LAST_ERROR.set(message.clone());
        }
        let error = HandleError { message, warning };
        self.warning = warning;
        self.error = Some(error.clone());
        Err(error)
    }

    fn fail<T>(&mut self, function: &str, message: &str) -> HandleResult<T> {
        self.diagnose(format!("{function}(): {message}"), false, true)
    }

    /// Changes the scaling factor for subsequent packed decodes and crop setters.
    pub fn set_scaling_factor(&mut self, num: i32, den: i32) -> HandleResult<()> {
        self.begin_call();
        let function = "tj3SetScalingFactor";
        if self.init == Init::Compress {
            return self.fail(function, DECOMPRESS);
        }
        let Some(&scale) = SCALING_FACTORS
            .iter()
            .find(|&&(n, d)| i32::from(n) == num && i32::from(d) == den)
        else {
            return self.fail(function, "Unsupported scaling factor");
        };
        self.scale = scale;
        Ok(())
    }

    /// Sets a persistent crop in scaled pixels. An all-zero region removes it.
    pub fn set_cropping_region(&mut self, [x, y, mut w, mut h]: [i32; 4]) -> HandleResult<()> {
        self.begin_call();
        let function = "tj3SetCroppingRegion";
        if self.init == Init::Compress {
            return self.fail(function, DECOMPRESS);
        }
        if [x, y, w, h] == [0; 4] {
            self.crop = Region::default();
            return Ok(());
        }
        if [x, y, w, h].iter().any(|&value| value < 0) {
            return self.fail(function, "Invalid cropping region");
        }
        if self.params[5] < 0 || self.params[6] < 0 {
            return self.fail(function, "JPEG header has not yet been read");
        }
        if !matches!(self.params[7], 8 | 12) || self.params[15] != 0 {
            return self.fail(function, "Cannot partially decompress lossless JPEG images");
        }
        let Some(sampling) = self.subsampling().sampling() else {
            return self.fail(
                function,
                "Could not determine subsampling level of JPEG image",
            );
        };
        let scaled = |n: i32| {
            (n * i32::from(self.scale.0) + i32::from(self.scale.1) - 1) / i32::from(self.scale.1)
        };
        let imcu = scaled(i32::from(sampling[0]) * 8);
        if x % imcu != 0 {
            return self.fail(function, &format!(
                "The left boundary of the cropping region ({x}) is not\ndivisible by the scaled iMCU width ({imcu})"
            ));
        }
        let remaining_width = scaled(self.params[5]) - x;
        let remaining_height = scaled(self.params[6]) - y;
        if w == 0 {
            w = remaining_width;
        }
        if h == 0 {
            h = remaining_height;
        }
        if w <= 0 || h <= 0 || w > remaining_width || h > remaining_height {
            return self.fail(
                function,
                "The cropping region exceeds the scaled image dimensions",
            );
        }
        self.crop = Region {
            x: x as u32,
            y: y as u32,
            width: w as u32,
            height: h as u32,
        };
        Ok(())
    }

    fn subsampling(&self) -> Subsampling {
        SUBSAMPLING
            .get(self.params[4] as usize)
            .copied()
            .unwrap_or_default()
    }

    fn read_header(&mut self, function: &str, jpeg: &[u8]) -> HandleResult<Option<JpegHeader>> {
        if self.init == Init::Compress {
            return self.fail(function, DECOMPRESS);
        }
        if jpeg.is_empty() {
            return self.fail(function, "Invalid argument");
        }
        let (header, tables) = match read_header_or_tables(jpeg) {
            Ok(value) => value,
            Err(error) => return self.codec_error(error, jpeg),
        };
        let Some(header) = header else {
            self.tables.merge(tables);
            return Ok(None);
        };
        let scan_start = header.scan_start;
        let mut header = match header_metadata(header) {
            Ok(header) => header,
            Err(_) => return self.fail(function, "Could not determine colorspace of JPEG image"),
        };
        if header.subsampling as i32 >= self.sampling_count {
            header.subsampling = Subsampling::Unknown;
        }
        if self.params[0] != 0 {
            if let Some(warning) = header.warnings.first() {
                return self.codec_warning(*warning);
            }
        }
        self.tables.merge(tables);
        self.params[4] = header.subsampling as i32;
        self.params[5] = i32::from(header.width);
        self.params[6] = i32::from(header.height);
        self.params[7] = i32::from(header.precision);
        self.params[8] = COLORS
            .iter()
            .position(|&color| color == header.color)
            .map_or(-1, |i| i as i32);
        self.params[12] = i32::from(header.progressive);
        self.params[14] = i32::from(header.arithmetic);
        self.params[15] = i32::from(header.lossless.is_some());
        self.params[16] = i32::from(scan_start);
        self.params[17] = i32::from(header.scan_low);
        self.params[20] = i32::from(header.jfif.density[0]);
        self.params[21] = i32::from(header.jfif.density[1]);
        self.params[22] = i32::from(header.jfif.density_unit);
        Ok(Some(header))
    }

    /// Reads metadata or imports a tables-only datastream. On tables-only input
    /// the last image metadata and extracted profile are retained.
    pub fn decompress_header(&mut self, jpeg: &[u8]) -> HandleResult<Option<JpegHeader>> {
        self.begin_call();
        let Some(mut header) = self.read_header("tj3DecompressHeader", jpeg)? else {
            return Ok(None);
        };
        if !matches!(self.params[25], 2 | 4) {
            header.icc_profile = None;
        }
        self.profile = header.icc_profile.clone();
        if let Some(warning) = header.warnings.first() {
            return self.codec_warning(*warning);
        }
        Ok(Some(header))
    }

    /// Returns profile data saved by the previous header call.
    pub fn icc_profile(&self) -> Option<&[u8]> {
        self.profile.as_deref()
    }

    fn compress_options(&self) -> CompressOptions<'_> {
        let p = &self.params;
        CompressOptions {
            quality: u8::try_from(p[3]).ok(),
            subsampling: self.subsampling(),
            jpeg_color: COLORS.get(p[8] as usize).copied().unwrap_or_default(),
            bottom_up: p[1] != 0,
            fast_dct: p[10] != 0,
            optimize: p[11] != 0,
            progressive: p[12] != 0,
            arithmetic: p[14] != 0,
            lossless: (p[15] != 0).then_some(LosslessSettings {
                precision: p[7] as u8,
                predictor: p[16] as u8,
                point_transform: p[17] as u8,
            }),
            restart: match (p[18], p[19]) {
                (blocks, 0) => RestartInterval::Mcus(blocks as u16),
                (_, rows) => RestartInterval::Rows(rows as u16),
            },
            jfif: JfifHeader {
                density: [p[20] as u16, p[21] as u16],
                density_unit: p[22] as u8,
                ..JfifHeader::default()
            },
            icc_profile: &[],
        }
    }

    fn compress<T>(
        &mut self,
        function: &str,
        image: PackedImage<'_, T>,
        encode: fn(PackedImage<'_, T>, &CompressOptions<'_>) -> Result<Vec<u8>>,
    ) -> HandleResult<Vec<u8>> {
        self.begin_call();
        if self.init == Init::Decompress {
            return self.fail(function, COMPRESS);
        }
        if image.width == 0 || image.height == 0 {
            return self.fail(function, "Invalid argument");
        }
        if self.params[15] == 0 {
            if function == "tj3Compress16" {
                return self.fail(function, "16-bit data precision requires lossless JPEG");
            }
            if self.params[3] < 0 {
                return self.fail(function, "TJPARAM_QUALITY must be specified");
            }
            if self.params[4] < 0 {
                return self.fail(function, "TJPARAM_SUBSAMP must be specified");
            }
        }
        match encode(image, &self.compress_options()) {
            Ok(jpeg) => Ok(jpeg),
            Err(error) => self.codec_error(error, &[]),
        }
    }

    pub fn compress8(&mut self, image: PackedImage<'_, u8>) -> HandleResult<Vec<u8>> {
        self.compress("tj3Compress8", image, super::compress8)
    }

    pub fn compress12(&mut self, image: PackedImage<'_, u16>) -> HandleResult<Vec<u8>> {
        self.compress("tj3Compress12", image, super::compress12)
    }

    pub fn compress16(&mut self, image: PackedImage<'_, u16>) -> HandleResult<Vec<u8>> {
        self.compress("tj3Compress16", image, super::compress16)
    }

    fn decompress<T>(
        &mut self,
        jpeg: &[u8],
        output: &mut [T],
        pitch: usize,
        color: ColorSpace,
        (bits, convert): (u8, impl Fn(u16) -> T),
    ) -> HandleResult<Decompressed> {
        self.begin_call();
        let function = match bits {
            8 => "tj3Decompress8",
            12 => "tj3Decompress12",
            _ => "tj3Decompress16",
        };
        let Some(header) = self.read_header(function, jpeg)? else {
            return self.diagnose("JPEG datastream contains no image".into(), false, false);
        };
        if self.params[24] != 0
            && i64::from(header.width) * i64::from(header.height) > i64::from(self.params[24])
        {
            return self.fail(function, "Image is too large");
        }
        let options = DecompressOptions {
            scale: self.scale,
            crop: self.crop,
            bottom_up: self.params[1] != 0,
            fast_dct: self.params[10] != 0,
            fast_upsample: self.params[9] != 0,
            ..DecompressOptions::default()
        };
        let result = decompress_packed_with_header(
            jpeg,
            output,
            pitch,
            color,
            &options,
            Some(&header),
            (bits, convert),
            Some((self.tables.clone(), self.params[13] as usize)),
        );
        match result {
            Ok(image) if image.warnings.is_empty() => Ok(image),
            Ok(image) => self.codec_warning(image.warnings[0]),
            Err(error) => self.codec_error(error, jpeg),
        }
    }

    pub fn decompress8(
        &mut self,
        jpeg: &[u8],
        output: &mut [u8],
        pitch: usize,
        color: ColorSpace,
    ) -> HandleResult<Decompressed> {
        self.decompress(jpeg, output, pitch, color, (8, |sample| sample as u8))
    }

    pub fn decompress12(
        &mut self,
        jpeg: &[u8],
        output: &mut [u16],
        pitch: usize,
        color: ColorSpace,
    ) -> HandleResult<Decompressed> {
        self.decompress(jpeg, output, pitch, color, (12, |sample| sample))
    }

    pub fn decompress16(
        &mut self,
        jpeg: &[u8],
        output: &mut [u16],
        pitch: usize,
        color: ColorSpace,
    ) -> HandleResult<Decompressed> {
        self.decompress(jpeg, output, pitch, color, (16, |sample| sample))
    }

    fn codec_warning<T>(&mut self, warning: Warning) -> HandleResult<T> {
        let message = crate::diagnostics::Message::from(warning).format();
        self.diagnose(message, true, false)
    }

    fn codec_error<T>(&mut self, error: Error, jpeg: &[u8]) -> HandleResult<T> {
        if let ErrorKind::ScanLimitExceeded { limit } = error.kind {
            return self.diagnose(
                format!("Progressive JPEG image has more than {limit} scans"),
                false,
                true,
            );
        }
        let message = crate::diagnostics::Message::from_error(error, jpeg)
            .map_or_else(|| error.to_string(), |message| message.format());
        self.diagnose(message, false, false)
    }
}
