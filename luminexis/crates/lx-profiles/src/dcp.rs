//! DNG camera profile (DCP) reader and table evaluation.
//! Format follows the Adobe DNG specification camera-profile TIFF layout.

use crate::{MAX_FILE_BYTES, MAX_TABLE_SAMPLES};

const MAGIC_CR: u16 = 0x4352;
const TAG_UNIQUE_CAMERA_MODEL: u16 = 50708;
const TAG_COLOR_MATRIX1: u16 = 50721;
const TAG_COLOR_MATRIX2: u16 = 50722;
const TAG_CAMERA_CALIBRATION1: u16 = 50723;
const TAG_CAMERA_CALIBRATION2: u16 = 50724;
const TAG_CALIBRATION_ILLUMINANT1: u16 = 50778;
const TAG_CALIBRATION_ILLUMINANT2: u16 = 50779;
const TAG_PROFILE_NAME: u16 = 50936;
const TAG_HUE_SAT_DIMS: u16 = 50937;
const TAG_HUE_SAT_DATA1: u16 = 50938;
const TAG_HUE_SAT_DATA2: u16 = 50939;
const TAG_TONE_CURVE: u16 = 50940;
const TAG_COPYRIGHT: u16 = 50942;
const TAG_FORWARD_MATRIX1: u16 = 50964;
const TAG_FORWARD_MATRIX2: u16 = 50965;
const TAG_LOOK_DIMS: u16 = 50981;
const TAG_LOOK_DATA: u16 = 50982;
const TAG_HUE_SAT_ENCODING: u16 = 51107;
const TAG_LOOK_ENCODING: u16 = 51108;
const TAG_BASELINE_EXPOSURE_OFFSET: u16 = 51109;
const TAG_PROFILE_UUID: u16 = 50932; // ProfileCalibrationSignature is ASCII; UUID may live in XMP 700
const TAG_XMP: u16 = 700;

#[derive(Debug)]
pub enum DcpError {
    TooLarge,
    Truncated,
    BadMagic,
    Unsupported(&'static str),
    InvalidTable,
}

impl std::fmt::Display for DcpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooLarge => write!(f, "DCP exceeds the size bound"),
            Self::Truncated => write!(f, "DCP is truncated"),
            Self::BadMagic => write!(f, "not a camera profile"),
            Self::Unsupported(reason) => write!(f, "{reason}"),
            Self::InvalidTable => write!(f, "invalid profile table dimensions"),
        }
    }
}

impl std::error::Error for DcpError {}

#[derive(Clone, Debug)]
pub struct HueSatMap {
    pub hue_divs: u32,
    pub sat_divs: u32,
    pub val_divs: u32,
    pub encoding: u32,
    pub data1: Vec<f32>,
    pub data2: Option<Vec<f32>>,
}

#[derive(Clone, Debug)]
pub struct LookTable {
    pub hue_divs: u32,
    pub sat_divs: u32,
    pub val_divs: u32,
    pub encoding: u32,
    pub data: Vec<f32>,
}

#[derive(Clone, Debug)]
pub struct RgbTable {
    pub dimensions: u32,
    pub divisions: u32,
    pub primaries: u32,
    pub gamma: u32,
    pub samples: Vec<f32>,
}

#[derive(Clone, Debug)]
pub struct CameraProfile {
    pub unique_camera_model: String,
    pub name: String,
    pub uuid: Option<String>,
    pub copyright: Option<String>,
    pub illuminant1: u16,
    pub illuminant2: Option<u16>,
    pub color_matrix1: [f64; 9],
    pub color_matrix2: Option<[f64; 9]>,
    pub calibration1: Option<[f64; 9]>,
    pub calibration2: Option<[f64; 9]>,
    pub forward_matrix1: Option<[f64; 9]>,
    pub forward_matrix2: Option<[f64; 9]>,
    pub huesat: Option<HueSatMap>,
    pub look: Option<LookTable>,
    pub tone_curve: Option<Vec<(f32, f32)>>,
    pub baseline_exposure_offset: f32,
}

