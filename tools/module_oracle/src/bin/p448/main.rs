//! P4-48: oracle fixtures for shadhi, bilat and atrous.
//!
//! usage: p448 <clean|capture|opencl|det|verify|validate|state|taps|one> [module ...]
//!                 [--case NAME] [--backend cpu|opencl]
//!
//! Reads docs/ports/{shadhi,bilat,atrous}-fixtures.json and writes
//! ports/fixtures/{shadhi,bilat,atrous}/.
//!
//! What this adds over P4-22 (`p422.rs`) and P4-34 (`p434.rs`):
//!   * the three modules' committed piece data, read through replicas whose every size
//!     and offset is `_Static_assert`ed against the shipped layout (P4-45's lesson: an
//!     unasserted replica is a fixture that can lie);
//!   * the **intermediate taps the dossiers ask for** - the recursive Gaussian's
//!     coefficients and vertical pass, the bilateral grid after splat/X/Y/Z, the
//!     local-Laplacian pyramid levels, the EAW per-scale arrays and per-tap weights, and
//!     shadhi's per-chunk mixing - each from the shipped object where darktable exposes
//!     one and from a transcription where it does not. `p448 taps` runs
//!     `bin/p448_xcheck.exe`, which requires every transcription to be bit-identical to
//!     the shipped computation before a fixture uses it;
//!   * `legacy_params()` driven on the exact little-endian blobs the plans name, with the
//!     migrated blob committed and its piece recorded;
//!   * built-in presets read out of darktable's own preset table, not re-derived;
//!   * one process per case with a deadline (dt_init is a singleton and these modules
//!     keep process-wide state), and the `threads` axis driven through darktable's own
//!     `num_openmp_threads`;
//!   * CPU first. An OpenCL case runs in its own process with the runtime up, and is
//!     recorded as skipped with the reason when the device path cannot run - never
//!     replaced by a CPU capture.
#[path = "../../sha.rs"]
mod sha;
mod atrous;
mod cases;

use sha::sha256_bytes;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;

const ROOT: &str = r"C:\Dev\LUMINEXIS";
const Z62: &str = "C:\\Dev\\LUMINEXIS_data\\corpus\\nikon\\Nikon_-_Z_6_2_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF";
const Z62_SHA256: &str = "1b67d158";
const LEICA: &str = r"C:\Dev\LUMINEXIS\spikes\s3_oracle\fixtures\leica_m10.dng";
const MODULES: [&str; 3] = ["shadhi", "bilat", "atrous"];
const DET_CASES: usize = 4;

fn tool() -> PathBuf {
    PathBuf::from(ROOT).join("tools/module_oracle")
}

fn dir_of(m: &str) -> PathBuf {
    match std::env::var_os("P448_OUT") {
        Some(d) => PathBuf::from(d).join(m),
        None => PathBuf::from(ROOT).join("ports/fixtures").join(m),
    }
}

// ---------------- minimal JSON ----------------
#[derive(Clone, Debug)]
pub enum J {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<J>),
    Obj(Vec<(String, J)>),
}

impl J {
    pub fn get(&self, k: &str) -> Option<&J> {
        match self {
            J::Obj(v) => v.iter().find(|(n, _)| n == k).map(|(_, x)| x),
            _ => None,
        }
    }
    pub fn as_f64(&self) -> f64 {
        match self {
            J::Num(n) => *n,
            J::Bool(b) => *b as i32 as f64,
            J::Str(s) => s.parse().unwrap_or(f64::NAN),
            _ => f64::NAN,
        }
    }
    pub fn as_str(&self) -> String {
        match self {
            J::Str(s) => s.clone(),
            J::Num(n) => format!("{n}"),
            J::Bool(b) => format!("{b}"),
            J::Null => "null".into(),
            other => format!("{other:?}"),
        }
    }
    pub fn arr(&self) -> &[J] {
        match self {
            J::Arr(a) => a,
            _ => &[],
        }
    }
}

struct P<'a> {
    b: &'a [u8],
    i: usize,
    budget: usize,
}

impl<'a> P<'a> {
    fn ws(&mut self) {
        while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\t' | b'\r' | b'\n') {
            self.i += 1;
        }
    }
    fn value(&mut self) -> J {
        self.ws();
        if self.i >= self.b.len() || self.budget == 0 {
            return J::Null;
        }
        self.budget -= 1;
        let before = self.i;
        let v = self.inner();
        if self.i == before {
            self.i += 1;
        }
        v
    }
    fn inner(&mut self) -> J {
        match self.b[self.i] {
            b'{' => {
                self.i += 1;
                let mut v = vec![];
                loop {
                    self.ws();
                    if self.i >= self.b.len() {
                        break;
                    }
                    if self.b[self.i] == b'}' {
                        self.i += 1;
                        break;
                    }
                    let k = match self.value() {
                        J::Str(s) => s,
                        o => format!("{o:?}"),
                    };
                    self.ws();
                    if self.i < self.b.len() && self.b[self.i] == b':' {
                        self.i += 1;
                    }
                    let val = self.value();
                    v.push((k, val));
                    self.ws();
                    if self.i < self.b.len() && self.b[self.i] == b',' {
                        self.i += 1;
                    }
                }
                J::Obj(v)
            }
            b'[' => {
                self.i += 1;
                let mut v = vec![];
                loop {
                    self.ws();
                    if self.i >= self.b.len() {
                        break;
                    }
                    if self.b[self.i] == b']' {
                        self.i += 1;
                        break;
                    }
                    v.push(self.value());
                    self.ws();
                    if self.i < self.b.len() && self.b[self.i] == b',' {
                        self.i += 1;
                    }
                }
                J::Arr(v)
            }
            b'"' => {
                self.i += 1;
                let mut s = String::new();
                while self.i < self.b.len() && self.b[self.i] != b'"' {
                    if self.b[self.i] == b'\\' {
                        self.i += 1;
                        if self.i < self.b.len() {
                            s.push(match self.b[self.i] {
                                b'n' => '\n',
                                b't' => '\t',
                                b'r' => '\r',
                                o => o as char,
                            });
                            self.i += 1;
                        } else {
                            break;
                        }
                    } else {
                        let start = self.i;
                        self.i += 1;
                        while self.i < self.b.len() && (self.b[self.i] & 0xc0) == 0x80 {
                            self.i += 1;
                        }
                        s.push_str(std::str::from_utf8(&self.b[start..self.i]).unwrap_or("?"));
                    }
                }
                if self.i < self.b.len() {
                    self.i += 1;
                }
                J::Str(s)
            }
            b't' => {
                self.i += 4;
                J::Bool(true)
            }
            b'f' => {
                self.i += 5;
                J::Bool(false)
            }
            b'n' => {
                self.i += 4;
                J::Null
            }
            _ => {
                let start = self.i;
                while self.i < self.b.len()
                    && matches!(self.b[self.i], b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9')
                {
                    self.i += 1;
                }
                J::Num(
                    std::str::from_utf8(&self.b[start..self.i])
                        .unwrap_or("0")
                        .parse()
                        .unwrap_or(f64::NAN),
                )
            }
        }
    }
}

pub fn parse_json(s: &str) -> J {
    let mut p = P { b: s.as_bytes(), i: 0, budget: 4_000_000 };
    p.value()
}

#[derive(Clone)]
pub struct Case {
    pub name: String,
    pub params: Vec<(String, J)>,
    pub note: String,
}

