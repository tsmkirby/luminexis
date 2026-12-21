//! Safe, four-channel floating-point ICC transforms with Little CMS 2.20.
use lcms2_sys as ffi;
use std::{fmt, fs::File, io::Read, path::Path, ptr, sync::Arc};

mod preview;
pub use preview::{PreviewCurve, PreviewStage, PreviewTables};

pub const MAX_PROFILE_SIZE: usize = 16 * 1024 * 1024;

#[derive(Debug)]
pub enum Error {
    Io(std::io::Error),
    ProfileSize,
    InvalidProfile,
    Context,
    Transform,
    BufferSize,
    UnsupportedPreview,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ICC: {self:?}")
    }
}
impl std::error::Error for Error {}

#[derive(Clone, Copy, Debug)]
pub enum Format {
    Rgba,
    LabA,
    XyzA,
}
impl Format {
    fn raw(self) -> ffi::PixelFormat {
        match self {
            Self::Rgba => ffi::PixelFormat::RGBA_FLT,
            Self::LabA => ffi::PixelFormat::LabA_FLT,
            // FLOAT_SH(1) | COLORSPACE_SH(PT_XYZ) | EXTRA_SH(1) | CHANNELS_SH(3) | BYTES_SH(4)
            Self::XyzA => ffi::PixelFormat((1 << 22) | (9 << 16) | (1 << 7) | (3 << 3) | 4),
        }
    }
}
#[derive(Clone, Copy, Debug)]
#[repr(u32)]
pub enum Intent {
    Perceptual,
    RelativeColorimetric,
    Saturation,
    AbsoluteColorimetric,
}
impl Intent {
    fn raw(self) -> ffi::Intent {
        match self {
            Self::Perceptual => ffi::Intent::Perceptual,
            Self::RelativeColorimetric => ffi::Intent::RelativeColorimetric,
            Self::Saturation => ffi::Intent::Saturation,
            Self::AbsoluteColorimetric => ffi::Intent::AbsoluteColorimetric,
        }
    }
}
#[derive(Clone, Copy, Debug, Default)]
pub struct Flags(u32);
impl Flags {
    pub const NONE: Self = Self(0);
    pub const BLACK_POINT_COMPENSATION: Self = Self(ffi::FLAGS_BLACKPOINTCOMPENSATION);
    pub const SOFT_PROOFING: Self = Self(ffi::FLAGS_SOFTPROOFING);
    pub const GAMUT_CHECK: Self = Self(ffi::FLAGS_GAMUTCHECK);
    pub const NO_CACHE: Self = Self(ffi::FLAGS_NOCACHE);
    pub const COPY_ALPHA: Self = Self(ffi::FLAGS_COPY_ALPHA);
}
impl std::ops::BitOr for Flags {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

struct Context(ffi::Context);
impl Context {
    // The static library's default context is private to this crate. Its alarm
    // codes and plugins are never changed, matching darktable's default calls.
    fn default_context() -> Self {
        Self(ptr::null_mut())
    }

    fn new() -> Result<Self, Error> {
        let raw = unsafe { ffi::cmsCreateContext(ptr::null_mut(), ptr::null_mut()) };
        if raw.is_null() {
            Err(Error::Context)
        } else {
            Ok(Self(raw))
        }
    }
}
impl Drop for Context {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { ffi::cmsDeleteContext(self.0) }
        }
    }
}
struct Handle(ffi::HPROFILE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            ffi::cmsCloseProfile(self.0);
        }
    }
}