impl CameraProfile {
    pub fn dual_illuminant(&self) -> bool {
        self.color_matrix2.is_some() && self.illuminant2.is_some()
    }

    /// Interpolate ColorMatrix by correlated colour temperature weight in 0..=1
    /// (0 = illuminant 1, 1 = illuminant 2), matching the DNG inverse-CCT blend.
    pub fn color_matrix_at(&self, weight: f64) -> [f64; 9] {
        match self.color_matrix2 {
            Some(matrix2) => lerp_matrix(self.color_matrix1, matrix2, weight.clamp(0.0, 1.0)),
            None => self.color_matrix1,
        }
    }

    pub fn xyz_to_cam(&self, weight: f64) -> [f32; 9] {
        self.color_matrix_at(weight).map(|v| v as f32)
    }
}

pub(crate) fn matches_base(bytes:&[u8],make:&str,model:&str,name:&str)->bool{
    let Ok(tiff)=Tiff::parse(bytes) else{return false};
    tiff.ascii(TAG_UNIQUE_CAMERA_MODEL).is_some_and(|camera|crate::camera_matches(make,model,&camera))
        && tiff.ascii(TAG_PROFILE_NAME).is_some_and(|profile|profile.eq_ignore_ascii_case(name))
}

pub fn parse_dcp(bytes: &[u8]) -> Result<CameraProfile, DcpError> {
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(DcpError::TooLarge);
    }
    let tiff = Tiff::parse(bytes)?;
    let unique = tiff.ascii(TAG_UNIQUE_CAMERA_MODEL).unwrap_or_default();
    if unique.is_empty() {
        return Err(DcpError::Unsupported("DCP is missing UniqueCameraModel"));
    }
    let color_matrix1 = tiff
        .srational9(TAG_COLOR_MATRIX1)
        .ok_or(DcpError::Unsupported("DCP is missing ColorMatrix1"))?;
    let illuminant1 = tiff.short(TAG_CALIBRATION_ILLUMINANT1).unwrap_or(21);
    let color_matrix2 = tiff.srational9(TAG_COLOR_MATRIX2);
    let illuminant2 = tiff.short(TAG_CALIBRATION_ILLUMINANT2);
    if color_matrix2.is_some() != illuminant2.is_some() {
        return Err(DcpError::Unsupported(
            "dual-illuminant DCP is missing a matrix or illuminant",
        ));
    }
    let huesat = parse_huesat(&tiff)?;
    let look = parse_look(&tiff)?;
    let tone_curve = tiff.floats(TAG_TONE_CURVE).and_then(|values| {
        if values.is_empty() || values == [0.,0.] {
            Some(Vec::new()) // explicit no-curve request, distinct from a missing tag
        } else if values.len() < 4 || values.len() % 2 != 0 {
            None
        } else {
            Some(
                values
                    .chunks_exact(2)
                    .map(|pair| (pair[0], pair[1]))
                    .collect(),
            )
        }
    });
    let uuid = tiff
        .ascii(TAG_PROFILE_UUID)
        .or_else(|| tiff.bytes(TAG_XMP).and_then(|b| uuid_from_xmp(&b)));
    Ok(CameraProfile {
        unique_camera_model: unique,
        name: tiff
            .ascii(TAG_PROFILE_NAME)
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| "Camera profile".into()),
        uuid,
        copyright: tiff.ascii(TAG_COPYRIGHT),
        illuminant1,
        illuminant2,
        color_matrix1,
        color_matrix2,
        calibration1: tiff.srational9(TAG_CAMERA_CALIBRATION1),
        calibration2: tiff.srational9(TAG_CAMERA_CALIBRATION2),
        forward_matrix1: tiff.srational9(TAG_FORWARD_MATRIX1),
        forward_matrix2: tiff.srational9(TAG_FORWARD_MATRIX2),
        huesat,
        look,
        tone_curve,
        baseline_exposure_offset: tiff
            .srational(TAG_BASELINE_EXPOSURE_OFFSET)
            .unwrap_or(0.0) as f32,
    })
}

