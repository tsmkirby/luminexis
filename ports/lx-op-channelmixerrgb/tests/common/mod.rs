//! Shared plumbing for the `lx-op-channelmixerrgb` oracle tests.
//!
//! The captures under `ports/fixtures/channelmixerrgb` are the oracle: each case stores the
//! module's 192-byte `piece`, the work profile's two matrices, the committed params, and one
//! `.in.f32`/`.out.f32` pair of RGBA buffers. Two gates read them:
//!
//! * **gate 1** — the committed piece, byte for byte (tolerance 0);
//! * **gate 2** — every output lane, bit for bit (tolerance 0).
//!
//! Both loaders are shared so the gates cannot disagree about what a fixture says.

#![allow(dead_code)]

use serde_json::Value;
use std::path::{Path, PathBuf};

/// The captured fixtures. Git-ignored, produced by `tools/module_oracle` (see P4-22).
pub const FIXTURES: &str = "C:/Dev/LUMINEXIS/ports/fixtures/channelmixerrgb";

/// The history-migration byte strings the module's own `legacy_params` returned.
pub const MIGRATED: &str = "C:/Dev/LUMINEXIS/ports/fixtures/channelmixerrgb";

/// Quote bare `0x…` tokens outside strings, leaving string contents alone.
///
/// The captures print bit patterns as `0x3f800000`, which JSON does not accept as a number,
/// so the loader turns each one into a string before parsing.
pub fn load(path: &Path) -> Value {
    let s = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len() + 64);
    let mut i = 0usize;
    let mut in_str = false;
    let mut last_sig: Option<u8> = None;
    while i < b.len() {
        let c = b[i];
        if in_str {
            out.push(c as char);
            if c == b'\\' && i + 1 < b.len() {
                out.push(b[i + 1] as char);
                i += 2;
                continue;
            }
            if c == b'"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        if c == b'"' {
            in_str = true;
            out.push('"');
            last_sig = Some(b'"');
            i += 1;
            continue;
        }
        if s[i..].starts_with("0x") && matches!(last_sig, Some(b':') | Some(b'[') | Some(b',')) {
            let start = i;
            i += 2;
            while i < b.len() && (b[i] as char).is_ascii_hexdigit() {
                i += 1;
            }
            out.push('"');
            out.push_str(&s[start..i]);
            out.push('"');
            last_sig = Some(b'"');
            continue;
        }
        out.push(c as char);
        if !matches!(c, b' ' | b'\n' | b'\r' | b'\t') {
            last_sig = Some(c);
        }
        i += 1;
    }
    serde_json::from_str(&out).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

pub fn stem(p: &Path) -> String {
    p.file_stem().unwrap().to_string_lossy().to_string()
}