/// Profiles retain their original bytes. Each transform opens its own handles in its context.
#[derive(Clone, Debug)]
pub struct Profile(ProfileSource);
#[derive(Clone, Debug)]
enum ProfileSource {
    Bytes(Arc<[u8]>),
    Lab,
    Srgb,
    DarktableSrgb,
}
impl Profile {
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, Error> {
        if bytes.len() < 128 || bytes.len() > MAX_PROFILE_SIZE {
            return Err(Error::ProfileSize);
        }
        let profile = Self(ProfileSource::Bytes(Arc::from(bytes)));
        let context = Context::new()?;
        profile.open(&context)?;
        Ok(profile)
    }
    pub fn from_file(path: impl AsRef<Path>) -> Result<Self, Error> {
        let file = File::open(path).map_err(Error::Io)?;
        let mut bytes = Vec::new();
        file.take(MAX_PROFILE_SIZE as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(Error::Io)?;
        Self::from_bytes(&bytes)
    }
    pub fn lab() -> Self {
        Self(ProfileSource::Lab)
    }
    pub fn srgb() -> Self {
        Self(ProfileSource::Srgb)
    }
    /// Darktable's live output sRGB profile (D65 xy 0.31271, 0.32902, v2.4).
    pub fn darktable_srgb_output() -> Self {
        Self(ProfileSource::DarktableSrgb)
    }
    /// Construct a v2.4 RGB output profile from chromaticities and an lcms curve.
    pub fn rgb_output(
        white: (f64, f64),
        primaries: [(f64, f64); 3],
        curve: RgbCurve,
    ) -> Result<Self, Error> {
        let context = Context::new()?;
        let xy = |(x, y)| ffi::CIExyY { x, y, Y: 1.0 };
        let primaries = ffi::CIExyYTRIPLE {
            Red: xy(primaries[0]),
            Green: xy(primaries[1]),
            Blue: xy(primaries[2]),
        };
        let curve = unsafe {
            match curve {
                RgbCurve::Gamma(gamma) => ffi::cmsBuildGamma(context.0, gamma),
                RgbCurve::Parametric(parameters) => {
                    ffi::cmsBuildParametricToneCurve(context.0, 4, parameters.as_ptr())
                }
            }
        };
        if curve.is_null() {
            return Err(Error::InvalidProfile);
        }
        let raw = unsafe {
            let curves = [curve.cast_const(); 3];
            let raw =
                ffi::cmsCreateRGBProfileTHR(context.0, &xy(white), &primaries, curves.as_ptr());
            ffi::cmsFreeToneCurve(curve);
            raw
        };
        if raw.is_null() {
            return Err(Error::InvalidProfile);
        }
        let handle = Handle(raw);
        unsafe {
            ffi::cmsSetProfileVersion(handle.0, 2.4);
        }
        Self::from_bytes(&Self::serialize_handle(&handle)?)
    }
    fn open(&self, context: &Context) -> Result<Handle, Error> {
        let raw = unsafe {
            match &self.0 {
                ProfileSource::Bytes(bytes) => ffi::cmsOpenProfileFromMemTHR(
                    context.0,
                    bytes.as_ptr().cast(),
                    bytes.len() as u32,
                ),
                ProfileSource::Lab => ffi::cmsCreateLab4ProfileTHR(context.0, ffi::cmsD50_xyY()),
                ProfileSource::Srgb => ffi::cmsCreate_sRGBProfileTHR(context.0),
                ProfileSource::DarktableSrgb => {
                    let white = ffi::CIExyY {
                        x: 0.31271,
                        y: 0.32902,
                        Y: 1.0,
                    };
                    let primaries = ffi::CIExyYTRIPLE {
                        Red: ffi::CIExyY {
                            x: 0.64,
                            y: 0.33,
                            Y: 1.0,
                        },
                        Green: ffi::CIExyY {
                            x: 0.30,
                            y: 0.60,
                            Y: 1.0,
                        },
                        Blue: ffi::CIExyY {
                            x: 0.15,
                            y: 0.06,
                            Y: 1.0,
                        },
                    };
                    let parameters = [2.4, 1.0 / 1.055, 0.055 / 1.055, 1.0 / 12.92, 0.04045];
                    let curve = ffi::cmsBuildParametricToneCurve(context.0, 4, parameters.as_ptr());
                    if curve.is_null() {
                        return Err(Error::InvalidProfile);
                    }
                    let curves = [curve.cast_const(); 3];
                    let raw =
                        ffi::cmsCreateRGBProfileTHR(context.0, &white, &primaries, curves.as_ptr());
                    ffi::cmsFreeToneCurve(curve);
                    if !raw.is_null() {
                        ffi::cmsSetProfileVersion(raw, 2.4);
                    }
                    raw
                }
            }
        };
        if raw.is_null() {
            Err(Error::InvalidProfile)
        } else {
            Ok(Handle(raw))
        }
    }
    /// Darktable serializes and reopens proof profiles to quantize their curves.
    pub fn temporary(&self) -> Result<Self, Error> {
        Self::from_bytes(&self.serialized()?)
    }
    /// Return the original or generated RGB profile for embedding in an image.
    pub fn rgb_bytes(&self) -> Result<Vec<u8>, Error> {
        self.with_rgb_handle(|handle| match &self.0 {
            ProfileSource::Bytes(bytes) => Ok(bytes.to_vec()),
            _ => Self::serialize_handle(handle),
        })
    }

    /// Open and save an RGB profile, using LittleCMS's ICC header and tag encoding.
    pub fn serialize_rgb(&self) -> Result<Vec<u8>, Error> {
        self.with_rgb_handle(Self::serialize_handle)
    }

    /// Read the ICC description in US English using LittleCMS's locale fallback.
    pub fn description_ascii(&self) -> Result<Vec<u8>, Error> {
        let context = Context::new()?;
        let handle = self.open(&context)?;
        let mut bytes = [0u8; 512];
        unsafe {
            ffi::cmsGetProfileInfoASCII(
                handle.0,
                ffi::InfoType::Description,
                c"en".as_ptr(),
                c"US".as_ptr(),
                bytes.as_mut_ptr().cast(),
                bytes.len() as u32,
            );
        }
        Ok(bytes
            .split(|&byte| byte == 0)
            .next()
            .unwrap_or_default()
            .to_vec())
    }

    fn with_rgb_handle<T>(
        &self,
        operation: impl FnOnce(&Handle) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let context = Context::new()?;
        let handle = self.open(&context)?;
        let color: Result<ffi::ColorSpaceSignature, _> =
            unsafe { ffi::maybe_enum::cmsGetColorSpace(handle.0) }.try_into();
        if !matches!(color, Ok(ffi::ColorSpaceSignature::RgbData)) {
            return Err(Error::InvalidProfile);
        }
        operation(&handle)
    }
    fn serialized(&self) -> Result<Vec<u8>, Error> {
        let context = Context::new()?;
        let handle = self.open(&context)?;
        Self::serialize_handle(&handle)
    }
    fn serialize_handle(handle: &Handle) -> Result<Vec<u8>, Error> {
        let mut size = 0;
        if unsafe { ffi::cmsSaveProfileToMem(handle.0, ptr::null_mut(), &mut size) } == 0 {
            return Err(Error::InvalidProfile);
        }
        if size as usize > MAX_PROFILE_SIZE {
            return Err(Error::ProfileSize);
        }
        let mut bytes = vec![0; size as usize];
        if unsafe { ffi::cmsSaveProfileToMem(handle.0, bytes.as_mut_ptr().cast(), &mut size) } == 0
        {
            return Err(Error::InvalidProfile);
        }
        bytes.truncate(size as usize);
        Ok(bytes)
    }
}

#[derive(Clone, Copy, Debug)]
pub enum RgbCurve {
    Gamma(f64),
    Parametric([f64; 5]),
}

struct NativeTransform {
    raw: ffi::HTRANSFORM,
    _context: Context,
}
impl Drop for NativeTransform {
    fn drop(&mut self) {
        unsafe { ffi::cmsDeleteTransform(self.raw) }
    }
}
// LittleCMS's FloatXFORM and CachedXFORM use stack-local pixel state and
// immutable pipelines. CachedXFORM copies its initial cache before processing.
// No plugins or context changes are allowed after creation.
unsafe impl Send for NativeTransform {}
unsafe impl Sync for NativeTransform {}

#[derive(Clone)]
pub struct Transform(Arc<NativeTransform>);
impl fmt::Debug for Transform {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ICC float transform")
    }
}
impl Transform {
    pub fn new(
        input: &Profile,
        input_format: Format,
        output: &Profile,
        output_format: Format,
        intent: Intent,
        flags: Flags,
    ) -> Result<Self, Error> {
        Self::create(
            input,
            input_format,
            output,
            output_format,
            intent,
            flags,
            None,
        )
    }
    pub fn proofing(
        input: &Profile,
        input_format: Format,
        output: &Profile,
        output_format: Format,
        intent: Intent,
        flags: Flags,
        proof: Option<&Profile>,
        proof_intent: Intent,
        alarm: Option<[u16; 16]>,
    ) -> Result<Self, Error> {
        Self::create(
            input,
            input_format,
            output,
            output_format,
            intent,
            flags,
            Some((proof, proof_intent, alarm)),
        )
    }
    fn create(
        input: &Profile,
        input_format: Format,
        output: &Profile,
        output_format: Format,
        intent: Intent,
        flags: Flags,
        proofing: Option<(Option<&Profile>, Intent, Option<[u16; 16]>)>,
    ) -> Result<Self, Error> {
        // A non-null context requires a global context-pool lock for every
        // alarm pixel. Use the untouched default context for ordinary transforms;
        // give custom alarm codes an isolated context so concurrent calls cannot
        // change each other's settings.
        let context = if proofing
            .as_ref()
            .is_some_and(|(_, _, alarm)| alarm.is_some())
        {
            Context::new()?
        } else {
            Context::default_context()
        };
        let raw = {
            let src = input.open(&context)?;
            let dst = output.open(&context)?;
            if let Some((proof, proof_intent, alarm)) = proofing {
                let proof = proof.map(|p| p.open(&context)).transpose()?;
                if let Some(alarm) = alarm {
                    unsafe { ffi::cmsSetAlarmCodesTHR(context.0, alarm.as_ptr()) };
                }
                unsafe {
                    ffi::cmsCreateProofingTransformTHR(
                        context.0,
                        src.0,
                        input_format.raw(),
                        dst.0,
                        output_format.raw(),
                        proof.as_ref().map_or(ptr::null_mut(), |p| p.0),
                        intent.raw(),
                        proof_intent.raw(),
                        flags.0,
                    )
                }
            } else {
                unsafe {
                    ffi::cmsCreateTransformTHR(
                        context.0,
                        src.0,
                        input_format.raw(),
                        dst.0,
                        output_format.raw(),
                        intent.raw(),
                        flags.0,
                    )
                }
            }
        };
        if raw.is_null() {
            return Err(Error::Transform);
        }
        Ok(Self(Arc::new(NativeTransform {
            raw,
            _context: context,
        })))
    }
    /// The fourth lane is left as initialized by the caller unless COPY_ALPHA is set.
    pub fn apply(&self, input: &[f32], output: &mut [f32]) -> Result<(), Error> {
        if input.len() != output.len() || input.len() % 4 != 0 {
            return Err(Error::BufferSize);
        }
        lx_par::par_bands_mut(output, 4, 1024, |i, band| {
            self.apply_serial(&input[i * 4..i * 4 + band.len()], band)
                .expect("whole pixel band");
        });
        Ok(())
    }