fn parse_huesat(tiff: &Tiff<'_>) -> Result<Option<HueSatMap>, DcpError> {
    let Some(dims) = tiff.longs(TAG_HUE_SAT_DIMS) else {
        return Ok(None);
    };
    if dims.len() < 3 {
        return Err(DcpError::InvalidTable);
    }
    let (hue_divs, sat_divs, val_divs) = (dims[0], dims[1], dims[2]);
    let samples = table_len(hue_divs, sat_divs, val_divs)?;
    let data1 = tiff.floats(TAG_HUE_SAT_DATA1).ok_or(DcpError::InvalidTable)?;
    if data1.len() != samples {
        return Err(DcpError::InvalidTable);
    }
    let data2 = tiff.floats(TAG_HUE_SAT_DATA2);
    if let Some(data2) = &data2 {
        if data2.len() != samples {
            return Err(DcpError::InvalidTable);
        }
    }
    Ok(Some(HueSatMap {
        hue_divs,
        sat_divs,
        val_divs,
        encoding: tiff.long(TAG_HUE_SAT_ENCODING).unwrap_or(0),
        data1,
        data2,
    }))
}

fn parse_look(tiff: &Tiff<'_>) -> Result<Option<LookTable>, DcpError> {
    let Some(dims) = tiff.longs(TAG_LOOK_DIMS) else {
        return Ok(None);
    };
    if dims.len() < 3 {
        return Err(DcpError::InvalidTable);
    }
    let (hue_divs, sat_divs, val_divs) = (dims[0], dims[1], dims[2]);
    let samples = table_len(hue_divs, sat_divs, val_divs)?;
    let data = tiff.floats(TAG_LOOK_DATA).ok_or(DcpError::InvalidTable)?;
    if data.len() != samples {
        return Err(DcpError::InvalidTable);
    }
    Ok(Some(LookTable {
        hue_divs,
        sat_divs,
        val_divs,
        encoding: tiff.long(TAG_LOOK_ENCODING).unwrap_or(0),
        data,
    }))
}

fn table_len(hue: u32, sat: u32, val: u32) -> Result<usize, DcpError> {
    if hue == 0 || sat < 2 || val == 0 {
        return Err(DcpError::InvalidTable);
    }
    let samples = (hue as usize)
        .checked_mul(sat as usize)
        .and_then(|v| v.checked_mul(val as usize))
        .and_then(|v| v.checked_mul(3))
        .ok_or(DcpError::InvalidTable)?;
    if samples > MAX_TABLE_SAMPLES {
        return Err(DcpError::InvalidTable);
    }
    Ok(samples)
}

fn uuid_from_xmp(bytes: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(bytes).ok()?;
    for key in ["crs:UUID=\"", "ProfileUUID=\"", "uuid=\""] {
        if let Some(start) = text.find(key) {
            let rest = &text[start + key.len()..];
            if let Some(end) = rest.find('"') {
                return Some(rest[..end].to_string());
            }
        }
    }
    None
}

fn lerp_matrix(a: [f64; 9], b: [f64; 9], t: f64) -> [f64; 9] {
    std::array::from_fn(|i| a[i] * (1.0 - t) + b[i] * t)
}

/// Apply a DCP HueSatMap to one pixel, following the DNG specification's HSV interpolation.
///
/// `rgb` is linear ProPhoto. With encoding 1 the value axis
/// is sRGB encoded: the lookup and the value scale both work on the encoded value.
pub fn apply_huesat(map: &HueSatMap, data: &[f32], rgb: [f32; 3]) -> [f32; 3] {
    apply_hsv_table(
        map.hue_divs,
        map.sat_divs,
        map.val_divs,
        map.encoding,
        data,
        rgb,
    )
}

/// Apply a look table to one pixel, in the same HSV domain as [`apply_huesat`].
pub fn apply_look_table(table: &LookTable, rgb: [f32; 3]) -> [f32; 3] {
    apply_hsv_table(
        table.hue_divs,
        table.sat_divs,
        table.val_divs,
        table.encoding,
        &table.data,
        rgb,
    )
}