pub fn f32s(p: &Path) -> Vec<f32> {
    let bytes = std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    bytes.chunks(4).filter(|c| c.len() == 4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

pub fn hex(s: &str) -> Vec<u8> {
    (0..s.len() / 2).map(|i| u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).unwrap()).collect()
}

/// One captured fixture, already parsed.
pub struct Case {
    pub name: String,
    pub path: PathBuf,
    pub v: Value,
}

impl Case {
    /// A four-lane pixel case. The two `legacy-*` captures only carry a migration and a
    /// piece, so they are not image cases.
    pub fn is_pixel_case(&self) -> bool {
        self.v.get("profiles").is_some()
    }

    /// The captures that ran on the GPU. They are evidence for the OpenCL/CPU comparison, not
    /// for this CPU port's parity, so the port refuses to claim them.
    pub fn is_opencl(&self) -> bool {
        self.v["backend"].as_str().map(|s| s.contains("OpenCL") && self.v["ran_on_gpu"].as_bool().unwrap_or(false)).unwrap_or(false)
    }

    pub fn width(&self) -> usize {
        self.v["input_desc"]["width"].as_u64().unwrap_or(0) as usize
    }

    pub fn height(&self) -> usize {
        self.v["input_desc"]["height"].as_u64().unwrap_or(0) as usize
    }

    pub fn commit_bytes(&self) -> Vec<u8> {
        hex(self.v["commit_data_hex"].as_str().expect("commit_data_hex"))
    }

    pub fn input(&self) -> Vec<f32> {
        f32s(&self.path.with_file_name(format!("{}.in.f32", self.name)))
    }

    pub fn expected(&self) -> Vec<f32> {
        f32s(&self.path.with_file_name(format!("{}.out.f32", self.name)))
    }

    /// The work profile's two transposed matrices, row-major.
    pub fn profiles(&self) -> lx_op_channelmixerrgb::Profiles {
        let m = |key: &str| {
            let rows = self.v["profiles"][key].as_array().expect("matrix");
            core::array::from_fn(|r| {
                core::array::from_fn(|c| rows[r][c]["v"].as_f64().unwrap_or(0.0) as f32)
            })
        };
        lx_op_channelmixerrgb::Profiles { rgb_to_xyz: m("work_profile_matrix_in"), xyz_to_rgb: m("work_profile_matrix_out") }
    }

    /// The 160-byte params blob the fixture recorded.
    pub fn params(&self) -> lx_op_channelmixerrgb::Params {
        let p = &self.v["params"];
        let arr = |k: &str| -> [f32; 4] {
            let a = p[k].as_array().cloned().unwrap_or_default();
            core::array::from_fn(|i| a.get(i).map(|x| x.as_f64().unwrap_or(0.0) as f32).unwrap_or(0.0))
        };
        let f = |k: &str| p[k].as_f64().unwrap_or(0.0) as f32;
        let i = |k: &str| p[k].as_i64().unwrap_or(0) as i32;
        let b = |k: &str| p[k].as_bool().unwrap_or(false);
        lx_op_channelmixerrgb::Params {
            red: arr("red"),
            green: arr("green"),
            blue: arr("blue"),
            saturation: arr("saturation"),
            lightness: arr("lightness"),
            grey: arr("grey"),
            normalize_r: b("normalize_R"),
            normalize_g: b("normalize_G"),
            normalize_b: b("normalize_B"),
            normalize_sat: b("normalize_sat"),
            normalize_light: b("normalize_light"),
            normalize_grey: b("normalize_grey"),
            illuminant: lx_op_channelmixerrgb::Illuminant::from_i32(i("illuminant"))
                .expect("illuminant"),
            illum_fluo: i("illum_fluo"),
            illum_led: i("illum_led"),
            adaptation: lx_op_channelmixerrgb::Adaptation::from_i32(i("adaptation"))
                .expect("adaptation"),
            x: f("x"),
            y: f("y"),
            temperature: f("temperature"),
            gamut: f("gamut"),
            clip: b("clip"),
            version: lx_op_channelmixerrgb::Version::from_i32(i("version")).expect("version"),
        }
    }

    /// The pipeline state `commit_params` saw.
    ///
    /// The RAW captures record three chroma snapshots. `chroma_at_reload` is the one live at
    /// commit, and it is what makes the committed `CAMERA` piece reproducible: `wb_coeffs` is
    /// still the identity there, so `_get_white_balance_coeff` reports no change and the
    /// resolve finds nothing, which leaves the stored `x`/`y` in place.
    ///
    /// The bridge that produced these captures ran `commit_params` on a scratch pipe, so the
    /// image metadata was not attached either. That is the `image: None` below, and it is the
    /// documented reason the piece carries `params.x`/`params.y` rather than a camera-derived
    /// white. The refresh that does use the camera happens at `process` time — see
    /// [`Case::process_context`].
    pub fn commit_context(&self) -> lx_op_channelmixerrgb::CommitContext {
        let mut ctx = self.context_from(self.v.get("chroma_at_reload"));
        ctx.image = None;
        ctx
    }

    /// The pipeline state `process` saw.
    ///
    /// By then `temperature`'s own `commit_params` has published the as-shot coefficients
    /// (temperature.c:704-726), which is what the `CAMERA` refresh re-derives from.
    pub fn process_context(&self) -> lx_op_channelmixerrgb::CommitContext {
        self.context_from(self.v.get("chroma_before_process"))
    }

    fn context_from(&self, chroma: Option<&Value>) -> lx_op_channelmixerrgb::CommitContext {
        let mut ctx = lx_op_channelmixerrgb::CommitContext::synthetic();
        let lane = |v: &Value| -> [f64; 4] {
            let a = v.as_array().cloned().unwrap_or_default();
            core::array::from_fn(|i| a.get(i).map(|x| x["v"].as_f64().unwrap_or(1.0)).unwrap_or(1.0))
        };
        if let Some(ch) = chroma {
            let wb = ch["wb_coeffs"].as_array().cloned().unwrap_or_default();
            ctx.chroma.wb_coeffs = core::array::from_fn(|i| {
                wb.get(i).map(|x| x["v"].as_f64().unwrap_or(1.0) as f32).unwrap_or(1.0)
            });
            ctx.chroma.d65_coeffs = lane(&ch["D65coeffs"]);
            ctx.chroma.as_shot = lane(&ch["as_shot"]);
            ctx.chroma.late_correction = ch["late_correction"].as_bool().unwrap_or(false);
        }
        if chroma.is_some() {
            // The Nikon Z 6 II as-shot coefficients are the raw WB the capture started from.
            ctx.image = Some(lx_op_channelmixerrgb::CameraImage::nikon_z6_2([1.7265625, 1.0, 1.3359375, 0.0]));
        }
        ctx
    }
}

pub fn cases() -> Vec<Case> {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(FIXTURES)
        .unwrap_or_else(|e| panic!("{FIXTURES}: {e}"))
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    paths.sort();
    paths
        .into_iter()
        .map(|path| {
            let v = load(&path);
            let name = stem(&path);
            Case { name, path, v }
        })
        .collect()
}

/// The ordered-integer distance between two `f32` values, so a ULP count is meaningful across
/// a sign change.
pub fn ulp_delta(a: f32, b: f32) -> i64 {
    let key = |x: f32| -> i64 {
        let i = x.to_bits() as i32 as i64;
        if i < 0 {
            i64::MIN / 2 - i
        } else {
            i
        }
    };
    key(b) - key(a)
}