    /// Transform a contiguous band on the calling thread, for a caller that already bands work.
    pub fn apply_serial(&self, input: &[f32], output: &mut [f32]) -> Result<(), Error> {
        if input.len() != output.len() || input.len() % 4 != 0 {
            return Err(Error::BufferSize);
        }
        for (src, dst) in input
            .chunks(4 * 1024 * 1024)
            .zip(output.chunks_mut(4 * 1024 * 1024))
        {
            unsafe {
                ffi::cmsDoTransform(
                    self.0.raw,
                    src.as_ptr().cast(),
                    dst.as_mut_ptr().cast(),
                    (dst.len() / 4) as u32,
                )
            };
        }
        Ok(())
    }

    /// In-place packed float transform. Input and output have the same four-lane stride.
    pub fn apply_in_place_serial(&self, pixels: &mut [f32]) -> Result<(), Error> {
        if pixels.len() % 4 != 0 {
            return Err(Error::BufferSize);
        }
        for band in pixels.chunks_mut(4 * 1024 * 1024) {
            let ptr = band.as_mut_ptr();
            unsafe {
                ffi::cmsDoTransform(self.0.raw, ptr.cast(), ptr.cast(), (band.len() / 4) as u32)
            };
        }
        Ok(())
    }
}

pub fn version() -> i32 {
    unsafe { ffi::cmsGetEncodedCMMversion() }
}