fn apply_hsv_table(
    hue_divs: u32,
    sat_divs: u32,
    val_divs: u32,
    encoding: u32,
    data: &[f32],
    rgb: [f32; 3],
) -> [f32; 3] {
    let (h,s,v) = rgb_to_hsv(rgb.map(|x| if x.is_finite() {x.max(0.)} else {0.}));
    let encoded = encoding == 1 && val_divs > 1;
    let index = if encoded { linear_to_srgb(v.min(1.)) } else { v.min(1.) };
    let (dh,ss,vs) = sample_hsv(hue_divs,sat_divs,val_divs,data,h,s,index.clamp(0.,1.));
    let value = if encoded { srgb_to_linear((linear_to_srgb(v) * vs).max(0.)) } else { (v * vs).max(0.) };
    hsv_to_rgb((h + dh/60.).rem_euclid(6.), (s*ss).clamp(0.,1.), value)
}

/// Interpolate the hue shift (degrees) and saturation/value scales for one pixel.
///
/// Mirrors `RefBaselineHueSatMap` in the DNG SDK: `h` is 0..6, `s` and `v` are 0..1. The
/// `val_divs < 2` branch is the "2.5D" table almost every camera profile ships.
fn sample_hsv(
    hue_divs: u32,
    sat_divs: u32,
    val_divs: u32,
    data: &[f32],
    h: f32,
    s: f32,
    v: f32,
) -> (f32, f32, f32) {
    let h_scale = if hue_divs < 2 {
        0.0
    } else {
        hue_divs as f32 * (1.0 / 6.0)
    };
    let s_scale = sat_divs.saturating_sub(1) as f32;
    let v_scale = val_divs.saturating_sub(1) as f32;
    let max_hue = hue_divs as i32 - 1;
    let max_sat = sat_divs as i32 - 2;
    let max_val = val_divs as i32 - 2;

    let h_scaled = h * h_scale;
    let s_scaled = s * s_scale;

    // Index and neighbour selection, shared by both branches.
    let pin = |lo: i32, value: i32, hi: i32| value.clamp(lo, hi);
    let mut h0 = pin(0, h_scaled as i32, max_hue);
    let s0 = pin(0, s_scaled as i32, max_sat);
    let mut h1 = h0 + 1;
    if h0 >= max_hue {
        h0 = max_hue;
        h1 = 0;
    }
    let h_fract1 = h_scaled - h0 as f32;
    let s_fract1 = s_scaled - s0 as f32;
    let h_fract0 = 1.0 - h_fract1;
    let s_fract0 = 1.0 - s_fract1;

    // Table layout: value slowest, then hue, then saturation.
    let hue_step = sat_divs as i64;
    let val_step = hue_divs as i64 * hue_step;
    let at = |v_index: i32, h_index: i32, s_index: i32| -> [f32; 3] {
        let index = v_index as i64 * val_step + h_index as i64 * hue_step + s_index as i64;
        let base = index as usize * 3;
        match data.get(base..base + 3) {
            Some(triple) => [triple[0], triple[1], triple[2]],
            None => [0.0, 0.0, 0.0],
        }
    };

    let (hue_shift, sat_scale, val_scale) = if val_divs < 2 {
        let e00 = at(0, h0, s0);
        let e01 = at(0, h1, s0);
        let e10 = at(0, h0, s0 + 1);
        let e11 = at(0, h1, s0 + 1);
        let blend = |a: f32, b: f32, c: f32, d: f32| {
            let top = h_fract0 * a + h_fract1 * b;
            let bottom = h_fract0 * c + h_fract1 * d;
            s_fract0 * top + s_fract1 * bottom
        };
        (
            blend(e00[0], e01[0], e10[0], e11[0]),
            blend(e00[1], e01[1], e10[1], e11[1]),
            blend(e00[2], e01[2], e10[2], e11[2]),
        )
    } else {
        let v_scaled = v * v_scale;
        let v0 = pin(0, v_scaled as i32, max_val);
        let v1 = v0 + 1;
        let v_fract1 = v_scaled - v0 as f32;
        let v_fract0 = 1.0 - v_fract1;
        let blend = |channel: usize| {
            let low = {
                let a = at(v0, h0, s0)[channel];
                let b = at(v0, h1, s0)[channel];
                let c = at(v0, h0, s0 + 1)[channel];
                let d = at(v0, h1, s0 + 1)[channel];
                s_fract0 * (h_fract0 * a + h_fract1 * b) + s_fract1 * (h_fract0 * c + h_fract1 * d)
            };
            let high = {
                let a = at(v1, h0, s0)[channel];
                let b = at(v1, h1, s0)[channel];
                let c = at(v1, h0, s0 + 1)[channel];
                let d = at(v1, h1, s0 + 1)[channel];
                s_fract0 * (h_fract0 * a + h_fract1 * b) + s_fract1 * (h_fract0 * c + h_fract1 * d)
            };
            v_fract0 * low + v_fract1 * high
        };
        (blend(0), blend(1), blend(2))
    };
    (hue_shift, sat_scale, val_scale)
}