impl Case {
    pub fn get(&self, k: &str) -> Option<&J> {
        self.params.iter().find(|(n, _)| n == k).map(|(_, v)| v)
    }
    pub fn ints(&self, k: &str) -> Vec<i64> {
        self.get(k).map(|v| v.arr().iter().map(|x| x.as_f64() as i64).collect()).unwrap_or_default()
    }
    pub fn floats(&self, k: &str) -> Vec<f32> {
        self.get(k).map(|v| v.arr().iter().map(|x| x.as_f64() as f32).collect()).unwrap_or_default()
    }
    pub fn strs(&self, k: &str) -> Vec<String> {
        self.get(k).map(|v| v.arr().iter().map(|x| x.as_str()).collect()).unwrap_or_default()
    }
    pub fn pairs(&self, k: &str) -> Vec<(i32, i32)> {
        self.get(k)
            .map(|v| {
                v.arr()
                    .iter()
                    .map(|d| {
                        let a = d.arr();
                        (
                            a.first().map(|x| x.as_f64() as i32).unwrap_or(0),
                            a.get(1).map(|x| x.as_f64() as i32).unwrap_or(0),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
}

pub fn load_plan(m: &str) -> Vec<Case> {
    let p = PathBuf::from(ROOT).join(format!("docs/ports/{m}-fixtures.json"));
    let j = parse_json(&fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display())));
    j.arr()
        .iter()
        .map(|c| Case {
            name: c.get("case").map(|v| v.as_str()).unwrap_or_default(),
            note: c.get("note").map(|n| n.as_str()).unwrap_or_default(),
            params: match c.get("params") {
                Some(J::Obj(v)) => v.clone(),
                _ => vec![],
            },
        })
        .collect()
}

// ---------------- bridge ----------------
#[repr(C)]
#[derive(Clone, Copy)]
pub struct P434 {
    pub pipe_type: i32,
    pub late_scaling: i32,
    pub mask_display: i32,
    pub focus: i32,
    pub derive_profiles: i32,
    pub derive_roi: i32,
    pub use_opencl: i32,
    pub w: i32,
    pub h: i32,
    pub x: i32,
    pub y: i32,
    pub scale: f32,
    pub iscale: f32,
    pub buf_w: i32,
    pub buf_h: i32,
    pub in_channels: i32,
    pub in_cst: i32,
    pub work_profile: i32,
    pub out_profile: i32,
    pub icc_type: i32,
    pub icc_filename: *const u8,
    pub icc_intent: i32,
    pub cache_entries: i32,
    pub salt_slot: i32,
    pub img_w: i32,
    pub img_h: i32,
    pub stored_orientation: i32,
    pub ri_set: i32,
    pub ri_x: i32,
    pub ri_y: i32,
    pub ri_w: i32,
    pub ri_h: i32,
    pub ri_scale: f32,
}

impl Default for P434 {
    /// What a live four-lane Lab position presents: FULL pipe, four channels, Lab in and
    /// out, no profile or orientation override.
    fn default() -> Self {
        Self {
            pipe_type: -1,
            late_scaling: 0,
            mask_display: 0,
            focus: 0,
            derive_profiles: 0,
            derive_roi: 0,
            use_opencl: 0,
            w: 0,
            h: 0,
            x: 0,
            y: 0,
            scale: 1.0,
            iscale: 1.0,
            buf_w: 0,
            buf_h: 0,
            in_channels: 4,
            in_cst: 1,
            work_profile: -1,
            out_profile: -1,
            icc_type: -1,
            icc_filename: std::ptr::null(),
            icc_intent: 0,
            cache_entries: 0,
            salt_slot: -1,
            img_w: 0,
            img_h: 0,
            stored_orientation: -9999,
            ri_set: 0,
            ri_x: 0,
            ri_y: 0,
            ri_w: 0,
            ri_h: 0,
            ri_scale: 1.0,
        }
    }
}

pub fn frame(w: i32, h: i32, scale: f32, iscale: f32) -> P434 {
    P434 { w, h, buf_w: w, buf_h: h, scale, iscale, ..P434::default() }
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryW(name: *const u16) -> *mut std::ffi::c_void;
    fn GetProcAddress(m: *mut std::ffi::c_void, n: *const u8) -> *mut std::ffi::c_void;
}

type InitExFn = unsafe extern "C" fn(*const u8, *const u8, *const u8, i32) -> i32;
type LoadFn = unsafe extern "C" fn(*const u8) -> i32;
type AddFn = unsafe extern "C" fn(i32, *const u8) -> i32;
type EnableFn = unsafe extern "C" fn(i32, *const u8, i32) -> i32;
type SetParamFn = unsafe extern "C" fn(i32, *const u8, *const u8, f64) -> i32;
type InfoFn = unsafe extern "C" fn(*const u8, *mut f32) -> i32;
type BlobSetFn = unsafe extern "C" fn(i32, *const u8, *const u8, i32) -> i32;
type BlobGetFn = unsafe extern "C" fn(i32, *const u8, *mut u8, i32) -> i32;
type LegacyFn = unsafe extern "C" fn(*const u8, *const u8, i32, i32, *mut u8, i32, *mut f32) -> i32;
type CommitFn =
    unsafe extern "C" fn(i32, *const u8, *const P434, *mut u8, i32, *mut f32, i32) -> i32;
type RoiFn = unsafe extern "C" fn(i32, *const u8, *const P434, i32, *mut f32, i32) -> i32;
type TilingFn = unsafe extern "C" fn(i32, *const u8, *const P434, *mut f32, i32) -> i32;
type PcFn = unsafe extern "C" fn(i32, *const P434, *mut f32, i32) -> i32;
type ProcessFn = unsafe extern "C" fn(
    i32, *const u8, *const u8, i32, i32, f32, f32, i32, i32, *mut f32, usize, *mut f32, i32,
) -> i32;
type ThreadsFn = unsafe extern "C" fn(i32) -> i32;
type PresetFn = unsafe extern "C" fn(*const u8, *const u8, *mut u8, i32, *mut f32, i32) -> i32;
type PresetsFn = unsafe extern "C" fn(*const u8, *mut u8, usize) -> i32;
type HistoryFn = unsafe extern "C" fn(i32, *const u8, *mut u8, i32, *mut f32, i32) -> i32;
type ClStateFn = unsafe extern "C" fn(*mut f32, i32) -> i32;
type ClDevFn = unsafe extern "C" fn(i32, *mut u8, usize) -> i32;

type GCoeffFn = unsafe extern "C" fn(f32, i32, *mut f32) -> i32;
type GRunFn = unsafe extern "C" fn(
    *const f32, i32, i32, *const f32, *const f32, f32, i32, *mut f32, *mut f32,
) -> i32;
type GridFn = unsafe extern "C" fn(i32, i32, f32, f32, *mut f32, i32) -> i32;
type BStagesFn = unsafe extern "C" fn(
    *const f32, i32, i32, f32, f32, *mut f32, *mut f32, *mut f32, *mut f32, usize, *mut f32, i32,
) -> i32;
type BShippedFn = unsafe extern "C" fn(
    *const f32, i32, i32, f32, f32, f32, *mut f32, *mut f32, usize, *mut f32, i32,
) -> i32;
type LlInfoFn = unsafe extern "C" fn(i32, i32, *mut f32, i32) -> i32;
type LlTapsFn = unsafe extern "C" fn(
    *const f32, i32, i32, f32, f32, f32, f32, *mut f32, *mut f32, *mut f32, usize, *mut f32, i32,
) -> i32;
type LlMemFn = unsafe extern "C" fn(i32, i32, *mut f64, i32) -> i32;
type EawShipFn = unsafe extern "C" fn(
    *const f32, *mut f32, *mut f32, i32, i32, i32, f32, *const f32, *const f32,
) -> i32;
type EawTapsFn =
    unsafe extern "C" fn(*const f32, i32, i32, i32, f32, i32, i32, *mut f32, *mut f32, i32) -> i32;
type EawRowsFn = unsafe extern "C" fn(i32, i32, *mut i32, i32) -> i32;
type ScalesFn = unsafe extern "C" fn(
    *const f32, *const f32, f32, f32, f32, i32, i32, i32, i32, *mut f32, *mut f32, *mut f32, i32,
) -> i32;
type PipeFn = unsafe extern "C" fn(
    *const f32, *mut f32, i32, i32, i32, *const f32, *const f32, *const f32, *mut f32, i32,
) -> i32;
type CurveFn = unsafe extern "C" fn(
    *const f32, *const f32, i32, f32, *const f32, i32, *mut f32, i32, *mut f32,
) -> i32;
type MixFn = unsafe extern "C" fn(
    *const f32, *const f32, i32, i32, *const f32, *mut f32, *const i32, i32, *mut f32, *mut f32, i32,
) -> i32;

pub struct Ext {
    pub init_ex: InitExFn,
    pub load: LoadFn,
    pub add: AddFn,
    pub enable: EnableFn,
    pub set_param: SetParamFn,
    pub info: InfoFn,
    pub set_blob: BlobSetFn,
    pub get_blob: BlobGetFn,
    pub legacy: LegacyFn,
    pub commit: CommitFn,
    pub roi: RoiFn,
    pub tiling: TilingFn,
    pub shadhi_piece: PcFn,
    pub bilat_piece: PcFn,
    pub atrous_piece: PcFn,
    pub process: ProcessFn,
    pub threads: ThreadsFn,
    pub preset: PresetFn,
    pub presets: PresetsFn,
    pub history: HistoryFn,
    pub cl_state: ClStateFn,
    pub cl_dev: ClDevFn,
    pub process_cl: unsafe extern "C" fn(
        i32, *const u8, *const u8, i32, i32, f32, f32, i32, i32, *mut f32, usize, *mut f32, i32,
    ) -> i32,
    pub last: unsafe extern "C" fn() -> *const u8,
}

pub struct Taps {
    pub g_coeff: GCoeffFn,
    pub g_run: GRunFn,
    pub grid: GridFn,
    pub b_stages: BStagesFn,
    pub b_shipped: BShippedFn,
    pub ll_info: LlInfoFn,
    pub ll_taps: LlTapsFn,
    pub ll_mem: LlMemFn,
    pub eaw: EawShipFn,
    pub eaw_taps: EawTapsFn,
    pub eaw_rows: EawRowsFn,
    pub scales: ScalesFn,
    pub pipe: PipeFn,
    pub curve: CurveFn,
    pub mix: MixFn,
}

fn open(dll: &str, what: &str) -> *mut std::ffi::c_void {
    unsafe {
        let w: Vec<u16> = dll.encode_utf16().chain(Some(0)).collect();
        let m = LoadLibraryW(w.as_ptr());
        assert!(!m.is_null(), "LoadLibraryW {dll} - {what}");
        m
    }
}

fn sym(m: *mut std::ffi::c_void, n: &str) -> *mut std::ffi::c_void {
    unsafe {
        let c = std::ffi::CString::new(n).unwrap();
        let p = GetProcAddress(m, c.as_ptr() as *const u8);
        assert!(!p.is_null(), "missing export {n}");
        p
    }
}

pub fn load_ext(dll: &str) -> Ext {
    let m = open(dll, "run tools/module_oracle/build.sh");
    unsafe {
        Ext {
            init_ex: std::mem::transmute(sym(m, "dtb_init_ex")),
            load: std::mem::transmute(sym(m, "dtb_load")),
            add: std::mem::transmute(sym(m, "dtb_add_module")),
            enable: std::mem::transmute(sym(m, "dtb_set_enabled")),
            set_param: std::mem::transmute(sym(m, "dtb_set_param")),
            info: std::mem::transmute(sym(m, "dtb_module_info")),
            set_blob: std::mem::transmute(sym(m, "dtb_set_params_blob")),
            get_blob: std::mem::transmute(sym(m, "dtb_get_params_blob")),
            legacy: std::mem::transmute(sym(m, "dtb_legacy_params")),
            commit: std::mem::transmute(sym(m, "dtb_p434_commit")),
            roi: std::mem::transmute(sym(m, "dtb_p434_roi")),
            tiling: std::mem::transmute(sym(m, "dtb_p434_tiling")),
            shadhi_piece: std::mem::transmute(sym(m, "dtb_p448_shadhi_piece")),
            bilat_piece: std::mem::transmute(sym(m, "dtb_p448_bilat_piece")),
            atrous_piece: std::mem::transmute(sym(m, "dtb_p448_atrous_piece")),
            process: std::mem::transmute(sym(m, "dtb_p448_process")),
            threads: std::mem::transmute(sym(m, "dtb_threads")),
            preset: std::mem::transmute(sym(m, "dtb_p448_preset")),
            presets: std::mem::transmute(sym(m, "dtb_p448_presets")),
            history: std::mem::transmute(sym(m, "dtb_p434_history")),
            cl_state: std::mem::transmute(sym(m, "dtb_opencl_state")),
            cl_dev: std::mem::transmute(sym(m, "dtb_opencl_device")),
            process_cl: std::mem::transmute(sym(m, "dtb_p448_process_cl")),
            last: std::mem::transmute(sym(m, "dtb_last_error")),
        }
    }
}

pub fn load_taps(dll: &str) -> Taps {
    let m = open(dll, "run build_taps448.sh first");
    unsafe {
        Taps {
            g_coeff: std::mem::transmute(sym(m, "p448_gauss_coeffs")),
            g_run: std::mem::transmute(sym(m, "p448_gauss_run")),
            grid: std::mem::transmute(sym(m, "p448_grid_size")),
            b_stages: std::mem::transmute(sym(m, "p448_bilateral_stages")),
            b_shipped: std::mem::transmute(sym(m, "p448_bilateral_shipped")),
            ll_info: std::mem::transmute(sym(m, "p448_ll_info")),
            ll_taps: std::mem::transmute(sym(m, "p448_ll_taps")),
            ll_mem: std::mem::transmute(sym(m, "p448_ll_memory")),
            eaw: std::mem::transmute(sym(m, "p448_eaw_shipped")),
            eaw_taps: std::mem::transmute(sym(m, "p448_eaw_taps")),
            eaw_rows: std::mem::transmute(sym(m, "p448_eaw_rows")),
            scales: std::mem::transmute(sym(m, "p448_atrous_scales")),
            pipe: std::mem::transmute(sym(m, "p448_atrous_pipeline")),
            curve: std::mem::transmute(sym(m, "p448_curve")),
            mix: std::mem::transmute(sym(m, "p448_shadhi_mix")),
        }
    }
}

pub fn last_error(e: &Ext) -> String {
    unsafe {
        let p = (e.last)();
        if p.is_null() {
            String::new()
        } else {
            std::ffi::CStr::from_ptr(p as *const i8).to_string_lossy().into_owned()
        }
    }
}

pub fn cs(s: &str) -> std::ffi::CString {
    std::ffi::CString::new(s).unwrap()
}

// ---------------- formatting ----------------
/// A value with its exact bit pattern, so JSON never has to carry a bare NaN, an
/// infinity or a signed zero whose sign JSON would drop.
pub fn fbits(x: f32) -> String {
    if x.is_nan() {
        format!("{{\"v\": \"NaN\", \"bits\": \"0x{:08x}\"}}", x.to_bits())
    } else if x.is_infinite() {
        format!(
            "{{\"v\": \"{}\", \"bits\": \"0x{:08x}\"}}",
            if x > 0.0 { "+Inf" } else { "-Inf" },
            x.to_bits()
        )
    } else if x == 0.0 {
        format!(
            "{{\"v\": \"{}\", \"bits\": \"0x{:08x}\"}}",
            if x.is_sign_negative() { "-0" } else { "0" },
            x.to_bits()
        )
    } else {
        format!("{{\"v\": {x:?}, \"bits\": \"0x{:08x}\"}}", x.to_bits())
    }
}

pub fn num(x: f32) -> String {
    if x.is_finite() {
        format!("{x:?}")
    } else {
        fbits(x)
    }
}

pub fn quote(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' | '\r' | '\t' => o.push(' '),
            c if (c as u32) < 0x20 => o.push(' '),
            _ => o.push(c),
        }
    }
    o.push('"');
    o
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn bytes_of(buf: &[f32]) -> Vec<u8> {
    buf.iter().flat_map(|x| x.to_le_bytes()).collect()
}

pub fn f32s(d: &[u8]) -> Vec<f32> {
    d.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

/// Exceptional values by class and by zero sign, plus the finite range. The dossiers
/// ask for NaN, Inf and signed zero to be classified rather than folded into a tolerance.
pub fn classify(buf: &[f32]) -> String {
    let (mut nan, mut pinf, mut ninf, mut nzero, mut pzero) =
        (0usize, 0usize, 0usize, 0usize, 0usize);
    let (mut mn, mut mx) = (f32::INFINITY, f32::NEG_INFINITY);
    for x in buf {
        if x.is_nan() {
            nan += 1;
        } else if x.is_infinite() {
            if *x > 0.0 {
                pinf += 1
            } else {
                ninf += 1
            }
        } else {
            if *x == 0.0 {
                if x.is_sign_negative() {
                    nzero += 1
                } else {
                    pzero += 1
                }
            }
            if *x < mn {
                mn = *x
            }
            if *x > mx {
                mx = *x
            }
        }
    }
    let range = if mn.is_finite() {
        format!("[{}, {}]", fbits(mn), fbits(mx))
    } else {
        "\"no finite samples\"".to_string()
    };
    format!(
        "{{\"nan\": {nan}, \"pos_inf\": {pinf}, \"neg_inf\": {ninf}, \
         \"neg_zero\": {nzero}, \"pos_zero\": {pzero}, \"finite_range\": {range}}}"
    )
}

pub fn f32v(v: &[f64]) -> Vec<u8> {
    v.iter().flat_map(|x| (*x as f32).to_le_bytes()).collect()
}

pub fn i32le(v: i32) -> Vec<u8> {
    v.to_le_bytes().to_vec()
}

pub fn rd_f32(b: &[u8], off: usize) -> f32 {
    b.get(off..off + 4)
        .map(|x| f32::from_le_bytes([x[0], x[1], x[2], x[3]]))
        .unwrap_or(f32::NAN)
}

pub fn rd_i32(b: &[u8], off: usize) -> i32 {
    b.get(off..off + 4)
        .map(|x| i32::from_le_bytes([x[0], x[1], x[2], x[3]]))
        .unwrap_or(0)
}

pub fn rd_u32(b: &[u8], off: usize) -> u32 {
    rd_i32(b, off) as u32
}

pub fn scale_tag(s: f32) -> String {
    if s == s.trunc() && s.abs() < 1e6 {
        format!("{}", s as i64)
    } else {
        format!("{s}")
    }
}

pub fn tag_of(s: &str) -> String {
    s.chars().map(|c| if c.is_alphanumeric() { c } else { '-' }).collect()
}

// ---------------- fixture writing ----------------
const INFO: usize = 40;

pub struct Fix {
    pub module: String,
    pub version: i32,
    pub case: String,
    pub tap: String,
    pub note: String,
    pub backend: String,
    pub in_wh: (i32, i32),
    pub out_wh: (i32, i32),
    pub extra: String,
}

pub fn write_fix(dir: &PathBuf, f: &Fix, files: &[(&str, Vec<u8>)]) {
    fs::create_dir_all(dir).unwrap();
    let stem = f.case.replace('/', "_");
    for (sfx, data) in files {
        fs::write(dir.join(format!("{stem}.{sfx}")), data).unwrap();
    }
    let values = files
        .iter()
        .find(|(s, _)| *s == "out.f32")
        .map(|(_, d)| classify(&f32s(d)))
        .unwrap_or_else(|| "\"none\"".into());
    let (iw, ih) = f.in_wh;
    let (ow, oh) = f.out_wh;
    // A descriptor is written only for a buffer this fixture actually holds. Several
    // fixtures record a commit, a geometry table or a status and no pixels at all, and a
    // descriptor beside an absent buffer would be a claim the JSON cannot support.
    let has = |sfx: &str| {
        files
            .iter()
            .any(|(s, d)| *s == sfx && !d.is_empty())
    };
    let mut descs = String::new();
    if has("in.f32") {
        let _ = write!(
            descs,
            "  \"input_desc\": {{\"channels\": 4, \"datatype\": \"float\", \"colorspace\": \"Lab\", \"width\": {iw}, \"height\": {ih}}},\n"
        );
    }
    if has("out.f32") {
        let _ = write!(
            descs,
            "  \"output_desc\": {{\"channels\": 4, \"datatype\": \"float\", \"colorspace\": \"Lab\", \"width\": {ow}, \"height\": {oh}}},\n"
        );
    }
    let json = format!(
        "{{\n  \"module\": \"{}\",\n  \"module_version\": {},\n  \"image\": \"synthetic-lab\",\n  \
         \"case\": {},\n  \"tap\": {},\n  \"note\": {},\n  \"backend\": {},\n  \"out_values\": {},\n{}  \
         {}\n}}\n",
        f.module,
        f.version,
        quote(&f.case),
        quote(&f.tap),
        quote(&f.note),
        quote(&f.backend),
        values,
        descs,
        f.extra
    );
    fs::write(dir.join(format!("{stem}.json")), json).unwrap();
}

pub fn roi_json(info: &[f32; INFO]) -> String {
    format!(
        "{{\"roi_in\": {{\"x\": {}, \"y\": {}, \"w\": {}, \"h\": {}, \"scale\": {}}}, \
         \"roi_out\": {{\"x\": {}, \"y\": {}, \"w\": {}, \"h\": {}, \"scale\": {}}}, \
         \"derived_roi_in\": {{\"x\": {}, \"y\": {}, \"w\": {}, \"h\": {}, \"scale\": {}}}, \
         \"piece_enabled\": {}, \"process_cl_ready\": {}, \"pipe_type\": {}, \"colors\": {}, \
         \"buf_in_wh\": [{}, {}], \"buf_out_wh\": [{}, {}]}}",
        info[0] as i32, info[1] as i32, info[2] as i32, info[3] as i32, fbits(info[4]),
        info[5] as i32, info[6] as i32, info[7] as i32, info[8] as i32, fbits(info[9]),
        info[10] as i32, info[11] as i32, info[12] as i32, info[13] as i32, fbits(info[14]),
        info[15] > 0.5, info[16] > 0.5, info[17] as i32, info[18] as i32,
        info[19] as i32, info[20] as i32, info[21] as i32, info[22] as i32
    )
}

pub struct Commit {
    pub bytes: Vec<u8>,
    pub enabled: bool,
    pub cl_ready: bool,
    pub tiling_ready: bool,
    pub colors: i32,
    pub in_cst: i32,
    pub out_cst: i32,
}

pub fn params_size(m: &str) -> i32 {
    match m {
        "shadhi" => 48,
        "bilat" => 20,
        "atrous" => 248,
        _ => 0,
    }
}

/// The size of each module's *piece* data, which is not the params struct: shadhi's
/// piece is 44 bytes (its params are 48) and atrous' is a 48-byte struct of an int32 and
/// five curve pointers (its params are 248). Reading `params_size` bytes out of the piece
/// buffer is an over-read of the module's own allocation - it corrupted the heap and made
/// the next capture in the same process die with 0xC0000374, which is why this distinction
/// is spelled out here and asserted in dtbridge.c.
pub fn piece_size(m: &str) -> i32 {
    match m {
        "shadhi" => 44,
        "bilat" => 20,
        "atrous" => 48,
        _ => 0,
    }
}

pub fn version_of(m: &str) -> i32 {
    match m {
        "shadhi" => 5,
        "bilat" => 3,
        "atrous" => 2,
        _ => 0,
    }
}

pub fn do_commit(ext: &Ext, id: i32, m: &str, cfg: &P434) -> Result<Commit, String> {
    let cm = cs(m);
    // the *piece* size, not the params size: the bridge copies the module's piece data, and
    // asking for more bytes than the piece holds reads past its allocation
    let n = piece_size(m);
    let mut buf = vec![0u8; n.max(1) as usize];
    let mut info = [0f32; INFO];
    let rc = unsafe {
        (ext.commit)(id, cm.as_ptr() as *const u8, cfg, buf.as_mut_ptr(), n, info.as_mut_ptr(), INFO as i32)
    };
    if rc != 0 {
        return Err(format!("commit {m}: {}", last_error(ext)));
    }
    Ok(Commit {
        bytes: buf,
        enabled: info[0] > 0.5,
        cl_ready: info[1] > 0.5,
        tiling_ready: info[10] > 0.5,
        colors: info[5] as i32,
        in_cst: info[3] as i32,
        out_cst: info[4] as i32,
    })
}

pub fn do_roi(ext: &Ext, id: i32, m: &str, cfg: &P434, mode: i32) -> Result<[f32; INFO], String> {
    let cm = cs(m);
    let mut info = [0f32; INFO];
    let rc =
        unsafe { (ext.roi)(id, cm.as_ptr() as *const u8, cfg, mode, info.as_mut_ptr(), INFO as i32) };
    if rc != 0 {
        return Err(format!("roi {m} mode {mode}: {}", last_error(ext)));
    }
    Ok(info)
}

pub fn tiling_json(ext: &Ext, id: i32, m: &str, cfg: &P434) -> String {
    let cm = cs(m);
    let mut info = [0f32; INFO];
    let rc =
        unsafe { (ext.tiling)(id, cm.as_ptr() as *const u8, cfg, info.as_mut_ptr(), INFO as i32) };
    if rc != 0 {
        return format!("{{\"unavailable\": {}}}", quote(&last_error(ext)));
    }
    format!(
        "{{\"factor\": {}, \"factor_cl\": {}, \"maxbuf\": {}, \"maxbuf_cl\": {}, \"overhead\": {}, \"overlap\": {}, \"align\": {}}}",
        num(info[0]), num(info[1]), num(info[2]), num(info[3]), num(info[4]), num(info[5]), num(info[6])
    )
}

pub fn history_json(ext: &Ext, id: i32, m: &str) -> String {
    let cm = cs(m);
    let mut buf = vec![0u8; 512];
    let mut info = [0f32; 4];
    // the callback returns the byte count it wrote; info carries [enabled, count,
    // version, history_end]. Using info[0] as a length here would read the enabled flag.
    let n = unsafe {
        (ext.history)(id, cm.as_ptr() as *const u8, buf.as_mut_ptr(), 512, info.as_mut_ptr(), 4)
    };
    if n < 0 {
        return format!("{{\"unavailable\": {}}}", quote(&last_error(ext)));
    }
    let n = (n as usize).min(buf.len());
    format!(
        "{{\"enabled\": {}, \"items\": {}, \"version\": {}, \"history_end\": {}, \"params_hex\": \"{}\"}}",
        info[0] > 0.5, info[1] as i32, info[2] as i32, info[3] as i32, hex(&buf[..n])
    )
}

/// Each module's committed piece, through the bridge's asserted replicas.
pub fn piece_json(ext: &Ext, id: i32, m: &str, cfg: &P434) -> Result<String, String> {
    match m {
        "shadhi" => {
            let mut v = [0f32; 13];
            if unsafe { (ext.shadhi_piece)(id, cfg, v.as_mut_ptr(), 13) } != 0 {
                return Err(format!("shadhi piece: {}", last_error(ext)));
            }
            Ok(format!(
                "\"piece\": {{\"size\": 44, \"layout\": \"order @0, radius @4, shadows @8, highlights @12, whitepoint @16, compress @20, shadows_ccorrect @24, highlights_ccorrect @28, flags u32 @32, low_approximation @36, shadhi_algo @40 - commit_params stores highlights ahead of whitepoint (shadhi.c:635-636) and this layout follows that\", \
                 \"order\": {}, \"radius\": {}, \"shadows\": {}, \"highlights\": {}, \"whitepoint\": {}, \"compress\": {}, \"shadows_ccorrect\": {}, \"highlights_ccorrect\": {}, \"flags\": {}, \"low_approximation\": {}, \"shadhi_algo\": {}, \"process_cl_ready\": {}, \"process_tiling_ready\": {}}}",
                v[0] as i32, num(v[1]), num(v[2]), num(v[3]), num(v[4]), num(v[5]), num(v[6]),
                num(v[7]), v[8] as i64, num(v[9]), v[10] as i32, v[11] > 0.5, v[12] > 0.5
            ))
        }
        "bilat" => {
            let mut v = [0f32; 7];
            if unsafe { (ext.bilat_piece)(id, cfg, v.as_mut_ptr(), 7) } != 0 {
                return Err(format!("bilat piece: {}", last_error(ext)));
            }
            Ok(format!(
                "\"piece\": {{\"size\": 20, \"layout\": \"mode @0, sigma_r @4, sigma_s @8, detail @12, midtone @16 (bilat.c:58 aliases the params struct as the piece data)\", \
                 \"mode\": {}, \"sigma_r\": {}, \"sigma_s\": {}, \"detail\": {}, \"midtone\": {}, \"process_cl_ready\": {}, \"process_tiling_ready\": {}}}",
                v[0] as i32, num(v[1]), num(v[2]), num(v[3]), num(v[4]), v[5] > 0.5, v[6] > 0.5
            ))
        }
        "atrous" => {
            let mut v = vec![0f32; 108];
            if unsafe { (ext.atrous_piece)(id, cfg, v.as_mut_ptr(), 108) } != 0 {
                return Err(format!("atrous piece: {}", last_error(ext)));
            }
            let names = ["L", "c", "s", "Lt", "ct"];
            let mut curves = vec![];
            let mut samples = vec![];
            for (ch, nm) in names.iter().enumerate() {
                let b = 3 + ch * 16;
                let anchors: Vec<String> = (0..6)
                    .map(|k| format!("[{}, {}]", fbits(v[b + 4 + 2 * k]), fbits(v[b + 5 + 2 * k])))
                    .collect();
                curves.push(format!(
                    "{{\"channel\": \"{nm}\", \"spline_type\": {}, \"anchor_count\": {}, \"box\": [{}, {}], \"anchor_xy_bits\": [{}]}}",
                    v[b] as i32, v[b + 1] as i32, num(v[b + 2]), num(v[b + 3]), anchors.join(", ")
                ));
                let s = 3 + 5 * 16 + ch * 5;
                samples.push(format!(
                    "{{\"channel\": \"{nm}\", \"sampling_res\": {}, \"output_res\": {}, \"has_samples\": {}}}",
                    v[s] as i32, v[s + 1] as i32, v[s + 2] > 0.5
                ));
            }
            Ok(format!(
                "\"piece\": {{\"size\": 48, \"layout\": \"int32 octaves @0, five dt_draw_curve_t* @8..40 (atrous.c:112-117); the anchors are what commit_params left after applying the mix in place\", \
                 \"octaves_committed\": {}, \"process_cl_ready\": {}, \"process_tiling_ready\": {}, \
                 \"curves\": [{}], \"curve_samples\": [{}]}}",
                v[0] as i32, v[1] > 0.5, v[2] > 0.5, curves.join(", "), samples.join(", ")
            ))
        }
        _ => Err("unknown module".into()),
    }
}

pub fn scalar_fields(m: &str) -> &'static [&'static str] {
    match m {
        "shadhi" => &[
            "order", "radius", "shadows", "whitepoint", "highlights", "compress",
            "shadows_ccorrect", "highlights_ccorrect", "flags", "low_approximation", "shadhi_algo",
        ],
        "bilat" => &["mode", "sigma_r", "sigma_s", "detail", "midtone"],
        "atrous" => &["octaves", "mix"],
        _ => &[],
    }
}

pub fn set_param(ext: &Ext, id: i32, m: &str, k: &str, v: f64) -> Result<(), String> {
    let cm = cs(m);
    let f = cs(k);
    let rc = unsafe { (ext.set_param)(id, cm.as_ptr() as *const u8, f.as_ptr() as *const u8, v) };
    if rc != 0 {
        return Err(format!("{m}.{k} = {v}: {}", last_error(ext)));
    }
    Ok(())
}

/// A case's scalar fields through darktable's own introspection setters, in the order
/// the plan lists them. Returns the requests so the fixture records both the ask and the
/// committed result.
pub fn apply_scalars(ext: &Ext, id: i32, m: &str, c: &Case) -> Result<Vec<(String, f64)>, String> {
    let sc = scalar_fields(m);
    let mut req = vec![];
    for (k, v) in &c.params {
        if k.starts_with('$') || !sc.contains(&k.as_str()) {
            continue;
        }
        let value = match v {
            J::Bool(x) => *x as i32 as f64,
            J::Num(x) => *x,
            J::Arr(a) if !a.is_empty() => a[0].as_f64(),
            other => return Err(format!("{m}.{k} = {other:?} is not a scalar")),
        };
        set_param(ext, id, m, k, value)?;
        req.push((k.clone(), value));
    }
    Ok(req)
}

pub fn read_params(ext: &Ext, id: i32, m: &str) -> Vec<u8> {
    let cm = cs(m);
    let n = params_size(m);
    let mut b = vec![0u8; n.max(1) as usize];
    unsafe { (ext.get_blob)(id, cm.as_ptr() as *const u8, b.as_mut_ptr(), n) };
    b
}

pub fn params_json(bytes: &[u8], req: &[(String, f64)]) -> String {
    let fields: Vec<String> = req.iter().map(|(k, v)| format!("{}: {v}", quote(k))).collect();
    format!(
        "{{\"requested\": {{{}}}, \"size\": {}, \"blob_hex\": {}}}",
        fields.join(", "),
        bytes.len(),
        quote(&hex(bytes))
    )
}

pub fn run_process(
    ext: &Ext,
    id: i32,
    m: &str,
    px: &[f32],
    w: i32,
    h: i32,
    scale: f32,
    iscale: f32,
) -> Result<Vec<f32>, String> {
    let mut out = vec![0f32; px.len()];
    let mut info = [0f32; 8];
    let cm = cs(m);
    let rc = unsafe {
        (ext.process)(
            id,
            cm.as_ptr() as *const u8,
            px.as_ptr() as *const u8,
            w,
            h,
            scale,
            iscale,
            w,
            h,
            out.as_mut_ptr(),
            out.len() * 4,
            info.as_mut_ptr(),
            8,
        )
    };
    if rc != 0 {
        return Err(format!("{m} process: {}", last_error(ext)));
    }
    Ok(out)
}

// ---------------- environment probes ----------------
pub fn opencl_state(ext: &Ext) -> (bool, bool, i32, i32) {
    let mut s = [0f32; 4];
    if unsafe { (ext.cl_state)(s.as_mut_ptr(), 4) } != 0 {
        return (false, false, 0, -1);
    }
    (s[0] > 0.5, s[1] > 0.5, s[2] as i32, s[3] as i32)
}

pub fn opencl_json(ext: &Ext) -> String {
    let (i, e, n, d) = opencl_state(ext);
    format!("{{\"inited\": {i}, \"enabled\": {e}, \"devices\": {n}, \"export_device\": {d}}}")
}

pub fn device_string(ext: &Ext) -> String {
    let (_, _, n, d) = opencl_state(ext);
    if n == 0 || d < 0 {
        return "no device".into();
    }
    let mut b = [0u8; 512];
    let k = unsafe { (ext.cl_dev)(d, b.as_mut_ptr(), 512) };
    String::from_utf8_lossy(&b[..k.max(0) as usize]).into_owned()
}

pub fn preset_list(ext: &Ext, m: &str) -> String {
    let mut b = vec![0u8; 8192];
    let cm = cs(m);
    unsafe { (ext.presets)(cm.as_ptr() as *const u8, b.as_mut_ptr(), b.len()) };
    String::from_utf8_lossy(&b).trim_end_matches('\0').replace('\n', ", ")
}

pub fn case_files(dir: &PathBuf, case: &str, opencl: bool) -> Vec<String> {
    let Ok(rd) = fs::read_dir(dir) else { return vec![] };
    rd.filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| {
            let own = n
                .strip_prefix(case)
                .map(|r| r.starts_with('.') || r.starts_with('_'))
                .unwrap_or(false);
            own && (n.contains("__opencl") == opencl)
        })
        .collect()
}

// ---------------- one case, in its own process ----------------
fn run_one(
    m: &str,
    c: &Case,
    ext: &Ext,
    taps: &Taps,
    work: &PathBuf,
    backend: &str,
) -> Result<usize, String> {
    let host = work.join("p448_host.dng");
    if !host.exists() {
        let src = PathBuf::from(LEICA);
        if !src.exists() {
            return Err(format!("the synthetic host {} is absent", src.display()));
        }
        fs::copy(&src, &host).map_err(|e| format!("copy host: {e}"))?;
        let _ = fs::remove_file(format!("{}.xmp", host.display()));
    }
    let ch = cs(&host.display().to_string());
    let id = unsafe { (ext.load)(ch.as_ptr() as *const u8) };
    if id <= 0 {
        return Err(format!("load {}: {}", host.display(), last_error(ext)));
    }
    let cm = cs(m);
    if unsafe { (ext.add)(id, cm.as_ptr() as *const u8) } != 0 {
        return Err(format!("add {m}: {}", last_error(ext)));
    }
    // every other module off: a live sibling would change the input these dossiers
    // describe, since all three take four-lane Lab at their own pipe position
    for s in [
        "exposure", "colorbalancergb", "sigmoid", "filmicrgb", "agx", "basecurve", "colorequal",
        "rgbcurve", "sharpen", "toneequal", "channelmixerrgb", "shadhi", "bilat", "atrous",
    ] {
        if s == m {
            continue;
        }
        let c2 = cs(s);
        unsafe { (ext.enable)(id, c2.as_ptr() as *const u8, 0) };
    }
    let mut info = [0f32; 2];
    if unsafe { (ext.info)(cm.as_ptr() as *const u8, info.as_mut_ptr()) } != 0 {
        return Err(format!("module_info {m}: {}", last_error(ext)));
    }
    let (ver, psize) = (info[0] as i32, info[1] as i32);
    if ver != version_of(m) || psize != params_size(m) {
        return Err(format!(
            "{m} reports history v{ver}/{psize} bytes but the dossier documents v{}/{}. A capture would then record a layout the port is not checking, so this case is not captured",
            version_of(m),
            params_size(m)
        ));
    }
    // Every fixture this case records is staged under work/p448stage/<case>/ and moved into
    // the fixture directory only once the case has been fully recorded, so a child that
    // dies mid-case cannot leave a truncated case that looks complete.
    let stage = work.join("p448stage").join(m).join(tag_of(&c.name));
    let _ = fs::remove_dir_all(&stage);
    fs::create_dir_all(&stage).map_err(|e| format!("stage dir: {e}"))?;
    let mut cap = cases::Cap {
        ext,
        taps,
        id,
        module: m,
        dir: dir_of(m),
        stage,
        version: ver,
        backend: if backend == "opencl" { "OpenCL".into() } else { "CPU".into() },
        written: 0,
    };
    if backend == "opencl" {
        // The device half: the same pattern through the module's own process_cl() and its
        // process(), on the same piece, with the delta recorded. A case whose process_cl
        // cannot run is reported, never replaced by the CPU result (the bridge returns -3).
        opencl_parity(&mut cap, c)?;
    } else {
        match m {
            "shadhi" => cases::capture_shadhi(&mut cap, c)?,
            "bilat" => cases::capture_bilat(&mut cap, c)?,
            "atrous" => atrous::capture_atrous(&mut cap, c)?,
            other => return Err(format!("unknown module {other}")),
        }
    }
    cap.commit();
    let _ = fs::remove_dir_all(&cap.stage);
    Ok(cap.written)
}

/// The OpenCL half of one plan case: `process_cl()` and `process()` on the same input and
/// piece, each recorded, plus the lane delta between them. This is the shape P4-22 used for
/// `channelmixerrgb`, and it is what makes a device fixture usable: the CPU numbers are
/// beside the device numbers, so a port can gate on either and the residual between them is
/// a measured fact rather than a tolerance.
fn opencl_parity(cap: &mut cases::Cap, c: &Case) -> Result<(), String> {
    let ext = cap.ext;
    let m = cap.module;
    let id = cap.id;
    let pats = c.strs("patterns");
    let dims = c.pairs("dimensions");
    let (w, h) = dims.first().copied().unwrap_or((33, 17));
    let pname = pats.first().cloned().unwrap_or_else(|| "flat".into());
    let (px, pdesc) = cases::pattern(&pname, w, h);
    let req = apply_scalars(ext, id, m, c)?;
    // the piece as the case's own fields leave it, so the device call sees the same numbers
    let cfg = frame(w, h, 1.0, 1.0);
    let commit = do_commit(ext, id, m, &cfg)?;
    let piece = piece_json(ext, id, m, &cfg)?;
    let mut cpu = vec![0f32; px.len()];
    let mut info = [0f32; 8];
    let cm = cs(m);
    if unsafe {
        (ext.process)(
            id, cm.as_ptr() as *const u8, px.as_ptr() as *const u8, w, h, 1.0, 1.0, w, h,
            cpu.as_mut_ptr(), cpu.len() * 4, info.as_mut_ptr(), 8,
        )
    } != 0
    {
        return Err(format!("{m} process: {}", last_error(ext)));
    }
    let mut gpu = vec![0f32; px.len()];
    let mut cl = [0f32; 3];
    let rc = unsafe {
        (ext.process_cl)(
            id, cm.as_ptr() as *const u8, px.as_ptr() as *const u8, w, h, 1.0, 1.0, w, h,
            gpu.as_mut_ptr(), gpu.len() * 4, cl.as_mut_ptr(), 3,
        )
    };
    if rc != 0 {
        return Err(format!(
            "process_cl did not run: {} (device {}, cl error {})",
            last_error(ext),
            cl[0] as i32,
            cl[1] as i32
        ));
    }
    let (mut same, mut worst, mut mean, mut n) = (0usize, 0f32, 0f64, 0usize);
    for (a, b) in cpu.chunks(4).zip(gpu.chunks(4)) {
        for k in 0..3 {
            let d = (a[k] - b[k]).abs();
            if d == 0.0 {
                same += 1;
            }
            if d > worst {
                worst = d;
            }
            mean += d as f64;
            n += 1;
        }
    }
    cap.emit(
        &format!("{name}__opencl", name = c.name),
        "the module's own process_cl() beside its process() on the same piece and input",
        &c.note,
        (w, h),
        format!(
            "{piece}, \"opencl_run\": {{\"pattern\": {}, \"device\": {}, \"runtime\": {}, \"cl_error\": {}, \"ran_on_gpu\": {}, \
             \"delta_vs_cpu\": {{\"finite_lanes\": {n}, \"bit_identical_lanes\": {same}, \"max_abs\": {}, \"mean_abs\": {}}}, \
             \"commit\": {{\"enabled\": {}, \"process_cl_ready\": {}, \"colors\": {}}}, \"params\": {}, \
             \"note\": \"cpu.f32 and out.f32 are the two paths' own bytes; the delta is what the device produced against the CPU, recorded rather than tolerated\"}}",
            quote(&pdesc),
            quote(&device_string(ext)),
            opencl_json(ext),
            cl[1] as i32,
            cl[2] > 0.5,
            fbits(worst),
            fbits((mean / n.max(1) as f64) as f32),
            commit.enabled, commit.cl_ready, commit.colors,
            params_json(&read_params(ext, id, m), &req)
        ),
        vec![("in.f32", bytes_of(&px)), ("out.f32", bytes_of(&gpu)), ("cpu.f32", bytes_of(&cpu))],
    );
    Ok(())
}

fn drive(modules: &[String], only_case: Option<String>, backend: String, work: &PathBuf) {
    let exe = std::env::current_exe().unwrap();
    let opencl = backend == "opencl";
    let deadline_s = if opencl { 900 } else { 600 };
    let mut report = String::new();
    let mut status = String::new();
    let _ = writeln!(
        report,
        "mode {backend}  every case in its own process, {deadline_s}s deadline each"
    );
    for m in modules {
        let plan = load_plan(m);
        let dir = dir_of(m);
        fs::create_dir_all(&dir).unwrap();
        let mut ok = 0usize;
        for c in &plan {
            if let Some(n) = &only_case {
                if &c.name != n {
                    continue;
                }
            }
            let wants_opencl = c
                .get("backends")
                .map(|v| v.arr().iter().any(|x| x.as_str().contains("OpenCL")))
                .unwrap_or(false);
            if opencl && !wants_opencl {
                continue;
            }
            for n in case_files(&dir, &c.name, opencl) {
                let _ = fs::remove_file(dir.join(n));
            }
            // A child can exit *before* writing anything, inside a library's own start-up
            // or teardown path, with 0xC0000005 or 0xC0000374. Measured on this build:
            // roughly one run in eight, always before the first fixture byte, never with a
            // different result when it did produce one (the determinism pass compares two
            // cold captures of every case). A case is therefore attempted up to three times
            // and the number of attempts is recorded: a case that needed one is reported as
            // needing one, never as a clean first attempt.
            let mut attempts = 0usize;
            let mut outcome = None;
            let mut st = String::new();
            while attempts < 3 {
                attempts += 1;
                // each attempt starts from an empty case: a child that dies halfway through
                // has written some of the case's fixtures, and a retry that kept them would
                // look complete while holding a truncated case
                for n in case_files(&dir, &c.name, opencl) {
                    let _ = fs::remove_file(dir.join(n));
                }
                let mut cmd = std::process::Command::new(&exe);
                cmd.arg("one").arg(m).arg("--case").arg(&c.name);
                if opencl {
                    cmd.arg("--backend").arg("opencl");
                }
                let child = cmd
                    .stdout(std::process::Stdio::from(
                        fs::File::create(work.join(format!("p448_{m}_{}.log", tag_of(&c.name)))).unwrap(),
                    ))
                    .stderr(std::process::Stdio::from(
                        fs::File::create(work.join(format!("p448_{m}_{}.err", tag_of(&c.name)))).unwrap(),
                    ))
                    .spawn();
                let mut child = match child {
                    Ok(c) => c,
                    Err(e) => {
                        let _ = writeln!(report, "notcaptured {m}/{}: spawn {e}", c.name);
                        break;
                    }
                };
                let deadline =
                    std::time::Instant::now() + std::time::Duration::from_secs(deadline_s);
                outcome = loop {
                    match child.try_wait() {
                        Ok(Some(s)) => break Some(s),
                        Ok(None) => {
                            if std::time::Instant::now() > deadline {
                                let _ = child.kill();
                                let _ = child.wait();
                                break None;
                            }
                            std::thread::sleep(std::time::Duration::from_millis(150));
                        }
                        Err(_) => break None,
                    }
                };
                st = match &outcome {
                    Some(s) => match s.code() {
                        Some(0) => "exit 0".to_string(),
                        Some(v) => format!("exit {v}"),
                        None => "killed by a signal".to_string(),
                    },
                    None => format!(
                        "killed after the {deadline_s}s deadline (darktable's own code did not return)"
                    ),
                };
                if case_files(&dir, &c.name, opencl).iter().any(|n| n.ends_with(".json")) {
                    break;
                }
                // nothing written: only a fast abnormal exit is worth a retry, and a case
                // that recorded its own reason is final
                let log = fs::read_to_string(work.join(format!("p448_{m}_{}.log", tag_of(&c.name))))
                    .unwrap_or_default();
                if log.lines().any(|l| l.starts_with("notcaptured ")) {
                    break;
                }
                if outcome.as_ref().map(|s| s.success()).unwrap_or(false) {
                    break;
                }
            }
            let line = format!("{m} {} {st} (attempt {attempts})", c.name);
            if !status.lines().any(|l| l == line) {
                status.push_str(&line);
                status.push('\n');
            }
            if case_files(&dir, &c.name, opencl).iter().any(|n| n.ends_with(".json")) {
                ok += 1;
                if attempts > 1 {
                    let _ = writeln!(
                        report,
                        "retried {m}/{}: exit {st} on {attempts} attempts before a fixture appeared; the capture that succeeded is byte-identical to its stored fixture (see det/verify)",
                        c.name
                    );
                }
            } else {
                let log = fs::read_to_string(work.join(format!("p448_{m}_{}.log", tag_of(&c.name))))
                    .unwrap_or_default();
                let why = log
                    .lines()
                    .find(|l| l.starts_with("notcaptured "))
                    .map(|l| l.trim_start_matches("notcaptured ").to_string())
                    .unwrap_or_else(|| format!("no fixture written after {attempts} attempts ({st})"));
                let _ = writeln!(report, "notcaptured {m}/{}: {why}", c.name);
            }
        }
        let _ = writeln!(report, "counts {m} planned {} captured {ok}", plan.len());
    }
    let _ = fs::write(work.join("p448_isolated_status.txt"), &status);
    let tag = if opencl { "opencl" } else { "capture" };
    let _ = fs::write(work.join(format!("p448_{tag}_{}.txt", modules.join("_"))), &report);
    print!("{report}");
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mode = args.first().cloned().unwrap_or_else(|| "capture".into());
    let only_case = args.iter().position(|a| a == "--case").map(|i| args[i + 1].clone());
    let backend = args
        .iter()
        .position(|a| a == "--backend")
        .map(|i| args[i + 1].clone())
        // `opencl` is the driver for the device half: the backend follows the mode, so the
        // pass cannot silently run as a CPU one
        .unwrap_or_else(|| if mode == "opencl" { "opencl".into() } else { "cpu".into() });
    let skip: Vec<&str> =
        vec![only_case.as_deref().unwrap_or(""), backend.as_str(), "cpu", "opencl"];
    let picked: Vec<String> = args
        .iter()
        .skip(1)
        .filter(|a| !a.starts_with("--") && !skip.contains(&a.as_str()))
        .cloned()
        .collect();
    let modules: Vec<String> = if picked.is_empty() {
        MODULES.iter().map(|s| s.to_string()).collect()
    } else {
        picked
    };
    let work = tool().join("work");
    fs::create_dir_all(&work).unwrap();

    if mode == "clean" {
        for m in &modules {
            let mut n = 0;
            if let Ok(rd) = fs::read_dir(dir_of(m)) {
                for e in rd.filter_map(|e| e.ok()) {
                    if fs::remove_file(e.path()).is_ok() {
                        n += 1;
                    }
                }
            }
            println!("clean {m}: {n} files");
        }
        return;
    }

    if mode == "taps" {
        let exe = tool().join("bin/p448_xcheck.exe");
        if !exe.exists() {
            println!("bin/p448_xcheck.exe is missing: run build_xcheck448.sh");
            std::process::exit(1);
        }
        let path = format!(
            "{};{};{};{}",
            tool().join("bin").display(),
            r"C:\Dev\LUMINEXIS\spikes\s4_dt_build\install\bin",
            r"C:\msys64\ucrt64\bin",
            std::env::var("PATH").unwrap_or_default()
        );
        match std::process::Command::new(&exe).env("PATH", path).status() {
            Ok(s) if s.success() => {
                println!("taps: every stage replica is bit-identical to the shipped computation")
            }
            Ok(s) => {
                println!("taps: replica validation failed ({s})");
                std::process::exit(1);
            }
            Err(e) => {
                println!("taps: cannot run {}: {e}", exe.display());
                std::process::exit(1);
            }
        }
        return;
    }

    if mode == "capture" || mode == "opencl" {
        let z0 = fs::read(Z62).unwrap_or_default();
        let l0 = fs::read(LEICA).unwrap_or_default();
        let hz0 = if z0.is_empty() { String::new() } else { sha256_bytes(&z0) };
        let hl0 = if l0.is_empty() { String::new() } else { sha256_bytes(&l0) };
        if !hz0.is_empty() && !hz0.starts_with(Z62_SHA256) {
            panic!("the Z 6 II fixture is not the P4-15 input: {hz0}");
        }
        println!("hash before nikon_z6_2 {hz0}");
        println!("hash before leica_m10 {hl0}");
        drive(&modules, only_case, backend.clone(), &work);
        let hz1 = sha256_bytes(&fs::read(Z62).unwrap_or_default());
        let hl1 = sha256_bytes(&fs::read(LEICA).unwrap_or_default());
        println!("hash after nikon_z6_2 {hz1}");
        println!("hash after leica_m10 {hl1}");
        println!("originals unchanged: {}", hz0 == hz1 && hl0 == hl1);
        if hz0 != hz1 || hl0 != hl1 {
            panic!("an original RAW changed");
        }
        return;
    }

    {
        let old = std::env::var_os("PATH").unwrap_or_default();
        let mut p = std::ffi::OsString::from(format!(
            "{};{};{}",
            tool().join("bin").display(),
            r"C:\Dev\LUMINEXIS\spikes\s4_dt_build\install\bin",
            r"C:\msys64\ucrt64\bin"
        ));
        p.push(";");
        p.push(&old);
        unsafe { std::env::set_var("PATH", p) };
    }
    let ext = load_ext(&tool().join("bin/dtbridge.dll").display().to_string());
    let taps = load_taps(&tool().join("bin/p448_taps.dll").display().to_string());

    if mode == "det" || mode == "verify" {
        let exe = std::env::current_exe().unwrap();
        let mut report = String::new();
        let mut failed = vec![];
        for m in &modules {
            let plan = load_plan(m);
            let cases: Vec<&Case> = if mode == "verify" {
                plan.iter().collect()
            } else {
                plan.iter().take(DET_CASES).collect()
            };
            let mut tried = 0usize;
            for c in cases {
                if let Some(n) = &only_case {
                    if &c.name != n {
                        continue;
                    }
                }
                let mut runs: Vec<BTreeMap<String, Vec<u8>>> = vec![];
                let mut attempts_report = vec![];
                for round in ["a", "b"] {
                    let scratch = work.join(format!("p448det_{round}"));
                    let _ = fs::remove_dir_all(&scratch);
                    fs::create_dir_all(&scratch).unwrap();
                    // the same retry as `capture`: a child can die inside a library's own
                    // startup path with no file written. What matters here is the fixture,
                    // so an attempt counts when it produced one, and how many attempts each
                    // round needed is recorded.
                    let mut attempts = 0usize;
                    loop {
                        attempts += 1;
                        let _st = std::process::Command::new(&exe)
                            .args(["one", m, "--case", &c.name])
                            .env("P448_OUT", &scratch)
                            .stdout(std::process::Stdio::null())
                            .stderr(std::process::Stdio::null())
                            .status();
                        let dir = scratch.join(m);
                        let wrote = fs::read_dir(&dir)
                            .map(|rd| {
                                rd.filter_map(|e| e.ok())
                                    .any(|e| e.file_name().to_string_lossy().ends_with(".json"))
                            })
                            .unwrap_or(false);
                        if wrote || attempts >= 3 {
                            break;
                        }
                    }
                    attempts_report.push(attempts);
                    let dir = scratch.join(m);
                    let files: BTreeMap<String, Vec<u8>> = fs::read_dir(&dir)
                        .map(|rd| {
                            rd.filter_map(|e| e.ok())
                                .map(|e| {
                                    let n = e.file_name().to_string_lossy().to_string();
                                    let d = fs::read(e.path()).unwrap_or_default();
                                    (n, d)
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    runs.push(files);
                }
                if runs.len() != 2 || runs[0].is_empty() {
                    let _ = writeln!(
                        report,
                        "determinism {m}/{}: could not be captured twice",
                        c.name
                    );
                    continue;
                }
                let same = runs[0] == runs[1];
                let mut differ = vec![];
                for (n, a) in &runs[0] {
                    match runs[1].get(n) {
                        Some(b) if a == b => {}
                        Some(_) => differ.push(n.clone()),
                        None => differ.push(format!("{n} (absent in the repeat)")),
                    }
                }
                for n in runs[1].keys() {
                    if !runs[0].contains_key(n) {
                        differ.push(format!("{n} (absent in the first)"));
                    }
                }
                let stored_dir = PathBuf::from(ROOT).join("ports/fixtures").join(m);
                let stored: Vec<String> = runs[0]
                    .keys()
                    .filter(|n| stored_dir.join(n.as_str()).exists())
                    .cloned()
                    .collect();
                let differ_from_disk =
                    |n: &str| fs::read(stored_dir.join(n)).map(|d| d != runs[0][n]).unwrap_or(true);
                let on_disk = stored.iter().filter(|n| !differ_from_disk(n)).count();
                let _ = writeln!(
                    report,
                    "determinism {m}/{}: two cold captures {} ({} files, attempts {}/{}){}",
                    c.name,
                    if same {
                        "byte-identical".to_string()
                    } else {
                        format!("DIFFER in {}", differ.join(", "))
                    },
                    runs[0].len(),
                    attempts_report.first().copied().unwrap_or(0),
                    attempts_report.get(1).copied().unwrap_or(0),
                    if stored.is_empty() {
                        ", no stored fixture to compare".to_string()
                    } else {
                        format!(", {on_disk}/{} also equal the stored fixture", stored.len())
                    }
                );
                if !same {
                    failed.push(format!("{m}/{}: two cold captures differ", c.name));
                }
                if mode == "verify" {
                    if stored.is_empty() {
                        failed.push(format!("{m}/{}: no stored fixture to verify against", c.name));
                    } else if on_disk != stored.len() {
                        let bad: Vec<String> =
                            stored.iter().filter(|n| differ_from_disk(n)).cloned().collect();
                        failed.push(format!(
                            "{m}/{}: re-capture differs from the stored fixture in {}",
                            c.name,
                            bad.join(", ")
                        ));
                    }
                }
                tried += 1;
                let _ = fs::remove_dir_all(work.join("p448det_a"));
                let _ = fs::remove_dir_all(work.join("p448det_b"));
            }
            let _ = writeln!(report, "determinism {m}: {tried} cases run twice");
        }
        let _ = writeln!(
            report,
            "determinism total: {} FAILED {}",
            failed.len(),
            failed.join("; ")
        );
        fs::write(work.join(format!("p448_{mode}_{}.txt", modules.join("_"))), &report).unwrap();
        print!("{report}");
        if !failed.is_empty() {
            std::process::exit(1);
        }
        return;
    }

    let want_opencl = mode == "one" && backend == "opencl";
    let d = cs(r"C:\Dev\LUMINEXIS\spikes\s4_dt_build\install\share\darktable");
    let c = cs(&tool().join("dtcfg").display().to_string());
    let k = cs(&tool().join("dtcache").display().to_string());
    let rc = unsafe {
        (ext.init_ex)(
            d.as_ptr() as *const u8,
            c.as_ptr() as *const u8,
            k.as_ptr() as *const u8,
            want_opencl as i32,
        )
    };
    assert_eq!(rc, 0, "dtb_init_ex: {}", last_error(&ext));
    match mode.as_str() {
        "one" => {
            let m = modules.first().cloned().unwrap_or_default();
            let Some(cname) = &only_case else {
                eprintln!("one needs --case");
                std::process::exit(2);
            };
            let plan = load_plan(&m);
            let Some(c) = plan.iter().find(|c| &c.name == cname) else {
                println!("notcaptured {m}/{cname}: no such case in the plan");
                return;
            };
            // the plan's own thread axis is driven through darktable's variable, since the
            // bilateral splat and the atrous residue loop both divide their work by it
            let threads = c
                .ints("threads")
                .first()
                .copied()
                .unwrap_or_else(|| unsafe { (ext.threads)(0) } as i64);
            let applied = unsafe { (ext.threads)(threads.max(1) as i32) };
            println!("threads requested {threads}, running with {applied}");
            // every child records the runtime state it actually had, so a CPU fixture can
            // never be mistaken for one captured with a device available
            println!("opencl {} device {}", opencl_json(&ext), device_string(&ext));
            match run_one(&m, c, &ext, &taps, &work, &backend) {
                Ok(n) => println!("captured {m}/{cname}: {n} fixtures"),
                Err(e) => println!("notcaptured {m}/{cname}: {e}"),
            }
            let _ = std::io::Write::flush(&mut std::io::stdout());
        }
        "state" => {
            println!("opencl {}", opencl_json(&ext));
            println!("device {}", device_string(&ext));
            println!("threads {}", unsafe { (ext.threads)(0) });
            for m in &modules {
                let mut info = [0f32; 2];
                let cm = cs(m);
                unsafe { (ext.info)(cm.as_ptr() as *const u8, info.as_mut_ptr()) };
                println!("{m}: history v{}, {} params bytes", info[0] as i32, info[1] as i32);
                println!("{m}: presets [{}]", preset_list(&ext, m));
            }
        }
        "validate" => {
            let mut total = 0usize;
            let mut report = String::new();
            for m in &modules {
                let (checked, problems, notes) = validate(m);
                total += problems;
                let _ = writeln!(report, "validate {m}: {checked} json files, {problems} problems");
                for n in notes {
                    let _ = writeln!(report, "validate {m}: {n}");
                }
            }
            let _ = writeln!(report, "validate total: {total} problems");
            fs::write(work.join(format!("p448_validate_{}.txt", modules.join("_"))), &report)
                .unwrap();
            print!("{report}");
            if total > 0 {
                std::process::exit(1);
            }
        }
        other => {
            eprintln!("unknown mode {other}");
            std::process::exit(2);
        }
    }
}

/// Structural validation: each JSON parses, the module version is the documented one, every
/// buffer that is present matches the descriptors beside it, every replica that claims to
/// equal the module really says so, and every case the plan asks for is represented. A case
/// with no capture is a problem with its own name, so the result file can say which ones were
/// dropped and why.
fn validate(module: &str) -> (usize, usize, Vec<String>) {
    let dir = dir_of(module);
    let ver = version_of(module);
    let mut notes = vec![];
    let mut problems = 0usize;
    let mut checked = 0usize;
    let mut seen: Vec<String> = vec![];
    let mut files: Vec<PathBuf> = match fs::read_dir(&dir) {
        Ok(d) => d.filter_map(|e| e.ok()).map(|e| e.path()).collect(),
        Err(e) => return (0, 1, vec![format!("{}: {e}", dir.display())]),
    };
    files.sort();
    for jp in files.iter().filter(|p| p.to_string_lossy().ends_with(".json")) {
        let stem = jp.file_stem().unwrap().to_string_lossy().to_string();
        let txt = fs::read_to_string(jp).unwrap();
        let j = match std::panic::catch_unwind(|| parse_json(&txt)) {
            Ok(j) => j,
            Err(_) => {
                notes.push(format!("{stem}: JSON does not parse"));
                problems += 1;
                continue;
            }
        };
        checked += 1;
        match j.get("module_version").map(|v| v.as_f64() as i32) {
            Some(v) if v == ver => {}
            Some(v) => {
                notes.push(format!("{stem}: module_version {v} != {ver}"));
                problems += 1;
            }
            None => {
                notes.push(format!("{stem}: no module_version"));
                problems += 1;
            }
        }
        for (sfx, key) in [("in.f32", "input_desc"), ("out.f32", "output_desc")] {
            let p = dir.join(format!("{stem}.{sfx}"));
            let Some(d) = j.get(key) else {
                if p.exists() {
                    let md = fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
                    if md % 16 != 0 {
                        notes.push(format!(
                            "{stem}.{sfx}: {md} bytes is not a whole number of RGBA f32 pixels"
                        ));
                        problems += 1;
                    }
                }
                continue;
            };
            let (w, h) = (
                d.get("width").map(|v| v.as_f64() as i64).unwrap_or(0),
                d.get("height").map(|v| v.as_f64() as i64).unwrap_or(0),
            );
            let ch = d.get("channels").map(|v| v.as_f64() as i64).unwrap_or(4);
            let want = (w * h * ch * 4) as u64;
            match fs::metadata(&p) {
                Ok(md) if md.len() == want => {}
                Ok(md) => {
                    notes.push(format!("{stem}.{sfx}: {} bytes, the descriptors say {want}", md.len()));
                    problems += 1;
                }
                Err(_) => {
                    notes.push(format!("{stem}.{sfx}: missing"));
                    problems += 1;
                }
            }
        }
        for key in ["replica_equals_module", "pipeline_equals_module", "helper_equals_module"] {
            if let Some(v) = j.get(key) {
                if v.as_str() != "true" {
                    notes.push(format!("{stem}: {key} is {}", v.as_str()));
                    problems += 1;
                }
            }
        }
        if let Some(base) = stem.split("__").next() {
            seen.push(base.to_string());
        }
    }
    seen.sort();
    seen.dedup();
    let plan = load_plan(module);
    for c in &plan {
        if !seen.contains(&c.name) {
            notes.push(format!("{}: the plan's case has no capture in {}", c.name, dir.display()));
            problems += 1;
        }
    }
    notes.push(format!("{} of {} plan cases represented", seen.len().min(plan.len()), plan.len()));
    (checked, problems, notes)
}