/// Packed RGB input accepted by darktable's printer transform.
pub enum PrinterInput<'a> {
    Rgb8(&'a [u8]),
    Rgb16(&'a [u16]),
}

/// Convert the exported RGB codes to packed printer RGB8 using printprof's
/// descriptors, intent, and BPC flag. A row starts with LCMS's initial cache.
pub fn printer_rgb8(
    input: PrinterInput<'_>,
    width: usize,
    source: &Profile,
    printer: &Profile,
    intent: Intent,
    black_point_compensation: bool,
) -> Result<Vec<u8>, Error> {
    let stride = width.checked_mul(3).ok_or(Error::BufferSize)?;
    let count = u32::try_from(width).map_err(|_| Error::BufferSize)?;
    let (format, len) = match input {
        PrinterInput::Rgb8(data) => (ffi::PixelFormat::RGB_8, data.len()),
        PrinterInput::Rgb16(data) => (ffi::PixelFormat::RGB_16, data.len()),
    };
    if stride == 0 || len == 0 || len % stride != 0 {
        return Err(Error::BufferSize);
    }
    let context = Context::default_context();
    let source = source.open(&context)?;
    let printer = printer.open(&context)?;
    if unsafe { ffi::cmsGetColorSpace(printer.0) } != ffi::ColorSpaceSignature::RgbData {
        return Err(Error::Transform);
    }
    let flags = if black_point_compensation {
        Flags::BLACK_POINT_COMPENSATION
    } else {
        Flags::NONE
    };
    let raw = unsafe {
        ffi::cmsCreateTransform(
            source.0,
            format,
            printer.0,
            ffi::PixelFormat::RGB_8,
            intent.raw(),
            flags.0,
        )
    };
    if raw.is_null() {
        return Err(Error::Transform);
    }
    let transform = NativeTransform {
        raw,
        _context: context,
    };
    let mut out = vec![0; len];
    // LCMS's default integer CachedXFORM maintains its mutable cache on the
    // stack, like the float transform's local pixel state.
    lx_par::par_bands_mut(&mut out, stride, 1, |row, band| {
        do_printer_rows(&transform, &input, row, stride, count, band);
    });
    Ok(out)
}

fn do_printer_rows(
    transform: &NativeTransform,
    input: &PrinterInput<'_>,
    row: usize,
    stride: usize,
    count: u32,
    output: &mut [u8],
) {
    for (offset, dst) in output.chunks_exact_mut(stride).enumerate() {
        let start = (row + offset) * stride;
        let src = match input {
            PrinterInput::Rgb8(data) => data[start..].as_ptr().cast(),
            PrinterInput::Rgb16(data) => data[start..].as_ptr().cast(),
        };
        unsafe { ffi::cmsDoTransform(transform.raw, src, dst.as_mut_ptr().cast(), count) };
    }
}