/// `DNG_RGBtoHSV`: `h` in 0..6, `s` and `v` in 0..1.
pub(crate) fn rgb_to_hsv(rgb: [f32; 3]) -> (f32, f32, f32) {
    let v = rgb[0].max(rgb[1]).max(rgb[2]);
    let min = rgb[0].min(rgb[1]).min(rgb[2]);
    let gap = v - min;
    let mut h = 0.0f32;
    if gap > 0.0 {
        if rgb[0] == v {
            h = (rgb[1] - rgb[2]) / gap;
            if h < 0.0 {
                h += 6.0;
            }
        } else if rgb[1] == v {
            h = 2.0 + (rgb[2] - rgb[0]) / gap;
        } else {
            h = 4.0 + (rgb[0] - rgb[1]) / gap;
        }
    }
    let s = if v > 0.0 { gap / v } else { 0.0 };
    (h, s, v)
}

/// `DNG_HSVtoRGB`. `h` is 0..6; `i == 6` is treated as `i == 0`, as the SDK documents.
fn hsv_to_rgb(h: f32, s: f32, v: f32) -> [f32; 3] {
    if !(s > 0.0) {
        return [v, v, v];
    }
    let mut h = h % 6.0;
    if h < 0.0 {
        h += 6.0;
    }
    let i = h as i32;
    let f = h - i as f32;
    let p = v * (1.0 - s);
    let q = v * (1.0 - s * f);
    let t = v * (1.0 - s * (1.0 - f));
    match i {
        0 | 6 => [v, t, p],
        1 => [q, v, p],
        2 => [p, v, t],
        3 => [p, q, v],
        4 => [t, p, v],
        _ => [v, p, q],
    }
}

fn linear_to_srgb(x: f32) -> f32 {
    if x <= 0.0031308 {
        12.92 * x
    } else {
        1.055 * x.powf(1.0 / 2.4) - 0.055
    }
}

fn srgb_to_linear(x: f32) -> f32 {
    if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) }
}



struct Tiff<'a> {
    bytes: &'a [u8],
    le: bool,
    entries: Vec<IfdEntry>,
}

#[derive(Clone, Copy)]
struct IfdEntry {
    tag: u16,
    typ: u16,
    count: u32,
    value: u32,
}

impl<'a> Tiff<'a> {
    fn parse(bytes: &'a [u8]) -> Result<Self, DcpError> {
        if bytes.len() < 8 {
            return Err(DcpError::Truncated);
        }
        let le = match &bytes[0..2] {
            b"II" => true,
            b"MM" => false,
            _ => return Err(DcpError::BadMagic),
        };
        let magic = read_u16(bytes, 2, le)?;
        if magic != MAGIC_CR && magic != 42 {
            return Err(DcpError::BadMagic);
        }
        let ifd = read_u32(bytes, 4, le)? as usize;
        if ifd + 2 > bytes.len() {
            return Err(DcpError::Truncated);
        }
        let count = read_u16(bytes, ifd, le)? as usize;
        if count > 256 {
            return Err(DcpError::Unsupported("DCP IFD has too many entries"));
        }
        let mut entries = Vec::with_capacity(count);
        for i in 0..count {
            let off = ifd + 2 + i * 12;
            if off + 12 > bytes.len() {
                return Err(DcpError::Truncated);
            }
            entries.push(IfdEntry {
                tag: read_u16(bytes, off, le)?,
                typ: read_u16(bytes, off + 2, le)?,
                count: read_u32(bytes, off + 4, le)?,
                value: read_u32(bytes, off + 8, le)?,
            });
        }
        Ok(Self { bytes, le, entries })
    }

    fn entry(&self, tag: u16) -> Option<IfdEntry> {
        self.entries.iter().copied().find(|entry| entry.tag == tag)
    }

    fn payload(&self, entry: IfdEntry) -> Result<Vec<u8>, DcpError> {
        let width = type_size(entry.typ).ok_or(DcpError::Unsupported("unsupported TIFF type"))?;
        let nbytes = (entry.count as usize)
            .checked_mul(width)
            .ok_or(DcpError::Truncated)?;
        if nbytes <= 4 {
            let file_off = self.file_value_offset(entry)?;
            let slice = self
                .bytes
                .get(file_off..file_off + nbytes)
                .ok_or(DcpError::Truncated)?;
            Ok(slice.to_vec())
        } else {
            let off = entry.value as usize;
            let slice = self
                .bytes
                .get(off..off + nbytes)
                .ok_or(DcpError::Truncated)?;
            Ok(slice.to_vec())
        }
    }

    fn file_value_offset(&self, target: IfdEntry) -> Result<usize, DcpError> {
        let ifd = read_u32(self.bytes, 4, self.le)? as usize;
        let count = read_u16(self.bytes, ifd, self.le)? as usize;
        for i in 0..count {
            let off = ifd + 2 + i * 12;
            let tag = read_u16(self.bytes, off, self.le)?;
            if tag == target.tag {
                return Ok(off + 8);
            }
        }
        Err(DcpError::Truncated)
    }

    fn ascii(&self, tag: u16) -> Option<String> {
        let entry = self.entry(tag)?;
        let payload = self.payload(entry).ok()?;
        let text = payload.split(|b| *b == 0).next().unwrap_or(&payload);
        String::from_utf8(text.to_vec()).ok()
    }

    fn bytes(&self, tag: u16) -> Option<Vec<u8>> {
        let entry = self.entry(tag)?;
        self.payload(entry).ok()
    }

    fn short(&self, tag: u16) -> Option<u16> {
        let entry = self.entry(tag)?;
        let payload = self.payload(entry).ok()?;
        if payload.len() < 2 {
            return None;
        }
        Some(if self.le {
            u16::from_le_bytes(payload[0..2].try_into().ok()?)
        } else {
            u16::from_be_bytes(payload[0..2].try_into().ok()?)
        })
    }

    fn long(&self, tag: u16) -> Option<u32> {
        let entry = self.entry(tag)?;
        let payload = self.payload(entry).ok()?;
        if payload.len() < 4 {
            return self.short(tag).map(u32::from);
        }
        Some(if self.le {
            u32::from_le_bytes(payload[0..4].try_into().ok()?)
        } else {
            u32::from_be_bytes(payload[0..4].try_into().ok()?)
        })
    }

    fn longs(&self, tag: u16) -> Option<Vec<u32>> {
        let entry = self.entry(tag)?;
        let payload = self.payload(entry).ok()?;
        let mut out = Vec::new();
        if entry.typ == 3 {
            for chunk in payload.chunks_exact(2) {
                out.push(if self.le {
                    u16::from_le_bytes(chunk.try_into().ok()?) as u32
                } else {
                    u16::from_be_bytes(chunk.try_into().ok()?) as u32
                });
            }
        } else {
            for chunk in payload.chunks_exact(4) {
                out.push(if self.le {
                    u32::from_le_bytes(chunk.try_into().ok()?)
                } else {
                    u32::from_be_bytes(chunk.try_into().ok()?)
                });
            }
        }
        Some(out)
    }

    fn srational(&self, tag: u16) -> Option<f64> {
        self.srational9_n(tag, 1).map(|v| v[0])
    }

    fn srational9(&self, tag: u16) -> Option<[f64; 9]> {
        let values = self.srational9_n(tag, 9)?;
        Some(std::array::from_fn(|i| values[i]))
    }

    fn srational9_n(&self, tag: u16, n: usize) -> Option<Vec<f64>> {
        let entry = self.entry(tag)?;
        let payload = self.payload(entry).ok()?;
        if payload.len() < n * 8 {
            return None;
        }
        let mut out = Vec::with_capacity(n);
        for i in 0..n {
            let num = read_i32_slice(&payload[i * 8..i * 8 + 4], self.le)?;
            let den = read_i32_slice(&payload[i * 8 + 4..i * 8 + 8], self.le)?;
            if den == 0 {
                return None;
            }
            out.push(num as f64 / den as f64);
        }
        Some(out)
    }

    fn floats(&self, tag: u16) -> Option<Vec<f32>> {
        let entry = self.entry(tag)?;
        let payload = self.payload(entry).ok()?;
        let mut out = Vec::with_capacity(entry.count as usize);
        for chunk in payload.chunks_exact(4) {
            let bits = if self.le {
                u32::from_le_bytes(chunk.try_into().ok()?)
            } else {
                u32::from_be_bytes(chunk.try_into().ok()?)
            };
            out.push(f32::from_bits(bits));
        }
        Some(out)
    }
}

fn type_size(typ: u16) -> Option<usize> {
    Some(match typ {
        1 | 2 | 6 | 7 => 1,
        3 | 8 => 2,
        4 | 9 | 11 => 4,
        5 | 10 | 12 => 8,
        _ => return None,
    })
}

fn read_u16(bytes: &[u8], off: usize, le: bool) -> Result<u16, DcpError> {
    let slice = bytes.get(off..off + 2).ok_or(DcpError::Truncated)?;
    Ok(if le {
        u16::from_le_bytes(slice.try_into().unwrap())
    } else {
        u16::from_be_bytes(slice.try_into().unwrap())
    })
}

fn read_u32(bytes: &[u8], off: usize, le: bool) -> Result<u32, DcpError> {
    let slice = bytes.get(off..off + 4).ok_or(DcpError::Truncated)?;
    Ok(if le {
        u32::from_le_bytes(slice.try_into().unwrap())
    } else {
        u32::from_be_bytes(slice.try_into().unwrap())
    })
}

fn read_i32_slice(bytes: &[u8], le: bool) -> Option<i32> {
    Some(if le {
        i32::from_le_bytes(bytes.try_into().ok()?)
    } else {
        i32::from_be_bytes(bytes.try_into().ok()?)
    })
}

/// Write a little-endian synthetic DCP for tests. Not Adobe data.
pub fn write_synthetic_dcp(profile: &CameraProfile) -> Vec<u8> {
    let mut extras: Vec<(u16, u16, u32, Vec<u8>)> = Vec::new();
    extras.push((
        TAG_UNIQUE_CAMERA_MODEL,
        2,
        (profile.unique_camera_model.len() + 1) as u32,
        ascii_bytes(&profile.unique_camera_model),
    ));
    extras.push((
        TAG_PROFILE_NAME,
        2,
        (profile.name.len() + 1) as u32,
        ascii_bytes(&profile.name),
    ));
    extras.push((
        TAG_COLOR_MATRIX1,
        10,
        9,
        srational_bytes(&profile.color_matrix1),
    ));
    extras.push((
        TAG_CALIBRATION_ILLUMINANT1,
        3,
        1,
        (profile.illuminant1 as u32).to_le_bytes()[..2].to_vec(),
    ));
    if let (Some(matrix), Some(illuminant)) = (profile.color_matrix2, profile.illuminant2) {
        extras.push((TAG_COLOR_MATRIX2, 10, 9, srational_bytes(&matrix)));
        extras.push((
            TAG_CALIBRATION_ILLUMINANT2,
            3,
            1,
            (illuminant as u32).to_le_bytes()[..2].to_vec(),
        ));
    }
    if let Some(map) = &profile.huesat {
        extras.push((
            TAG_HUE_SAT_DIMS,
            4,
            3,
            [map.hue_divs, map.sat_divs, map.val_divs]
                .into_iter()
                .flat_map(u32::to_le_bytes)
                .collect(),
        ));
        extras.push((
            TAG_HUE_SAT_DATA1,
            11,
            map.data1.len() as u32,
            map.data1.iter().flat_map(|v| v.to_le_bytes()).collect(),
        ));
        if let Some(data2) = &map.data2 {
            extras.push((
                TAG_HUE_SAT_DATA2,
                11,
                data2.len() as u32,
                data2.iter().flat_map(|v| v.to_le_bytes()).collect(),
            ));
        }
    }
    if let Some(look) = &profile.look {
        extras.push((
            TAG_LOOK_DIMS,
            4,
            3,
            [look.hue_divs, look.sat_divs, look.val_divs]
                .into_iter()
                .flat_map(u32::to_le_bytes)
                .collect(),
        ));
        extras.push((
            TAG_LOOK_DATA,
            11,
            look.data.len() as u32,
            look.data.iter().flat_map(|v| v.to_le_bytes()).collect(),
        ));
    }
    if let Some(curve) = &profile.tone_curve {
        extras.push((
            TAG_TONE_CURVE,
            11,
            (curve.len() * 2) as u32,
            curve
                .iter()
                .flat_map(|(x, y)| x.to_le_bytes().into_iter().chain(y.to_le_bytes()))
                .collect(),
        ));
    }
    if profile.baseline_exposure_offset != 0.0 {
        extras.push((
            TAG_BASELINE_EXPOSURE_OFFSET,
            10,
            1,
            srational_bytes(&[profile.baseline_exposure_offset as f64]),
        ));
    }
    extras.sort_by_key(|entry| entry.0);
    encode_tiff(&extras)
}

fn ascii_bytes(text: &str) -> Vec<u8> {
    let mut bytes = text.as_bytes().to_vec();
    bytes.push(0);
    bytes
}

fn srational_bytes(values: &[f64]) -> Vec<u8> {
    let mut out = Vec::new();
    for value in values {
        let den = 10000i32;
        let num = (value * den as f64).round() as i32;
        out.extend_from_slice(&num.to_le_bytes());
        out.extend_from_slice(&den.to_le_bytes());
    }
    out
}

fn encode_tiff(entries: &[(u16, u16, u32, Vec<u8>)]) -> Vec<u8> {
    let ifd_off = 8usize;
    let ifd_size = 2 + entries.len() * 12 + 4;
    let mut extra_off = ifd_off + ifd_size;
    let mut payloads = Vec::new();
    let mut ifd = Vec::new();
    ifd.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    for (tag, typ, count, data) in entries {
        ifd.extend_from_slice(&tag.to_le_bytes());
        ifd.extend_from_slice(&typ.to_le_bytes());
        ifd.extend_from_slice(&count.to_le_bytes());
        if data.len() <= 4 {
            let mut inline = [0u8; 4];
            inline[..data.len()].copy_from_slice(data);
            ifd.extend_from_slice(&inline);
        } else {
            ifd.extend_from_slice(&(extra_off as u32).to_le_bytes());
            extra_off += data.len();
            payloads.extend_from_slice(data);
        }
    }
    ifd.extend_from_slice(&0u32.to_le_bytes());
    let mut out = Vec::new();
    out.extend_from_slice(b"II");
    out.extend_from_slice(&MAGIC_CR.to_le_bytes());
    out.extend_from_slice(&(ifd_off as u32).to_le_bytes());
    out.extend_from_slice(&ifd);
    out.extend_from_slice(&payloads);
    out
}

pub fn identity_matrix() -> [f64; 9] {
    [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]
}
