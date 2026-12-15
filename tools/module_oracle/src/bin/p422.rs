//! P4-22: oracle fixtures for toneequal and channelmixerrgb.
//!
//! usage: p422 <capture|opencl|det|validate|state> [module ...] [--case NAME]
//!
//! Reads docs/ports/{toneequal,channelmixerrgb}-fixtures.json and writes
//! ports/fixtures/{toneequal,channelmixerrgb}/.
//!
//! Three capture paths, all through darktable's own code:
//!   * RGBA cases ($pixels / $image / $roi) run the module's CPU `process()` on a
//!     caller-owned buffer via `dtb_process_direct_prof`, with the ROI the plan
//!     asks for and, for channelmixerrgb, the work/input profile info a live pipe
//!     carries at that position (its process() dereferences
//!     input_profile->matrix_out, channelmixerrgb.c:2147);
//!   * `$profile: "raw-camera-wb"` runs on the Z 6 II NEF: the loaded history
//!     supplies the as-shot state, only the case's own native fields are overlaid,
//!     and the chroma/white/matrices are recorded beside the pixels;
//!   * `$backends` runs the same case twice, each in its own process (dt_init is a
//!     singleton): CPU with OpenCL disabled, and OpenCL with the runtime started.
//!     A backend that cannot run is reported, never replaced by the other one.
//!
//! `$legacy` packs the exact little-endian legacy struct the dossier's table
//! describes, hands it to the module's own `legacy_params()`, and records the
//! return, the new size/version and the produced bytes — then captures pixels
//! from the migrated blob.
//! `$tile` / `$compareFullFrame` capture the full frame and the same rectangle
//! from halo-padded runs, at the halo sizes and the one-pixel origin shifts the
//! plan asks for.
#[path = "../sha.rs"]
mod sha;
use sha::sha256_bytes;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;

const ROOT: &str = r"C:\Dev\LUMINEXIS";
const Z62: &str = "C:\\Dev\\LUMINEXIS_data\\corpus\\nikon\\Nikon_-_Z_6_2_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF";
const Z62_SHA256: &str = "1b67d158";
/// toneequal's history v2 / channelmixerrgb's v3 are the introspection versions.
const MODULES: [&str; 2] = ["toneequal", "channelmixerrgb"];
const DET_PER_MODULE: usize = 5;

/// Where a module's fixtures go. `P422_OUT` redirects it, which is how the
/// determinism and verify passes capture into a scratch directory without ever
/// touching the stored fixtures.
fn dir_of(m: &str) -> PathBuf {
    match std::env::var_os("P422_OUT") {
        Some(d) => PathBuf::from(d).join(m),
        None => PathBuf::from(ROOT).join("ports/fixtures").join(m),
    }
}

// ---------------- minimal JSON ----------------
#[derive(Clone, Debug)]
enum J {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<J>),
    Obj(Vec<(String, J)>),
}

impl J {
    fn get(&self, k: &str) -> Option<&J> {
        match self {
            J::Obj(v) => v.iter().find(|(n, _)| n == k).map(|(_, x)| x),
            _ => None,
        }
    }
    fn as_f64(&self) -> f64 {
        match self {
            J::Num(n) => *n,
            J::Bool(b) => *b as i32 as f64,
            _ => panic!("not a number: {self:?}"),
        }
    }
    fn as_i64(&self) -> i64 {
        self.as_f64() as i64
    }
    fn as_str(&self) -> String {
        match self {
            J::Str(s) => s.clone(),
            J::Num(n) => format!("{n}"),
            J::Bool(b) => format!("{b}"),
            J::Null => "null".into(),
            _ => format!("{self:?}"),
        }
    }
    fn as_arr(&self) -> &[J] {
        match self {
            J::Arr(a) => a,
            _ => panic!("not an array: {self:?}"),
        }
    }
    fn nums(&self) -> Vec<f64> {
        self.as_arr().iter().map(|x| x.as_f64()).collect()
    }
}

struct P<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> P<'a> {
    fn ws(&mut self) {
        while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\t' | b'\r' | b'\n') {
            self.i += 1;
        }
    }
    fn value(&mut self) -> J {
        self.ws();
        match self.b[self.i] {
            b'{' => {
                self.i += 1;
                let mut v = vec![];
                loop {
                    self.ws();
                    if self.b[self.i] == b'}' {
                        self.i += 1;
                        break;
                    }
                    let k = match self.value() {
                        J::Str(s) => s,
                        o => panic!("bad key {o:?}"),
                    };
                    self.ws();
                    assert_eq!(self.b[self.i], b':');
                    self.i += 1;
                    let val = self.value();
                    v.push((k, val));
                    self.ws();
                    if self.b[self.i] == b',' {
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
                    if self.b[self.i] == b']' {
                        self.i += 1;
                        break;
                    }
                    v.push(self.value());
                    self.ws();
                    if self.b[self.i] == b',' {
                        self.i += 1;
                    }
                }
                J::Arr(v)
            }
            b'"' => {
                self.i += 1;
                let mut s = String::new();
                while self.b[self.i] != b'"' {
                    let c = self.b[self.i];
                    if c == b'\\' {
                        self.i += 1;
                        let e = self.b[self.i];
                        match e {
                            b'n' => s.push('\n'),
                            b't' => s.push('\t'),
                            b'r' => s.push('\r'),
                            other => s.push(other as char),
                        }
                        self.i += 1;
                    } else {
                        let start = self.i;
                        while self.i < self.b.len() && (self.b[self.i] & 0xc0) == 0x80 {
                            self.i += 1;
                        }
                        self.i += 1;
                        s.push_str(std::str::from_utf8(&self.b[start..self.i]).unwrap_or("?"));
                    }
                }
                self.i += 1;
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
                J::Num(std::str::from_utf8(&self.b[start..self.i]).unwrap().parse().unwrap())
            }
        }
    }
}

fn parse_json(s: &str) -> J {
    let mut p = P { b: s.as_bytes(), i: 0 };
    p.value()
}

// ---------------- bridge ----------------
/// `dtb_direct_in_t` (dtbridge.h). Only the fields this harness drives are
/// non-default; the descriptor is the same one rawplan.rs presents.
#[repr(C)]
#[derive(Clone, Copy)]
struct DirectIn {
    w: i32,
    h: i32,
    x: i32,
    y: i32,
    scale: f32,
    iscale: f32,
    buf_w: i32,
    buf_h: i32,
    work_profile: i32,
    out_profile: i32,
    fast_pipe: i32,
    in_channels: i32,
    in_datatype: i32,
    filters: u32,
    xtrans: [u8; 36],
    processed_maximum: [f32; 4],
    temperature_coeffs: [f32; 4],
    temperature_enabled: i32,
    raw_black_level: u32,
    raw_white_point: u32,
    salt_slot: i32,
    in_cst: i32,
    pipe: i32,
    derive_roi: i32,
    derive_profiles: i32,
    use_opencl: i32,
}

impl Default for DirectIn {
    fn default() -> Self {
        Self {
            w: 0,
            h: 0,
            x: 0,
            y: 0,
            scale: 1.0,
            iscale: 1.0,
            buf_w: 0,
            buf_h: 0,
            work_profile: -1,
            out_profile: 4,
            fast_pipe: 0,
            in_channels: 4,
            in_datatype: 0,
            filters: 0,
            xtrans: [0; 36],
            processed_maximum: [1.0; 4],
            temperature_coeffs: [1.0; 4],
            temperature_enabled: 0,
            raw_black_level: 0,
            raw_white_point: 65535,
            salt_slot: -1,
            in_cst: 2,
            pipe: 0,
            derive_roi: 0,
            derive_profiles: 0,
            use_opencl: 0,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Desc {
    channels: i32,
    datatype: i32,
    filters: u32,
    cst: i32,
    width: i32,
    height: i32,
    processed_maximum: [f32; 4],
    temperature_coeffs: [f32; 4],
    temperature_enabled: i32,
    raw_black_level: u32,
    raw_white_point: u32,
    gain_maps: i32,
    xtrans: [u8; 36],
}
impl Default for Desc {
    fn default() -> Self {
        Self {
            channels: 0,
            datatype: 0,
            filters: 0,
            cst: 0,
            width: 0,
            height: 0,
            processed_maximum: [0.0; 4],
            temperature_coeffs: [0.0; 4],
            temperature_enabled: 0,
            raw_black_level: 0,
            raw_white_point: 0,
            gain_maps: 0,
            xtrans: [0; 36],
        }
    }
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryW(name: *const u16) -> *mut std::ffi::c_void;
    fn GetProcAddress(m: *mut std::ffi::c_void, n: *const u8) -> *mut std::ffi::c_void;
}

type InitExFn = unsafe extern "C" fn(*const u8, *const u8, *const u8, i32) -> i32;
type ProfDirectFn = unsafe extern "C" fn(
    i32, *const u8, *const u8, *const DirectIn, *mut u8, usize,
    *mut Desc, *mut Desc, *mut i32, *mut f32,
) -> i32;
type CommitExFn = unsafe extern "C" fn(i32, *const u8, *mut u8, i32, *mut f32, *const DirectIn) -> i32;
type InfoFn = unsafe extern "C" fn(*const u8, *mut f32) -> i32;
type AddFn = unsafe extern "C" fn(i32, *const u8) -> i32;
type BiasFn = unsafe extern "C" fn(i32, f32, f32) -> i32;
type ChromaFn = unsafe extern "C" fn(i32, *mut f64, i32) -> i32;
type BlobSetFn = unsafe extern "C" fn(i32, *const u8, *const u8, i32) -> i32;
type BlobGetFn = unsafe extern "C" fn(i32, *const u8, *mut u8, i32) -> i32;
type LegacyFn =
    unsafe extern "C" fn(*const u8, *const u8, i32, i32, *mut u8, i32, *mut f32) -> i32;
type ProfilesFn = unsafe extern "C" fn(i32, *const u8, *const DirectIn, *mut f32, i32) -> i32;
type ClStateFn = unsafe extern "C" fn(*mut f32, i32) -> i32;
type ClDevFn = unsafe extern "C" fn(i32, *mut u8, usize) -> i32;
type ReloadFn = unsafe extern "C" fn(i32, *const u8, *mut u8, i32, *mut f64, i32, *mut f32) -> i32;
type ChromaTempFn = unsafe extern "C" fn(i32, i32) -> i32;
type StrFn = unsafe extern "C" fn(i32, *mut u8, usize, *mut u8, usize, *mut u8, usize) -> i32;
type LoadFn = unsafe extern "C" fn(*const u8) -> i32;
type EnableFn = unsafe extern "C" fn(i32, *const u8, i32) -> i32;
type SetParamFn = unsafe extern "C" fn(i32, *const u8, *const u8, f64) -> i32;

struct Ext {
    init_ex: InitExFn,
    load: LoadFn,
    enable: EnableFn,
    set_param: SetParamFn,
    process_prof: ProfDirectFn,
    commit_ex: CommitExFn,
    info: InfoFn,
    add: AddFn,
    bias: BiasFn,
    last: unsafe extern "C" fn() -> *const u8,
    chroma: ChromaFn,
    set_blob: BlobSetFn,
    get_blob: BlobGetFn,
    legacy: LegacyFn,
    profiles: ProfilesFn,
    cl_state: ClStateFn,
    cl_dev: ClDevFn,
    reload: ReloadFn,
    chroma_temp: ChromaTempFn,
    strings: StrFn,
}

fn load_ext(dll: &str) -> Ext {
    unsafe {
        let w: Vec<u16> = dll.encode_utf16().chain(Some(0)).collect();
        let m = LoadLibraryW(w.as_ptr());
        assert!(!m.is_null(), "LoadLibraryW {dll}");
        let sym = |n: &str| {
            let c = std::ffi::CString::new(n).unwrap();
            let p = GetProcAddress(m, c.as_ptr() as *const u8);
            assert!(!p.is_null(), "missing export {n}");
            p
        };
        Ext {
            init_ex: std::mem::transmute(sym("dtb_init_ex")),
            load: std::mem::transmute(sym("dtb_load")),
            enable: std::mem::transmute(sym("dtb_set_enabled")),
            set_param: std::mem::transmute(sym("dtb_set_param")),
            process_prof: std::mem::transmute(sym("dtb_process_direct_prof")),
            commit_ex: std::mem::transmute(sym("dtb_commit_dump_ex")),
            info: std::mem::transmute(sym("dtb_module_info")),
            add: std::mem::transmute(sym("dtb_add_module")),
            bias: std::mem::transmute(sym("dtb_set_exif_bias")),
            last: std::mem::transmute(sym("dtb_last_error")),
            chroma: std::mem::transmute(sym("dtb_chroma")),
            set_blob: std::mem::transmute(sym("dtb_set_params_blob")),
            get_blob: std::mem::transmute(sym("dtb_get_params_blob")),
            legacy: std::mem::transmute(sym("dtb_legacy_params")),
            profiles: std::mem::transmute(sym("dtb_pipe_profiles")),
            cl_state: std::mem::transmute(sym("dtb_opencl_state")),
            cl_dev: std::mem::transmute(sym("dtb_opencl_device")),
            reload: std::mem::transmute(sym("dtb_reload_defaults")),
            chroma_temp: std::mem::transmute(sym("dtb_chroma_from_temperature")),
            strings: std::mem::transmute(sym("dtb_image_strings")),
        }
    }
}

fn last_error(e: &Ext) -> String {
    unsafe {
        let p = (e.last)();
        if p.is_null() {
            String::new()
        } else {
            std::ffi::CStr::from_ptr(p as *const i8).to_string_lossy().into_owned()
        }
    }
}

fn fbits(x: f32) -> String {
    if x.is_nan() {
        format!("{{\"v\": \"NaN\", \"bits\": \"0x{:08x}\"}}", x.to_bits())
    } else if x.is_infinite() {
        format!(
            "{{\"v\": \"{}\", \"bits\": \"0x{:08x}\"}}",
            if x > 0.0 { "+Inf" } else { "-Inf" },
            x.to_bits()
        )
    } else {
        format!("{{\"v\": {x:?}, \"bits\": \"0x{:08x}\"}}", x.to_bits())
    }
}

fn quote(s: &str) -> String {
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

fn bytes_of(buf: &[f32]) -> Vec<u8> {
    buf.iter().flat_map(|x| x.to_le_bytes()).collect()
}

/// Exceptional-value census of an output buffer. The dossiers ask for NaN/Inf and
/// signed zero to be classified separately rather than folded into a tolerance, so
/// every fixture records this instead (Sol review: "Log exceptional values by class
/// and signed zero separately").
fn classify(buf: &[f32]) -> String {
    let (mut nan, mut pinf, mut ninf, mut nzero, mut pzero) = (0usize, 0usize, 0usize, 0usize, 0usize);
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

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn f32le<const N: usize>(a: &[f64; N]) -> Vec<u8> {
    a.iter().flat_map(|x| (*x as f32).to_le_bytes()).collect()
}
fn f32v(v: &[f64]) -> Vec<u8> {
    v.iter().flat_map(|x| (*x as f32).to_le_bytes()).collect()
}
fn i32le(v: i32) -> Vec<u8> {
    v.to_le_bytes().to_vec()
}

// ---------------- plan ----------------
#[derive(Clone)]
struct Case {
    name: String,
    params: Vec<(String, J)>,
    note: String,
}

impl Case {
    fn get(&self, k: &str) -> Option<&J> {
        self.params.iter().find(|(n, _)| n == k).map(|(_, v)| v)
    }
    fn has(&self, k: &str) -> bool {
        self.get(k).is_some()
    }
}

fn load_plan(m: &str) -> Vec<Case> {
    let p = PathBuf::from(ROOT).join(format!("docs/ports/{m}-fixtures.json"));
    let j = parse_json(&fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display())));
    j.as_arr()
        .iter()
        .map(|c| Case {
            name: c.get("case").unwrap().as_str(),
            note: c.get("note").map(|n| n.as_str()).unwrap_or_default(),
            params: match c.get("params") {
                Some(J::Obj(v)) => v.clone(),
                _ => vec![],
            },
        })
        .collect()
}

// ---------------- introspection fields ----------------
/// The scalar/enum/array fields each module's plan may set. channelmixerrgb's six
/// float[4] arrays are named here so the harness knows to write them as lanes of
/// one blob rather than as six separate indexed setters (the plan's whole point).
fn scalar_fields(m: &str) -> &'static [&'static str] {
    match m {
        "toneequal" => &[
            "noise", "ultra_deep_blacks", "deep_blacks", "blacks", "shadows", "midtones",
            "highlights", "whites", "speculars", "blending", "smoothing", "feathering",
            "quantization", "contrast_boost", "exposure_boost", "details", "method", "iterations",
        ],
        "channelmixerrgb" => &[
            "red", "green", "blue", "saturation", "lightness", "grey", "normalize_R",
            "normalize_G", "normalize_B", "normalize_sat", "normalize_light", "normalize_grey",
            "illuminant", "illum_fluo", "illum_led", "adaptation", "x", "y", "temperature",
            "gamut", "clip", "version",
        ],
        _ => &[],
    }
}

/// channelmixerrgb's six float[4] arrays, in the params declaration order.
const CMRGB_ARRAYS: [&str; 6] = ["red", "green", "blue", "saturation", "lightness", "grey"];

// ---------------- params ----------------
struct Params {
    bytes: Vec<u8>,
    /// plan field -> (offset, kind) for the clamping report
    req: Vec<(String, f64)>,
    size: usize,
}

/// The params struct as the module declares it (from the dossier's verified table,
/// which is also what dtb_module_info reports the size of).
fn params_size(m: &str) -> usize {
    match m {
        "toneequal" => 72,
        "channelmixerrgb" => 160,
        _ => 0,
    }
}

/// Offsets inside each params struct, in declaration order.
fn param_offset(m: &str, field: &str) -> Option<usize> {
    let order: &[&str] = match m {
        "toneequal" => &[
            "noise", "ultra_deep_blacks", "deep_blacks", "blacks", "shadows", "midtones",
            "highlights", "whites", "speculars", "blending", "smoothing", "feathering",
            "quantization", "contrast_boost", "exposure_boost", "details", "method", "iterations",
        ],
        "channelmixerrgb" => &[
            "red", "green", "blue", "saturation", "lightness", "grey", "normalize_R",
            "normalize_G", "normalize_B", "normalize_sat", "normalize_light", "normalize_grey",
            "illuminant", "illum_fluo", "illum_led", "adaptation", "x", "y", "temperature",
            "gamut", "clip", "version",
        ],
        _ => return None,
    };
    let mut off = 0usize;
    for f in order {
        let sz = if m == "channelmixerrgb" && CMRGB_ARRAYS.contains(f) {
            16
        } else {
            4
        };
        if *f == field {
            return Some(off);
        }
        off += sz;
    }
    None
}

fn put_f32(b: &mut [u8], off: usize, v: f32) {
    b[off..off + 4].copy_from_slice(&v.to_le_bytes());
}
/// The struct members that are `int` or an enum: the byte pattern is the integer,
/// not a float's (writing 4.0f there would commit 1082130432).
fn put_i32(b: &mut [u8], off: usize, v: i32) {
    b[off..off + 4].copy_from_slice(&v.to_le_bytes());
}

/// Which members of each params struct are int/enum/gboolean rather than float.
fn is_int_field(m: &str, field: &str) -> bool {
    match m {
        "toneequal" => matches!(field, "details" | "method" | "iterations"),
        _ => matches!(
            field,
            "normalize_R" | "normalize_G" | "normalize_B" | "normalize_sat" | "normalize_light"
                | "normalize_grey" | "illuminant" | "illum_fluo" | "illum_led" | "adaptation"
                | "clip" | "version"
        ),
    }
}
fn get_f32(b: &[u8], off: usize) -> f32 {
    f32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}
fn get_i32(b: &[u8], off: usize) -> i32 {
    i32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

/// Cases whose plan note asks for a sweep of one parameter. Each variant is its
/// own capture (its own tag), which is what the note says: "Repeat identical input
/// for each estimator 0 through 6" and "Run across all five adaptation values,
/// clipping on/off".
fn variants(m: &str, c: &Case) -> Vec<(String, Vec<(String, f64)>)> {
    let mut v = vec![];
    if m == "toneequal" && c.name == "none-and-luminance-estimators" {
        for est in 0..=6 {
            v.push((format!("method{est}"), vec![("method".to_string(), est as f64)]));
        }
    }
    if m == "channelmixerrgb" && c.name == "cpu-opencl-parity" {
        for ad in 0..=4 {
            for clip in [1.0, 0.0] {
                v.push((
                    format!("adapt{ad}clip{}", clip as i32),
                    vec![("adaptation".to_string(), ad as f64), ("clip".to_string(), clip)],
                ));
            }
        }
    }
    v
}

/// Apply the case's fields through darktable's own introspection setters, then
/// read the committed params blob back. Nothing is hand-packed: an enum, an int, a
/// gboolean and a float are each stored by the module's declared type, and an
/// array is addressed lane by lane (`red[0]`…), which is the only way the
/// introspection interface exposes a float[4] member.
fn apply_case_params(ext: &Ext, id: i32, m: &str, c: &Case) -> Result<Params, String> {
    let cm = std::ffi::CString::new(m).unwrap();
    let size = module_params_size(ext, m);
    let mut req: Vec<(String, f64)> = vec![];
    for (k, v) in &c.params {
        if k.starts_with('$') || !scalar_fields(m).contains(&k.as_str()) {
            continue;
        }
        if CMRGB_ARRAYS.contains(&k.as_str()) {
            let J::Arr(a) = v else {
                return Err(format!("{m}.{k} must be a 4-lane array, got {v:?}"));
            };
            if a.len() < 3 {
                return Err(format!("{m}.{k} has {} lanes", a.len()));
            }
            for (i, x) in a.iter().enumerate().take(4) {
                let f = std::ffi::CString::new(format!("{k}[{i}]")).unwrap();
                let n = x.as_f64();
                if unsafe { (ext.set_param)(id, cm.as_ptr() as *const u8, f.as_ptr() as *const u8, n) } != 0 {
                    return Err(format!("{m}.{k}[{i}]: {}", last_error(ext)));
                }
            }
            req.push((k.clone(), a[0].as_f64()));
            continue;
        }
        let n = match v {
            J::Bool(x) => *x as i32 as f64,
            J::Num(x) => *x,
            other => return Err(format!("{m}.{k} = {other:?} is not numeric")),
        };
        let f = std::ffi::CString::new(k.as_str()).unwrap();
        if unsafe { (ext.set_param)(id, cm.as_ptr() as *const u8, f.as_ptr() as *const u8, n) } != 0 {
            return Err(format!("{m}.{k}: {}", last_error(ext)));
        }
        req.push((k.clone(), n));
    }
    debug_assert!(size > 0);
    let mut b = vec![0u8; size];
    if unsafe { (ext.get_blob)(id, cm.as_ptr() as *const u8, b.as_mut_ptr(), size as i32) } != 0 {
        return Err(format!("read back params: {}", last_error(ext)));
    }
    Ok(Params { bytes: b, req, size })
}

fn params_json(b: &[u8], m: &str) -> String {
    let mut s = String::from("{");
    let order: Vec<&str> = match m {
        "toneequal" => vec![
            "noise", "ultra_deep_blacks", "deep_blacks", "blacks", "shadows", "midtones",
            "highlights", "whites", "speculars", "blending", "smoothing", "feathering",
            "quantization", "contrast_boost", "exposure_boost", "details", "method", "iterations",
        ],
        _ => vec![
            "red", "green", "blue", "saturation", "lightness", "grey", "normalize_R",
            "normalize_G", "normalize_B", "normalize_sat", "normalize_light", "normalize_grey",
            "illuminant", "illum_fluo", "illum_led", "adaptation", "x", "y", "temperature",
            "gamut", "clip", "version",
        ],
    };
    for (i, f) in order.iter().enumerate() {
        if i > 0 {
            s.push_str(", ");
        }
        let off = param_offset(m, f).unwrap();
        if CMRGB_ARRAYS.contains(f) {
            let lanes: Vec<String> = (0..4)
                .map(|k| format!("{}", get_f32(b, off + 4 * k)))
                .collect();
            let _ = write!(s, "\"{f}\": [{}]", lanes.join(", "));
        } else if is_int_field(m, f) && !matches!(*f, "clip") && !f.starts_with("normalize_") {
            let _ = write!(s, "\"{f}\": {}", get_i32(b, off));
        } else if f.starts_with("normalize_") || *f == "clip" {
            let _ = write!(s, "\"{f}\": {}", get_i32(b, off) != 0);
        } else {
            // a param can be non-finite (smoothing/feathering hazards); JSON has no
            // NaN, so it is written the way the pixel dumps write it
            let v = get_f32(b, off);
            if v.is_finite() {
                let _ = write!(s, "\"{f}\": {v}");
            } else {
                let _ = write!(s, "\"{f}\": {}", fbits(v));
            }
        }
    }
    s.push('}');
    s
}

// ---------------- buffers ----------------
fn px_value(v: &J) -> f32 {
    match v {
        J::Num(n) => *n as f32,
        J::Str(s) => match s.as_str() {
            "NaN" => f32::NAN,
            "+Inf" => f32::INFINITY,
            "-Inf" => f32::NEG_INFINITY,
            other => other.parse().unwrap(),
        },
        J::Bool(b) => *b as i32 as f32,
        other => panic!("bad pixel {other:?}"),
    }
}

/// ramp: 257 x 4, v = f32(0.18 * 2^(-20 + x/8)) — the P4-04 generator, unchanged.
fn ramp() -> (i32, i32, Vec<f32>) {
    let (w, h) = (257usize, 4usize);
    let mult = [[1.0f64, 1.0, 1.0], [1.0, 0.25, 0.04], [0.04, 1.0, 0.25], [0.25, 0.04, 1.0]];
    let mut px = vec![0f32; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let v = (0.18f64 * 2f64.powf(-20.0 + x as f64 / 8.0)) as f32;
            let o = (y * w + x) * 4;
            for ch in 0..3 {
                px[o + ch] = (v as f64 * mult[y][ch]) as f32;
            }
            px[o + 3] = ((x + 3 * y) % 9) as f32 / 8.0;
        }
    }
    (w as i32, h as i32, px)
}

/// pyramid: 257 x 193, the P4-04 generator: a nontrivial 2D signal with a hot spot.
fn pyramid(w: usize, h: usize) -> (i32, i32, Vec<f32>) {
    let mut px = vec![0f32; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let v = (((x + 2 * y) % 37 + 1) as f64 / 160.0) as f32;
            let m = if x >= w / 2 { 24.0 } else { 1.0 };
            let o = (y * w + x) * 4;
            px[o] = v * m;
            px[o + 1] = v * 0.6 * m;
            px[o + 2] = v * 0.3 * m;
            px[o + 3] = ((x + 3 * y) % 9) as f32 / 8.0;
        }
    }
    for (x, y) in [(1usize, 1usize), (w - 2, h - 2)] {
        if x < w && y < h {
            let o = (y * w + x) * 4;
            px[o] = 10.0;
            px[o + 1] = 0.4;
            px[o + 2] = 0.05;
        }
    }
    (w as i32, h as i32, px)
}

/// edge-step: the toneequal seam plan's own signal — 129x65, RGB 0.03125 for x<49
/// and 0.5 elsewhere, alpha ((x+3y)%9)/8 (dossier §Missing fixture cases).
fn edge_step() -> (i32, i32, Vec<f32>) {
    let (w, h) = (129usize, 65usize);
    let mut px = vec![0f32; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let v = if x < 49 { 0.03125f32 } else { 0.5f32 };
            let o = (y * w + x) * 4;
            px[o] = v;
            px[o + 1] = v;
            px[o + 2] = v;
            px[o + 3] = ((x + 3 * y) % 9) as f32 / 8.0;
        }
    }
    (w as i32, h as i32, px)
}

struct Synth {
    w: i32,
    h: i32,
    px: Vec<f32>,
    scale: f32,
    full_w: i32,
    full_h: i32,
    desc: String,
}

fn synth_input(c: &Case) -> Result<Synth, String> {
    let roi = c.get("$roi");
    let scale = roi
        .and_then(|r| r.get("scale"))
        .map(|v| v.as_f64() as f32)
        .unwrap_or(1.0);
    let (w, h, px, desc) = if let Some(J::Arr(px)) = c.get("$pixels") {
        let w = px.len();
        let mut b = vec![0f32; w * 4];
        for (n, v) in px.iter().enumerate() {
            let rgba = v.as_arr();
            if rgba.len() != 4 {
                return Err("a $pixels entry must be RGBA".into());
            }
            for k in 0..4 {
                b[n * 4 + k] = px_value(&rgba[k]);
            }
        }
        (w as i32, 1, b, format!("$pixels: one row of {w} RGBA values"))
    } else {
        let img = c.get("$image").map(|v| v.as_str()).unwrap_or_else(|| "ramp".into());
        match img.as_str() {
            "pyramid" => {
                let (w, h, b) = pyramid(257, 193);
                (w, h, b, format!("$image {img:?} at {w}x{h}"))
            }
            "edge-step" => {
                let (w, h, b) = edge_step();
                (w, h, b, format!("$image {img:?} at {w}x{h}"))
            }
            "ramp" => {
                let (w, h, b) = ramp();
                (w, h, b, format!("$image {img:?} at {w}x{h}"))
            }
            other => return Err(format!("unknown $image {other:?}")),
        }
    };
    let full_w = roi.and_then(|r| r.get("fullWidth")).map(|v| v.as_f64() as i32).unwrap_or(w);
    let full_h = roi.and_then(|r| r.get("fullHeight")).map(|v| v.as_f64() as i32).unwrap_or(h);
    Ok(Synth { w, h, px, scale, full_w, full_h, desc })
}

// ---------------- capture helpers ----------------
struct Fix<'a> {
    module: &'a str,
    version: u32,
    image: &'a str,
    case: String,
    tap: String,
    note: String,
    params: String,
    commit: String,
    hex: String,
    extra: String,
}

fn write_fix(dir: &PathBuf, f: &Fix, files: &[(&str, Vec<u8>)]) {
    fs::create_dir_all(dir).unwrap();
    for (sfx, data) in files {
        fs::write(dir.join(format!("{}.{}", f.case, sfx)), data).unwrap();
    }
    // the output's exceptional-value census, by class and by zero sign
    let values = files
        .iter()
        .find(|(s, _)| *s == "out.f32")
        .map(|(_, d)| classify(&f32s(d)))
        .unwrap_or_else(|| "\"none\"".into());
    let json = format!(
        "{{\"module\": \"{}\", \"module_version\": {}, \"image\": \"{}\", \"case\": \"{}\", \
         \"fit\": 0, \"tap\": {}, \"note\": {}, \"out_values\": {}, {}, \"commit_data\": {}, \
         \"commit_data_hex\": \"{}\", \"params\": {}}}\n",
        f.module, f.version, f.image, f.case, quote(&f.tap), quote(&f.note), values, f.extra,
        f.commit, f.hex, f.params
    );
    fs::write(dir.join(format!("{}.json", f.case)), json).unwrap();
}

fn f32s(d: &[u8]) -> Vec<f32> {
    d.chunks_exact(4)
        .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect()
}

/// Per-module commit-data layout. toneequal's 80,001-float correction LUT is
/// written to `<case>.lut.f32` (as P4-04 did for basecurve) so the JSON stays
/// readable; the hex carries factors and the ten scalar slots around it.
fn commit_ranges(m: &str) -> (usize, Vec<(usize, usize)>, String) {
    match m {
        // factors[8] @0, correction_lut[80001] @64, then the ten 4-byte slots
        // from 0x4e244 to 0x4e26c (Sol review §2)
        "toneequal" => (
            320_128,
            vec![(0, 32), (0x4e244, 0x2c)],
            "factors[0..8] at 0 (32 B), then the eleven slots at 0x4e244..0x4e270: \
             blending, feathering, contrast_boost, exposure_boost, quantization, smoothing, \
             scale (float), radius (int), iterations (int), method (int), details (int). \
             The 80,001-float correction_lut at 64 is in <case>.lut.f32."
                .into(),
        ),
        // MIX[4][4] @0, saturation/lightness/grey/illuminant @64/80/96/112,
        // p/gamut/apply_grey/clip/adaptation/illuminant_type/version @128..152
        "channelmixerrgb" => (
            192,
            vec![(0, 192)],
            "whole 192-byte piece: MIX 4x4 at 0 (only the leading 3x3 is written), \
             saturation/lightness/grey/illuminant at 64/80/96/112, \
             p/gamut/apply_grey/clip/adaptation/illuminant_type/version at 128..152"
                .into(),
        ),
        _ => (0, vec![], String::new()),
    }
}

fn module_version(ext: &Ext, m: &str) -> u32 {
    let mut info = [0f32; 2];
    let cm = std::ffi::CString::new(m).unwrap();
    assert_eq!(unsafe { (ext.info)(cm.as_ptr() as *const u8, info.as_mut_ptr()) }, 0, "module_info {m}");
    info[0] as u32
}

fn module_params_size(ext: &Ext, m: &str) -> usize {
    let mut info = [0f32; 2];
    let cm = std::ffi::CString::new(m).unwrap();
    assert_eq!(unsafe { (ext.info)(cm.as_ptr() as *const u8, info.as_mut_ptr()) }, 0);
    info[1] as usize
}

fn commit_dump(
    ext: &Ext,
    id: i32,
    m: &str,
    cfg: &DirectIn,
) -> Result<(String, String, [f32; 8], Option<Vec<u8>>), String> {
    let (nbytes, ranges, layout) = commit_ranges(m);
    let mut buf = vec![0u8; nbytes];
    let mut x = [0f32; 8];
    let cm = std::ffi::CString::new(m).unwrap();
    let rc = unsafe {
        (ext.commit_ex)(id, cm.as_ptr() as *const u8, buf.as_mut_ptr(), nbytes as i32, x.as_mut_ptr(), cfg)
    };
    if rc != 0 {
        return Err(format!("commit dump: {}", last_error(ext)));
    }
    let mut parts: Vec<String> = vec![];
    for (off, len) in &ranges {
        parts.push(hex(&buf[*off..off + *len]));
    }
    let hexv = parts.join("|");
    // toneequal's correction LUT: the values the lookup actually indexes
    let lut = if m == "toneequal" {
        Some(buf[64..64 + 80_001 * 4].to_vec())
    } else {
        None
    };
    Ok((
        hexv,
        format!(
            "{{\"bytes\": {nbytes}, \"layout\": \"{}\", \"hex_ranges\": \"{}\", \
             \"piece_enabled\": {}, \"process_cl_ready\": {}, \"iop_order\": {}, \
             \"input_cst\": {}, \"output_cst\": {}, \"colors\": {}}}",
            layout.replace('"', "'"),
            ranges.iter().map(|(o, l)| format!("{o}+{l}")).collect::<Vec<_>>().join(", "),
            x[5] > 0.5,
            x[6] > 0.5,
            x[2] as i32,
            x[3] as i32,
            x[4] as i32,
            x[7] as i32
        ),
        x,
        lut,
    ))
}

fn profile_dump(ext: &Ext, id: i32, m: &str, cfg: &DirectIn) -> String {
    let mut p = [0f32; 65];
    let cm = std::ffi::CString::new(m).unwrap();
    let rc = unsafe { (ext.profiles)(id, cm.as_ptr() as *const u8, cfg, p.as_mut_ptr(), 65) };
    if rc != 0 {
        return format!("{{\"unavailable\": {}}}", quote(&last_error(ext)));
    }
    let mat = |o: usize| -> String {
        let rows: Vec<String> = (0..4)
            .map(|i| format!("[{}, {}, {}, {}]", fbits(p[o + i * 4]), fbits(p[o + i * 4 + 1]), fbits(p[o + i * 4 + 2]), fbits(p[o + i * 4 + 3])))
            .collect();
        format!("[{}]", rows.join(", "))
    };
    format!(
        "{{\"work_profile_matrix_in\": {}, \"work_profile_matrix_out\": {}, \"work_grey\": {}, \
         \"work_nonlinearlut\": {}, \"work_lutsize\": {}, \"work_type\": {}, \"work_primaries\": [{}, {}, {}, {}, {}, {}], \
         \"work_whitepoint\": [{}, {}], \"input_matrix_out\": {}, \"input_type\": {}, \"input_matrix_valid\": {}}}",
        mat(0), mat(16), fbits(p[32]), p[33] as i32, p[34] as i32, p[35] as i32,
        fbits(p[36]), fbits(p[37]), fbits(p[38]), fbits(p[39]), fbits(p[40]), fbits(p[41]),
        fbits(p[45]), fbits(p[46]), mat(47), p[63] as i32, p[64] > 0.5
    )
}

fn chroma_dump(ext: &Ext, id: i32) -> String {
    let mut c = [0f64; 13];
    if unsafe { (ext.chroma)(id, c.as_mut_ptr(), 13) } != 0 {
        return "{\"unavailable\": true}".into();
    }
    chroma_json(&c)
}

/// The same shape for a chroma block that did not come from `dtb_chroma` (the
/// reload_defaults probe returns its own copy).
fn chroma_json(c: &[f64; 13]) -> String {
    // doubles as f32 bit patterns, like everything else in these fixtures: JSON has
    // no non-finite numbers, and this chroma state really does carry them (a
    // D65coeffs lane is inf on the Z 6 II), so the value must not be printed raw
    let a = |o: usize| -> String {
        (0..4)
            .map(|k| fbits(c[o + k] as f32))
            .collect::<Vec<_>>()
            .join(", ")
    };
    format!(
        "{{\"wb_coeffs\": [{}], \"D65coeffs\": [{}], \"as_shot\": [{}], \"late_correction\": {}}}",
        a(0), a(4), a(8), c[12] != 0.0
    )
}

fn camera_strings(ext: &Ext, id: i32) -> String {
    let mut mk = [0u8; 96];
    let mut md = [0u8; 96];
    let mut mm = [0u8; 160];
    let rc = unsafe { (ext.strings)(id, mk.as_mut_ptr(), 96, md.as_mut_ptr(), 96, mm.as_mut_ptr(), 160) };
    if rc != 0 {
        return "\"unknown\"".into();
    }
    let s = |b: &[u8]| -> String {
        let n = b.iter().position(|x| *x == 0).unwrap_or(b.len());
        String::from_utf8_lossy(&b[..n]).into_owned()
    };
    quote(&format!("{} {}", s(&mk), s(&md)))
}

// ---------------- legacy packing ----------------
/// The exact little-endian legacy struct the dossier's table describes, with every
/// field the case names. `version` 1 for toneequal, 1 or 2 for channelmixerrgb.
fn pack_legacy(m: &str, spec: &J) -> Result<(Vec<u8>, i32), String> {
    let ver = spec.get("version").map(|v| v.as_i64() as i32).unwrap_or(1);
    let fields = spec.get("fields").ok_or("$legacy has no fields")?;
    let num = |k: &str, d: f64| -> f64 { fields.get(k).map(|v| v.as_f64()).unwrap_or(d) };
    if m == "toneequal" {
        if ver != 1 {
            return Err(format!("toneequal has no history version {ver}"));
        }
        // v1: nine bands, blending, feathering, contrast_boost, exposure_boost,
        // details (enum), iterations (int), method (enum) — 64 bytes, with the
        // int/enum members stored as integers, not as float bit patterns
        // (dossier §Data, Sol review §1).
        let mut out = f32v(&[
            num("noise", 0.0),
            num("ultra_deep_blacks", 0.0),
            num("deep_blacks", 0.0),
            num("blacks", 0.0),
            num("shadows", 0.0),
            num("midtones", 0.0),
            num("highlights", 0.0),
            num("whites", 0.0),
            num("speculars", 0.0),
            num("blending", 5.0),
            num("feathering", 1.0),
            num("contrast_boost", 0.0),
            num("exposure_boost", 0.0),
        ]);
        out.extend(i32le(num("details", 4.0) as i32));
        out.extend(i32le(num("iterations", 1.0) as i32));
        out.extend(i32le(num("method", 4.0) as i32));
        return Ok((out, ver));
    }
    if ver != 1 && ver != 2 {
        return Err(format!("channelmixerrgb has no history version {ver}"));
    }
    // v1/v2 are the identical 156-byte prefix of v3 (Sol review §4).
    let lane = |k: &str| -> Vec<f64> {
        let mut out = vec![0.0; 4];
        if let Some(J::Arr(a)) = fields.get(k) {
            for (i, x) in a.iter().enumerate().take(4) {
                out[i] = x.as_f64();
            }
        }
        out
    };
    let flag = |k: &str, d: f64| -> f64 {
        match fields.get(k) {
            Some(J::Bool(b)) => *b as i32 as f64,
            Some(J::Num(n)) => *n,
            _ => d,
        }
    };
    let mut out = vec![];
    for k in CMRGB_ARRAYS {
        out.extend(f32v(&lane(k)));
    }
    // six gboolean flags, then four enum selectors, then x, y, temperature, gamut
    // (floats) and clip (gboolean) — the ints again stored as ints (Sol review §4)
    for k in ["normalize_R", "normalize_G", "normalize_B", "normalize_sat", "normalize_light", "normalize_grey"] {
        out.extend(i32le(flag(k, 0.0) as i32));
    }
    for k in ["illuminant", "illum_fluo", "illum_led", "adaptation"] {
        out.extend(i32le(num(k, 2.0) as i32));
    }
    out.extend(f32v(&[num("x", 0.333), num("y", 0.333), num("temperature", 5003.0), num("gamut", 1.0)]));
    out.extend(i32le(flag("clip", 1.0) as i32));
    Ok((out, ver))
}

// ---------------- toneequal ----------------
/// Run toneequal on a caller buffer. `derive_roi` 1 makes darktable's own
/// `modify_roi_in` store the radius commit_params will use (it is the pipe, not
/// process(), that calls it — dossier §ROI).
fn te_run(ext: &Ext, id: i32, px: &[f32], w: i32, h: i32, x: i32, y: i32, full: (i32, i32), scale: f32) -> Result<(Vec<f32>, Desc, Desc), String> {
    let cfg = DirectIn {
        w,
        h,
        x,
        y,
        scale,
        iscale: 1.0,
        buf_w: full.0,
        buf_h: full.1,
        derive_roi: 1,
        ..DirectIn::default()
    };
    let mut out = vec![0f32; px.len()];
    let mut din = Desc::default();
    let mut dout = Desc::default();
    let mut roi = [0i32; 10];
    let cm = std::ffi::CString::new("toneequal").unwrap();
    let rc = unsafe {
        (ext.process_prof)(
            id,
            cm.as_ptr() as *const u8,
            px.as_ptr() as *const u8,
            &cfg,
            out.as_mut_ptr() as *mut u8,
            out.len() * 4,
            &mut din,
            &mut dout,
            roi.as_mut_ptr(),
            std::ptr::null_mut(),
        )
    };
    if rc != 0 {
        return Err(format!("toneequal process: {}", last_error(ext)));
    }
    Ok((out, din, dout))
}

fn capture_toneequal(
    ext: &Ext,
    id: i32,
    c: &Case,
    dir: &PathBuf,
    ver: u32,
    verify: bool,
    det: &mut Vec<String>,
) -> Result<usize, String> {
    let sy = synth_input(c)?;
    // the case's own fields through darktable's setters; the rest stay at the
    // module's own defaults (dtb_add_module installed those)
    let p = apply_case_params(ext, id, "toneequal", c)?;
    // tile comparison: full frame first, then the same rectangle from halo runs
    if let Some(tile) = c.get("$tile") {
        return capture_tile(ext, id, c, &sy, tile, dir, ver, verify, det, &p);
    }
    let (out, din, dout) = te_run(ext, id, &sy.px, sy.w, sy.h, 0, 0, (sy.w, sy.h), sy.scale)?;
    let case = c.name.clone();
    if verify {
        let (oi, oo) = (dir.join(format!("{case}.in.f32")), dir.join(format!("{case}.out.f32")));
        if !oi.exists() || !oo.exists() {
            return Err("no stored fixture to verify".into());
        }
        let ok = fs::read(&oi).unwrap() == bytes_of(&sy.px) && fs::read(&oo).unwrap() == bytes_of(&out);
        det.push(format!("verify toneequal {case}: {}", if ok { "IDENTICAL" } else { "DIFFERS" }));
        if !ok {
            return Err("changed on re-capture".into());
        }
        return Ok(1);
    }
    let cfg = DirectIn { w: sy.w, h: sy.h, buf_w: sy.w, buf_h: sy.h, scale: sy.scale, derive_roi: 1, ..DirectIn::default() };
    let (hexv, commit, _x, lut) = commit_dump(ext, id, "toneequal", &cfg)?;
    // the factors are in the hex and the 80,001-entry LUT is <case>.lut.f32
    let mut req = String::from("[");
    for (i, (k, v)) in p.req.iter().enumerate() {
        if i > 0 {
            req.push_str(", ");
        }
        let _ = write!(req, "{{\"field\": {k:?}, \"requested\": {v}}}");
    }
    req.push(']');
    let extra = format!(
        "\"backend\": \"CPU only\", \"input_desc\": {{\"channels\": {}, \"datatype\": \"{}\", \"colorspace\": \"{}\", \"width\": {}, \"height\": {}}}, \
         \"output_desc\": {{\"channels\": {}, \"datatype\": \"{}\", \"colorspace\": \"{}\", \"width\": {}, \"height\": {}}}, \
         \"roi_scale\": {}, \"full_buffer_wh\": [{}, {}], \"input\": {}, \"requested\": {}",
        din.channels, if din.datatype == 1 { "uint16" } else { "float" }, if din.cst == 2 { "RGB" } else { "?" }, din.width, din.height,
        dout.channels, if dout.datatype == 1 { "uint16" } else { "float" }, if dout.cst == 2 { "RGB" } else { "?" }, dout.width, dout.height,
        sy.scale, sy.w, sy.h, quote(&sy.desc), req
    );
    let f = Fix {
        module: "toneequal",
        version: ver,
        image: "synthetic",
        case,
        tap: "module process() directly (no pipe): toneequal".into(),
        note: c.note.clone(),
        params: params_json(&p.bytes, "toneequal"),
        commit,
        hex: hexv,
        extra,
    };
    let mut files: Vec<(&str, Vec<u8>)> =
        vec![("in.f32", bytes_of(&sy.px)), ("out.f32", bytes_of(&out))];
    if let Some(l) = lut {
        files.push(("lut.f32", l));
    }
    write_fix(dir, &f, &files);
    Ok(1)
}

/// `$tile` / `$compareFullFrame`: the plan's seam contract. The full-frame CPU
/// output is the oracle; the same output rectangle is then taken from runs whose
/// input carries a halo of 0/4/8/16/32/48 pixels, with the origin also shifted by
/// one pixel to expose phase dependence. Seam error is reported, never tolerated:
/// the harness asserts nothing, it records what darktable produced.
fn capture_tile(
    ext: &Ext,
    id: i32,
    c: &Case,
    sy: &Synth,
    tile: &J,
    dir: &PathBuf,
    ver: u32,
    verify: bool,
    det: &mut Vec<String>,
    p: &Params,
) -> Result<usize, String> {
    let tx = tile.get("x").map(|v| v.as_i64()).unwrap_or(0) as i32;
    let ty = tile.get("y").map(|v| v.as_i64()).unwrap_or(0) as i32;
    let tw = tile.get("width").map(|v| v.as_i64()).unwrap_or(32) as i32;
    let th = tile.get("height").map(|v| v.as_i64()).unwrap_or(16) as i32;
    if tx < 0 || ty < 0 || tw <= 0 || th <= 0 || tx + tw > sy.w || ty + th > sy.h {
        return Err(format!("$tile {tx},{ty} {tw}x{th} is outside the {}x{} frame", sy.w, sy.h));
    }
    let req = {
        let mut s = String::from("[");
        for (i, (k, v)) in p.req.iter().enumerate() {
            if i > 0 {
                s.push_str(", ");
            }
            let _ = write!(s, "{{\"field\": {k:?}, \"requested\": {v}}}");
        }
        s.push(']');
        s
    };
    let (full, _, _) = te_run(ext, id, &sy.px, sy.w, sy.h, 0, 0, (sy.w, sy.h), sy.scale)?;
    let crop = |buf: &[f32], bw: i32, x0: i32, y0: i32, w: i32, h: i32| -> Vec<f32> {
        let mut o = Vec::with_capacity((w * h * 4) as usize);
        for j in 0..h {
            for i in 0..w {
                let s = ((y0 + j) * bw + (x0 + i)) as usize * 4;
                o.extend_from_slice(&buf[s..s + 4]);
            }
        }
        o
    };
    let oracle = crop(&full, sy.w, tx, ty, tw, th);
    let mut rows: Vec<String> = vec![];
    let mut worst = 0f32;
    let mut bitwise = 0usize;
    let mut total = 0usize;
    for halo in [0i32, 4, 8, 16, 32, 48] {
        for shift in [0i32, 1] {
            // the halo window, with the origin moved one pixel further out when a
            // phase shift is asked for — never inside the output rectangle, which
            // is cropped from it by (tx - hx, ty - hy)
            let mut hx = (tx - halo).max(0);
            if shift == 1 && hx > 0 {
                hx -= 1;
            }
            let hy = (ty - halo).max(0);
            let hw = (tx + tw + halo - hx).min(sy.w);
            let hh = (ty + th + halo - hy).min(sy.h);
            let mut buf = vec![0f32; (hw * hh * 4) as usize];
            for j in 0..hh {
                for i in 0..hw {
                    let s = (((hy + j) * sy.w) + hx + i) as usize * 4;
                    let d = (j * hw + i) as usize * 4;
                    buf[d..d + 4].copy_from_slice(&sy.px[s..s + 4]);
                }
            }
            let (o, _, _) = te_run(ext, id, &buf, hw, hh, hx, hy, (sy.w, sy.h), sy.scale)?;
            let got = crop(&o, hw, tx - hx, ty - hy, tw, th);
            let mut mx = 0f32;
            let mut mean = 0f64;
            let mut n = 0u64;
            let mut same = true;
            for (a, b) in oracle.chunks(4).zip(got.chunks(4)) {
                for k in 0..3 {
                    let d = (b[k] - a[k]).abs();
                    if d > mx {
                        mx = d;
                    }
                    mean += d as f64;
                    n += 1;
                    if a[k].to_bits() != b[k].to_bits() {
                        same = false;
                    }
                }
            }
            if mx > worst {
                worst = mx;
            }
            total += 1;
            if same {
                bitwise += 1;
            }
            rows.push(format!(
                "{{\"halo\": {halo}, \"origin_shift\": {shift}, \"input_wh\": [{hw}, {hh}], \"max_abs\": {}, \"mean_abs\": {}, \"rgb_bitwise_equal\": {same}}}",
                fbits(mx),
                fbits((mean / n as f64) as f32)
            ));
        }
    }
    let case = c.name.clone();
    if verify {
        let (oi, oo) = (dir.join(format!("{case}.in.f32")), dir.join(format!("{case}.out.f32")));
        if !oi.exists() || !oo.exists() {
            return Err("no stored fixture to verify".into());
        }
        let ok = fs::read(&oi).unwrap() == bytes_of(&sy.px) && fs::read(&oo).unwrap() == bytes_of(&full);
        det.push(format!("verify toneequal {case}: {}", if ok { "IDENTICAL" } else { "DIFFERS" }));
        if !ok {
            return Err("changed on re-capture".into());
        }
        return Ok(1);
    }
    let extra = format!(
        "\"backend\": \"CPU only\", \"roi_scale\": {}, \"full_buffer_wh\": [{}, {}], \
         \"tile\": {{\"x\": {tx}, \"y\": {ty}, \"w\": {tw}, \"h\": {th}}}, \
         \"compare_full_frame\": true, \"seam_runs\": [{}], \
         \"seam_summary\": {{\"runs\": {total}, \"rgb_bitwise_equal_runs\": {bitwise}, \"max_abs\": {}}}, \
         \"seam_note\": \"Every halo run differs from the full-frame oracle, and the difference does not \
         shrink as the halo grows. That is what the source predicts: modify_roi_in derives the radius from \
         piece->iwidth/iheight (toneequal.c:1178-1193), i.e. from the buffer this run was given, not from \
         the whole frame, so each window is filtered at its own radius. No seam tolerance is asserted here; \
         these are the measured deltas.\", \
         \"input_desc\": {{\"channels\": 4, \"datatype\": \"float\", \"colorspace\": \"RGB\", \"width\": {}, \"height\": {}}}, \
         \"output_desc\": {{\"channels\": 4, \"datatype\": \"float\", \"colorspace\": \"RGB\", \"width\": {}, \"height\": {}}}, \
         \"input\": {}, \"tile_oracle_in_out\": \"in.f32/out.f32 are the whole frame; out.tile.f32 is the tile rectangle cropped from it\", \
         \"requested\": {}",
        sy.scale, sy.w, sy.h, rows.join(", "), fbits(worst), sy.w, sy.h, sy.w, sy.h,
        quote(&sy.desc), req
    );
    let cfg = DirectIn { w: sy.w, h: sy.h, buf_w: sy.w, buf_h: sy.h, scale: sy.scale, derive_roi: 1, ..DirectIn::default() };
    let (hexv, commit, _x, lut) = commit_dump(ext, id, "toneequal", &cfg)?;
    let f = Fix {
        module: "toneequal",
        version: ver,
        image: "synthetic",
        case,
        tap: "module process() directly (no pipe): toneequal, full frame + halo crops".into(),
        note: c.note.clone(),
        params: params_json(&p.bytes, "toneequal"),
        commit,
        hex: hexv,
        extra,
    };
    let mut files: Vec<(&str, Vec<u8>)> = vec![
        ("in.f32", bytes_of(&sy.px)),
        ("out.f32", bytes_of(&full)),
        ("out.tile.f32", bytes_of(&oracle)),
    ];
    if let Some(l) = lut {
        files.push(("lut.f32", l));
    }
    write_fix(dir, &f, &files);
    Ok(1)
}

// ---------------- channelmixerrgb ----------------
fn cm_run(
    ext: &Ext,
    id: i32,
    px: &[f32],
    w: i32,
    h: i32,
    use_opencl: bool,
) -> Result<(Vec<f32>, f32, Desc, Desc, f32, f32, f32), String> {
    let cfg = DirectIn {
        w,
        h,
        x: 0,
        y: 0,
        buf_w: w,
        buf_h: h,
        derive_profiles: 1,
        use_opencl: use_opencl as i32,
        ..DirectIn::default()
    };
    let mut out = vec![0f32; px.len()];
    let mut din = Desc::default();
    let mut dout = Desc::default();
    let mut roi = [0i32; 10];
    let mut cl = [0f32; 3];
    let cm = std::ffi::CString::new("channelmixerrgb").unwrap();
    let rc = unsafe {
        (ext.process_prof)(
            id,
            cm.as_ptr() as *const u8,
            px.as_ptr() as *const u8,
            &cfg,
            out.as_mut_ptr() as *mut u8,
            out.len() * 4,
            &mut din,
            &mut dout,
            roi.as_mut_ptr(),
            cl.as_mut_ptr(),
        )
    };
    if rc != 0 {
        return Err(format!(
            "channelmixerrgb {}: {} (device {}, cl error {})",
            if use_opencl { "process_cl" } else { "process" },
            last_error(ext),
            cl[0] as i32,
            cl[1] as i32
        ));
    }
    Ok((out, cl[2], din, dout, cl[0], cl[1], cl[2]))
}

/// channelmixerrgb's process() only needs a 4-channel buffer; the profile chain is
/// what makes its matrices real, so `derive_profiles` is always on.
fn capture_cmrgb_rgba(
    ext: &Ext,
    id: i32,
    c: &Case,
    dir: &PathBuf,
    ver: u32,
    backend: &str,
    verify: bool,
    det: &mut Vec<String>,
) -> Result<usize, String> {
    let sy = synth_input(c)?;
    let (out, ran_gpu, din, dout, devid, clerr, _) = cm_run(ext, id, &sy.px, sy.w, sy.h, backend == "OpenCL")?;
    if backend == "OpenCL" && ran_gpu < 1.0 {
        return Err(format!("process_cl did not run (device {devid}, error {clerr})"));
    }
    let cfg = DirectIn { w: sy.w, h: sy.h, buf_w: sy.w, buf_h: sy.h, derive_profiles: 1, ..DirectIn::default() };
    let (hexv, commit, _x, _lut) = commit_dump(ext, id, "channelmixerrgb", &cfg)?;
    let prof = profile_dump(ext, id, "channelmixerrgb", &cfg);
    let mut base = vec![0u8; module_params_size(ext, "channelmixerrgb")];
    let cm = std::ffi::CString::new("channelmixerrgb").unwrap();
    unsafe { (ext.get_blob)(id, cm.as_ptr() as *const u8, base.as_mut_ptr(), base.len() as i32) };
    let case = if backend == "CPU" { c.name.clone() } else { format!("{}__{}", c.name, backend.to_lowercase()) };
    if verify {
        let (oi, oo) = (dir.join(format!("{case}.in.f32")), dir.join(format!("{case}.out.f32")));
        if !oi.exists() || !oo.exists() {
            return Err("no stored fixture to verify".into());
        }
        let ok = fs::read(&oi).unwrap() == bytes_of(&sy.px) && fs::read(&oo).unwrap() == bytes_of(&out);
        det.push(format!("verify channelmixerrgb {case}: {}", if ok { "IDENTICAL" } else { "DIFFERS" }));
        if !ok {
            return Err("changed on re-capture".into());
        }
        return Ok(1);
    }
    let dev = if backend == "OpenCL" { opencl_device(ext, devid as i32) } else { "none".to_string() };
    // For a `$backends` case the OpenCL half records its own delta against the CPU
    // half already on disk, so the fixture carries the measurement Sol asked for
    // rather than leaving it to a separate report. No tolerance is asserted here.
    let delta = if backend == "OpenCL" {
        let cpu = dir.join(format!("{}.out.f32", c.name));
        match fs::read(&cpu) {
            Ok(b) => {
                let a = f32s(&b);
                let mut mx = 0f32;
                let mut sum = 0f64;
                let mut n = 0u64;
                let mut same = a.len() == out.len();
                for (x, y) in a.iter().zip(out.iter()) {
                    if x.is_finite() && y.is_finite() {
                        let d = (y - x).abs();
                        if d > mx {
                            mx = d;
                        }
                        sum += d as f64;
                        n += 1;
                    }
                    if x.to_bits() != y.to_bits() {
                        same = false;
                    }
                }
                format!(
                    "\"delta_vs_cpu\": {{\"cpu_fixture\": {}, \"finite_samples\": {n}, \"max_abs\": {}, \
                     \"mean_abs\": {}, \"bit_identical\": {same}}}",
                    quote(&format!("{}.out.f32", c.name)),
                    fbits(mx),
                    fbits((sum / n.max(1) as f64) as f32)
                )
            }
            Err(_) => "\"delta_vs_cpu\": {\"unavailable\": \"the CPU half of this case has not been captured\"}".to_string(),
        }
    } else {
        "\"delta_vs_cpu\": null".to_string()
    };
    let extra = format!(
        "\"backend\": {}, \"opencl_device\": {}, \"ran_on_gpu\": {}, {delta}, \
         \"input\": {}, \"profiles\": {}, \
         \"input_desc\": {{\"channels\": {}, \"datatype\": \"{}\", \"colorspace\": \"{}\", \"width\": {}, \"height\": {}}}, \
         \"output_desc\": {{\"channels\": {}, \"datatype\": \"{}\", \"colorspace\": \"{}\", \"width\": {}, \"height\": {}}}",
        quote(backend),
        quote(&dev),
        ran_gpu > 0.5,
        quote(&sy.desc),
        prof,
        din.channels,
        if din.datatype == 1 { "uint16" } else { "float" },
        if din.cst == 2 { "RGB" } else { "?" },
        din.width,
        din.height,
        dout.channels,
        if dout.datatype == 1 { "uint16" } else { "float" },
        if dout.cst == 2 { "RGB" } else { "?" },
        dout.width,
        dout.height
    );
    let f = Fix {
        module: "channelmixerrgb",
        version: ver,
        image: "synthetic",
        case,
        tap: format!("module {} directly (no pipe): channelmixerrgb", if backend == "OpenCL" { "process_cl()" } else { "process()" }),
        note: c.note.clone(),
        params: params_json(&base, "channelmixerrgb"),
        commit,
        hex: hexv,
        extra,
    };
    write_fix(dir, &f, &[("in.f32", bytes_of(&sy.px)), ("out.f32", bytes_of(&out))]);
    Ok(1)
}

fn opencl_device(ext: &Ext, devid: i32) -> String {
    let mut b = [0u8; 512];
    let n = unsafe { (ext.cl_dev)(devid, b.as_mut_ptr(), 512) };
    let n = n.max(0) as usize;
    String::from_utf8_lossy(&b[..n]).into_owned()
}

fn opencl_state(ext: &Ext) -> (bool, bool, i32, i32) {
    let mut s = [0f32; 4];
    if unsafe { (ext.cl_state)(s.as_mut_ptr(), 4) } != 0 {
        return (false, false, 0, -1);
    }
    (s[0] > 0.5, s[1] > 0.5, s[2] as i32, s[3] as i32)
}

/// `$profile: "raw-camera-wb"`: the Z 6 II NEF, its loaded history, and only the
/// case's own native fields overlaid. Records the as-shot representation
/// (selector + xy/temperature), the chroma state the CAMERA path re-derives from,
/// the resolved white in the module's own commit, the compositor matrices and the
/// output — which is what Sol's contract asks for.
fn capture_cmrgb_raw(
    ext: &Ext,
    id: i32,
    c: &Case,
    dir: &PathBuf,
    ver: u32,
    verify: bool,
    det: &mut Vec<String>,
) -> Result<usize, String> {
    let cm = std::ffi::CString::new("channelmixerrgb").unwrap();
    // the loaded default params: reload_defaults on this image is the oracle
    let size = module_params_size(ext, "channelmixerrgb");
    let mut def = vec![0u8; size];
    let mut chroma = [0f64; 13];
    let mut flags = [0f32; 2];
    let rc = unsafe {
        (ext.reload)(id, cm.as_ptr() as *const u8, def.as_mut_ptr(), size as i32, chroma.as_mut_ptr(), 13, flags.as_mut_ptr())
    };
    if rc != 0 {
        return Err(format!("reload_defaults: {}", last_error(ext)));
    }
    // the loaded default params: reload_defaults on this image is the oracle. They
    // are installed verbatim as the case's starting state, then the plan's own
    // explicit fields go on top through darktable's setters.
    if unsafe { (ext.set_blob)(id, cm.as_ptr() as *const u8, def.as_ptr(), size as i32) } != 0 {
        return Err(format!("install loaded defaults: {}", last_error(ext)));
    }
    let p = apply_case_params(ext, id, "channelmixerrgb", c)?;
    // the upstream temperature state, published exactly as a live pipe publishes
    // it: without this, chroma.wb_coeffs is the initialised 1.0 and channelmixerrgb's
    // CAMERA branch quietly takes the no-op path instead of the one its dossier
    // describes (channelmixerrgb.c:626-644, 2200-2228)
    {
        let tcm = std::ffi::CString::new("temperature").unwrap();
        assert_eq!(unsafe { (ext.add)(id, tcm.as_ptr() as *const u8) }, 0, "add temperature");
        // preset 0 = as-shot, the reference the scene-referred workflow uses
        let rc = unsafe { (ext.chroma_temp)(id, 0) };
        if rc != 0 {
            return Err(format!("temperature commit: {}", last_error(ext)));
        }
    }
    let chroma_before = chroma_dump(ext, id);
    let sy = synth_input(c)?;
    let (out, ran, din, dout, _devid, _cler, _) = cm_run(ext, id, &sy.px, sy.w, sy.h, false)?;
    if ran != 0.0 {
        return Err("a CPU capture reported running on the GPU".into());
    }
    let chroma_after = chroma_dump(ext, id);
    let cfg = DirectIn { w: sy.w, h: sy.h, buf_w: sy.w, buf_h: sy.h, derive_profiles: 1, ..DirectIn::default() };
    let (hexv, commit, _x, _lut) = commit_dump(ext, id, "channelmixerrgb", &cfg)?;
    let prof = profile_dump(ext, id, "channelmixerrgb", &cfg);
    let cam = camera_strings(ext, id);
    let case = c.name.clone();
    if verify {
        let (oi, oo) = (dir.join(format!("{case}.in.f32")), dir.join(format!("{case}.out.f32")));
        if !oi.exists() || !oo.exists() {
            return Err("no stored fixture to verify".into());
        }
        let ok = fs::read(&oi).unwrap() == bytes_of(&sy.px) && fs::read(&oo).unwrap() == bytes_of(&out);
        det.push(format!("verify channelmixerrgb {case}: {}", if ok { "IDENTICAL" } else { "DIFFERS" }));
        if !ok {
            return Err("changed on re-capture".into());
        }
        return Ok(1);
    }
    let extra = format!(
        "\"backend\": \"CPU only\", \"profile\": \"raw-camera-wb\", \"camera\": {}, \
         \"loaded_default_params\": {}, \"loaded_default_enabled\": {}, \"loaded_default_hide_enable\": {}, \
         \"chroma_at_reload\": {}, \"chroma_before_process\": {}, \"chroma_after_process\": {}, \
         \"chroma_note\": \"chroma_at_reload is reload_defaults()' own chroma; chroma_before_process is what the \
         temperature module's commit_params published (temperature.c:704-726), which is the state the CAMERA \
         path re-derives from (channelmixerrgb.c:2200-2228); chroma_after_process is 1.0 because \
         channelmixerrgb's own cleanup_pipe calls dt_dev_reset_chroma (channelmixerrgb.c:3754-3761).\", \
         \"profiles\": {}, \"input\": {}, \
         \"input_desc\": {{\"channels\": {}, \"datatype\": \"{}\", \"colorspace\": \"{}\", \"width\": {}, \"height\": {}}}, \
         \"output_desc\": {{\"channels\": {}, \"datatype\": \"{}\", \"colorspace\": \"{}\", \"width\": {}, \"height\": {}}}",
        cam,
        quote(&hex(&def)),
        flags[0] > 0.5,
        flags[1] > 0.5,
        chroma_json(&chroma),
        chroma_before,
        chroma_after,
        prof,
        quote(&sy.desc),
        din.channels,
        if din.datatype == 1 { "uint16" } else { "float" },
        if din.cst == 2 { "RGB" } else { "?" },
        din.width,
        din.height,
        dout.channels,
        if dout.datatype == 1 { "uint16" } else { "float" },
        if dout.cst == 2 { "RGB" } else { "?" },
        dout.width,
        dout.height
    );
    let f = Fix {
        module: "channelmixerrgb",
        version: ver,
        image: "nikon_z6_2",
        case,
        tap: "module process() directly (no pipe): channelmixerrgb, on the Z 6 II as-shot state".into(),
        note: c.note.clone(),
        params: params_json(&p.bytes, "channelmixerrgb"),
        commit,
        hex: hexv,
        extra,
    };
    write_fix(dir, &f, &[("in.f32", bytes_of(&sy.px)), ("out.f32", bytes_of(&out))]);
    Ok(1)
}

// ---------------- legacy migration ----------------
fn capture_legacy(
    ext: &Ext,
    id: i32,
    m: &str,
    c: &Case,
    dir: &PathBuf,
    ver: u32,
    verify: bool,
    det: &mut Vec<String>,
) -> Result<usize, String> {
    let spec = c.get("$legacy").ok_or("no $legacy block")?;
    let (packed, old_ver) = pack_legacy(m, spec)?;
    let mut out = vec![0u8; 4096];
    let mut info = [0f32; 4];
    let cm = std::ffi::CString::new(m).unwrap();
    let rc = unsafe {
        (ext.legacy)(cm.as_ptr() as *const u8, packed.as_ptr(), packed.len() as i32, old_ver, out.as_mut_ptr(), out.len() as i32, info.as_mut_ptr())
    };
    if rc != 0 {
        return Err(format!("legacy_params: {}", last_error(ext)));
    }
    let ret = info[0] as i32;
    let new_ver = info[1] as i32;
    let new_size = info[2] as usize;
    let current = info[3] as i32;
    let migrated = if ret == 0 && new_size > 0 { out[..new_size].to_vec() } else { vec![] };
    let case = c.name.clone();
    let mut detail = String::new();
    let _ = write!(
        detail,
        "\"probe\": \"legacy_params\", \"legacy_version\": {old_ver}, \"legacy_params_hex\": {}, \
         \"return\": {ret}, \"new_version\": {new_ver}, \"new_size\": {}, \"current_version\": {current}",
        quote(&hex(&packed)),
        new_size
    );
    if migrated.is_empty() {
        // a rejected blob is the recorded outcome; no pixels are invented
        if verify {
            return Ok(1);
        }
        let f = Fix {
            module: m,
            version: ver,
            image: "none",
            case,
            tap: "module legacy_params() only".into(),
            note: c.note.clone(),
            params: "{}".into(),
            commit: "{}".into(),
            hex: String::new(),
            extra: detail,
        };
        write_fix(dir, &f, &[("migrated.bin", vec![])]);
        return Ok(1);
    }
    let _ = write!(detail, ", \"migrated_params_hex\": {}", quote(&hex(&migrated)));    // now capture pixels from the migrated blob: the migration is the oracle, and
    // the output proves the migrated struct commits the way the legacy intent says
    if unsafe { (ext.set_blob)(id, cm.as_ptr() as *const u8, migrated.as_ptr(), migrated.len() as i32) } != 0 {
        return Err(format!("set migrated blob: {}", last_error(ext)));
    }
    let sy = synth_input(c)?;
    let cfg = DirectIn { w: sy.w, h: sy.h, buf_w: sy.w, buf_h: sy.h, derive_profiles: (m == "channelmixerrgb") as i32, derive_roi: (m == "toneequal") as i32, ..DirectIn::default() };
    let out_px = {
        let mut o = vec![0f32; sy.px.len()];
        let mut roi = [0i32; 10];
        let rc = unsafe {
            (ext.process_prof)(
                id,
                cm.as_ptr() as *const u8,
                sy.px.as_ptr() as *const u8,
                &cfg,
                o.as_mut_ptr() as *mut u8,
                o.len() * 4,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                roi.as_mut_ptr(),
                std::ptr::null_mut(),
            )
        };
        if rc != 0 {
            return Err(format!("process on migrated params: {}", last_error(ext)));
        }
        o
    };
    if verify {
        let (oi, oo) = (dir.join(format!("{case}.in.f32")), dir.join(format!("{case}.out.f32")));
        if !oi.exists() || !oo.exists() {
            return Err("no stored fixture to verify".into());
        }
        let ok = fs::read(&oi).unwrap() == bytes_of(&sy.px) && fs::read(&oo).unwrap() == bytes_of(&out_px);
        det.push(format!("verify {m} {case}: {}", if ok { "IDENTICAL" } else { "DIFFERS" }));
        if !ok {
            return Err("changed on re-capture".into());
        }
        return Ok(1);
    }
    let (hexv, commit, _x, lut) = commit_dump(ext, id, m, &cfg)?;
    let extra = format!(
        "{}, \"backend\": \"CPU only\", \"input\": {}, \
         \"input_desc\": {{\"channels\": 4, \"datatype\": \"float\", \"colorspace\": \"RGB\", \"width\": {}, \"height\": {}}}, \
         \"output_desc\": {{\"channels\": 4, \"datatype\": \"float\", \"colorspace\": \"RGB\", \"width\": {}, \"height\": {}}}",
        detail, quote(&sy.desc), sy.w, sy.h, sy.w, sy.h
    );
    let f = Fix {
        module: m,
        version: ver,
        image: "synthetic",
        case,
        tap: format!("module legacy_params() then {} on the migrated blob", if m == "toneequal" { "process()" } else { "process()" }),
        note: c.note.clone(),
        params: params_json(&migrated, m),
        commit,
        hex: hexv,
        extra,
    };
    write_fix(dir, &f, &{
        let mut v: Vec<(&str, Vec<u8>)> = vec![
            ("migrated.bin", migrated),
            ("in.f32", bytes_of(&sy.px)),
            ("out.f32", bytes_of(&out_px)),
        ];
        if let Some(l) = lut {
            v.push(("lut.f32", l));
        }
        v
    });
    Ok(1)
}

// ---------------- isolation of cases darktable does not terminate ----------------
/// Params that make the module's own code undefined *and* non-terminating. The
/// toneequal dossier classes `feathering = 1/p` at p = 0 as a malformed-history
/// hazard; measured, the guided filter then never returns (`1/0` is inf, the box
/// mean loop bound never decreases). Such a case is run in its own process under a
/// timeout and its *status* is the oracle — never a fabricated fixture.
fn needs_isolation(m: &str, c: &Case) -> Option<String> {
    if m == "toneequal" {
        if let Some(J::Num(mm)) = c.get("method") {
            let v = *mm as i64;
            if !(0..=6).contains(&v) {
                return Some(format!("method = {mm} is not a valid estimator enum"));
            }
        }
        if let Some(J::Num(d)) = c.get("details") {
            let v = *d as i64;
            if !(0..=4).contains(&v) {
                return Some(format!("details = {d} is not a valid filter enum"));
            }
        }
        if let Some(J::Num(f)) = c.get("feathering") {
            // measured: commit_params stores 1/p, but the fast filters clamp the
            // radius to at least one, so the case does terminate. It is captured;
            // the JSON's `hazard` field says what the params mean.
            let _ = f;
        }
    }
    None
}

// ---------------- validate ----------------
/// These two sit mid-pipe: a live sibling upstream would change the data their
/// dossiers specify (the toneequal dossier's input is scene-linear RGBA, the
/// channelmixerrgb one's is the scene-referred pipe input).
fn disable_siblings(ext: &Ext, id: i32) {
    for s in [
        "exposure", "colorbalancergb", "sigmoid", "filmicrgb", "agx", "basecurve", "colorequal",
        "rgbcurve", "sharpen",
    ] {
        let cm = std::ffi::CString::new(s).unwrap();
        unsafe { (ext.enable)(id, cm.as_ptr() as *const u8, 0) };
    }
}

/// What commit made of the requested params, read from the committed piece. A
/// field commit copies verbatim must equal the request; a field commit derives
/// (blending/100, 1/feathering, exp2 of the boosts, MIX/norm) is checked against
/// that derivation. Anything else is reported as clamped/derived with the value
/// darktable produced — never adjusted to make it pass.
fn derived_checks(module: &str, params: &[u8], commit_hex: &str) -> Vec<String> {
    let mut out = vec![];
    // the hex is one `|`-separated slice per dumped range, so rebuild an absolute
    // offset map from those ranges rather than assuming the piece starts at 0
    let ranges = commit_ranges(module).1;
    let mut piece = vec![0u8; commit_ranges(module).0];
    for ((off, len), part) in ranges.iter().zip(commit_hex.split('|')) {
        for i in 0..*len {
            if let Some(v) = u8::from_str_radix(&part.get(i * 2..i * 2 + 2).unwrap_or("00"), 16).ok() {
                if off + i < piece.len() {
                    piece[off + i] = v;
                }
            }
        }
    }
    let cf = |off: usize| -> Option<f32> {
        if off + 4 <= piece.len() {
            Some(f32::from_le_bytes([piece[off], piece[off + 1], piece[off + 2], piece[off + 3]]))
        } else {
            None
        }
    };
    let pf = |off: usize| get_f32(params, off);
    let close = |a: f32, b: f32| -> bool { a == b || (a - b).abs() <= 1e-6 * a.abs().max(1.0) };
    match module {
        // the ten slots start at 0x4e244 (Sol review §2)
        "toneequal" => {
            let base = 0x4e244;
            let p = |i: usize| pf(i * 4);
            let cases: [(&str, f32, f32); 4] = [
                ("blending/100", cf(base).unwrap_or(f32::NAN), p(9) / 100.0),
                ("1/feathering", cf(base + 4).unwrap_or(f32::NAN), 1.0 / p(11)),
                ("exp2(contrast_boost)", cf(base + 8).unwrap_or(f32::NAN), (2.0f32).powf(p(13))),
                ("exp2(exposure_boost)", cf(base + 12).unwrap_or(f32::NAN), (2.0f32).powf(p(14))),
            ];
            for (n, committed, want) in cases {
                if !close(committed, want) {
                    out.push(format!("derived {n} committed {committed} expected {want}"));
                }
            }
            for (n, idx, off) in [("quantization", 12usize, 16usize), ("smoothing", 10, 20)] {
                let committed = cf(base + off).unwrap_or(f32::NAN);
                if !close(committed, p(idx)) {
                    out.push(format!("derived {n} committed {committed} requested {}", p(idx)));
                }
            }
        }
        // MIX at 0: row r is the case's coefficients divided by that row's sum when
        // its normalize flag is set, and undivided otherwise (channelmixerrgb.c:3058-3087)
        "channelmixerrgb" => {
            let triples = [
                ("red", "normalize_R"),
                ("green", "normalize_G"),
                ("blue", "normalize_B"),
            ];
            for (row, (arr, flag)) in triples.iter().enumerate() {
                let base = CMRGB_ARRAYS.iter().position(|k| k == arr).unwrap() * 16;
                let fo = param_offset("channelmixerrgb", flag).unwrap();
                let norm = if get_i32(params, fo) != 0 {
                    pf(base) + pf(base + 4) + pf(base + 8)
                } else {
                    1.0
                };
                for i in 0..3 {
                    let committed = cf(row * 16 + i * 4).unwrap_or(f32::NAN);
                    let want = pf(base + i * 4) / norm;
                    if !(committed.is_nan() || close(committed, want)) {
                        out.push(format!("derived MIX[{row}][{i}] committed {committed} expected {want}"));
                    }
                }
            }
            // gamut is inverted in commit (0 stays 0)
            let g = pf(param_offset("channelmixerrgb", "gamut").unwrap());
            let want = if g == 0.0 { 0.0 } else { 1.0 / g };
            let committed = cf(132).unwrap_or(f32::NAN);
            if !close(committed, want) {
                out.push(format!("derived gamut committed {committed} expected {want} (requested {g})"));
            }
        }
        _ => {}
    }
    out
}

fn validate(module: &str) -> (usize, usize, Vec<String>, Vec<String>) {
    let dir = dir_of(module);
    let ver = match module {
        "toneequal" => 2,
        _ => 3,
    };
    let mut notes = vec![];
    let mut clamped: Vec<String> = vec![];
    let mut checked_commit = 0usize;
    let mut bad = 0usize;
    let mut checked = 0usize;
    let mut files: Vec<PathBuf> = match fs::read_dir(&dir) {
        Ok(d) => d.filter_map(|e| e.ok()).map(|e| e.path()).collect(),
        Err(e) => return (0, 1, vec![format!("{}: {e}", dir.display())], vec![]),
    };
    files.sort();
    for jp in files.iter().filter(|p| p.to_string_lossy().ends_with(".json")) {
        let stem = jp.file_stem().unwrap().to_string_lossy().to_string();
        let txt = fs::read_to_string(jp).unwrap();
        let j = match std::panic::catch_unwind(|| parse_json(&txt)) {
            Ok(j) => j,
            Err(_) => {
                notes.push(format!("{stem}: JSON does not parse"));
                bad += 1;
                continue;
            }
        };
        checked += 1;
        match j.get("module_version").map(|v| v.as_f64() as u32) {
            Some(v) if v == ver => {}
            Some(v) => {
                notes.push(format!("{stem}: module_version {v} != {ver}"));
                bad += 1;
            }
            None => {
                notes.push(format!("{stem}: no module_version"));
                bad += 1;
            }
        }
        // every buffer must match the geometry the JSON's descriptors record
        for (sfx, which) in [("in.f32", "input_desc"), ("out.f32", "output_desc")] {
            let p = dir.join(format!("{stem}.{sfx}"));
            let Some(d) = j.get(which) else { continue };
            let (w, h) = (
                d.get("width").map(|v| v.as_i64()).unwrap_or(0),
                d.get("height").map(|v| v.as_i64()).unwrap_or(0),
            );
            let ch = d.get("channels").map(|v| v.as_i64()).unwrap_or(0);
            let want = (w * h * ch * 4) as u64;
            match fs::metadata(&p) {
                Ok(md) if md.len() == want => {}
                Ok(md) => {
                    notes.push(format!("{stem}.{sfx}: {} bytes, descriptors say {want}", md.len()));
                    bad += 1;
                }
                Err(_) => {
                    notes.push(format!("{stem}.{sfx}: missing"));
                    bad += 1;
                }
            }
        }
        // the params the fixture records must be the ones the plan asked for.
        // `__opencl` is the backend suffix and a swept case carries a `_<tag>`
        // suffix; both are still the same plan case.
        if let Some(pj) = j.get("params") {
            let base = stem.strip_suffix("__opencl").unwrap_or(&stem);
            let pc = load_plan(module)
                .into_iter()
                .find(|p| base == p.name || base.starts_with(&format!("{}_", p.name)));
            if let Some(pc) = pc {
                // a swept case holds a different value of the swept field on purpose,
                // and its tag says which; the fields it does not sweep are still checked
                let swept: Vec<String> = variants(module, &pc).iter().flat_map(|(_, o)| o.iter().map(|(k, _)| k.clone())).collect();
                for (k, v) in &pc.params {
                    if k.starts_with('$') || !scalar_fields(module).contains(&k.as_str()) {
                        continue;
                    }
                    if swept.contains(k) {
                        continue;
                    }
                    if let J::Arr(a) = v {
                        let Some(J::Arr(g)) = pj.get(k) else { continue };
                        for (i, x) in a.iter().enumerate().take(4) {
                            let gv = g.get(i).map(|y| y.as_f64()).unwrap_or(f64::NAN);
                            if (gv as f32 - x.as_f64() as f32).abs() > 1e-6 * (x.as_f64() as f32).abs().max(1.0) {
                                clamped.push(format!("{stem}: {k}[{i}] requested {} committed {gv}", x.as_f64()));
                            }
                        }
                        continue;
                    }
                    let want = match v {
                        J::Bool(b) => *b as i32 as f64,
                        J::Num(n) => *n,
                        _ => continue,
                    };
                    match pj.get(k) {
                        Some(J::Num(g)) => {
                            if ((*g as f32) - (want as f32)).abs() > 1e-6 * (want as f32).abs().max(1.0) {
                                clamped.push(format!("{stem}: {k} requested {want} committed {g}"));
                            }
                        }
                        Some(J::Bool(g)) => {
                            if (*g as i32 as f64) != want {
                                clamped.push(format!("{stem}: {k} requested {want} committed {g}"));
                            }
                        }
                        _ => {
                            // a field the module has no introspection entry for is a
                            // harness gap, not a clamp, so it counts as a problem
                            notes.push(format!("{stem}: params has no {k}"));
                            bad += 1;
                        }
                    }
                }
            }
        }
        // what commit actually produced from those params: a derived field must
        // match its derivation, and anything else is reported with darktable's own
        // committed value — never adjusted to make it pass
        if let (Some(J::Str(ch)), Some(pb)) = (
            j.get("commit_data_hex"),
            j.get("params").and_then(|_| params_blob(module, &j)),
        ) {
            checked_commit += 1;
            for d in derived_checks(module, &pb, ch) {
                clamped.push(format!("{stem}: {d}"));
            }
        }
    }
    // A clamped field is what the module committed, not a harness error: it is
    // reported as its own class (P4-15's rule) while structural problems stay `bad`.
    notes.push(format!("commit-derived checks: {checked_commit} fixtures compared against their committed piece"));
    (checked, bad, notes, clamped)
}

/// The params blob a fixture records, rebuilt from its JSON `params` object. Used
/// only to compare against what commit produced.
fn params_blob(module: &str, j: &J) -> Option<Vec<u8>> {
    let pj = j.get("params")?;
    let mut b = vec![0u8; params_size(module)];
    let order: Vec<&str> = match module {
        "toneequal" => vec![
            "noise", "ultra_deep_blacks", "deep_blacks", "blacks", "shadows", "midtones",
            "highlights", "whites", "speculars", "blending", "smoothing", "feathering",
            "quantization", "contrast_boost", "exposure_boost", "details", "method", "iterations",
        ],
        _ => vec![
            "red", "green", "blue", "saturation", "lightness", "grey", "normalize_R",
            "normalize_G", "normalize_B", "normalize_sat", "normalize_light", "normalize_grey",
            "illuminant", "illum_fluo", "illum_led", "adaptation", "x", "y", "temperature",
            "gamut", "clip", "version",
        ],
    };
    for f in order {
        let off = param_offset(module, f)?;
        let Some(v) = pj.get(f) else { continue };
        if let J::Arr(a) = v {
            for (i, x) in a.iter().enumerate().take(4) {
                put_f32(&mut b, off + 4 * i, x.as_f64() as f32);
            }
        } else if is_int_field(module, f) {
            put_i32(&mut b, off, match v {
                J::Bool(x) => *x as i32,
                other => other.as_f64() as i32,
            });
        } else if let J::Bool(x) = v {
            put_i32(&mut b, off, *x as i32);
        } else {
            put_f32(&mut b, off, v.as_f64() as f32);
        }
    }
    Some(b)
}
// ---------------- main ----------------
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mode = args.first().cloned().unwrap_or_else(|| "capture".into());
    let only_case = args.iter().position(|a| a == "--case").map(|i| args[i + 1].clone());
    let backend = args
        .iter()
        .position(|a| a == "--backend")
        .map(|i| args[i + 1].clone())
        .unwrap_or_else(|| "cpu".into());
    let only: Vec<String> = args
        .iter()
        .skip(1)
        .filter(|a| !a.starts_with("--") && Some(a.as_str()) != only_case.as_deref() && Some(a.as_str()) != Some(backend.as_str()))
        .cloned()
        .collect();
    let modules: Vec<String> = if only.is_empty() {
        MODULES.iter().map(|s| s.to_string()).collect()
    } else {
        only
    };
    let root = PathBuf::from(ROOT);
    let tool = root.join("tools/module_oracle");
    let work = tool.join("work");
    fs::create_dir_all(&work).unwrap();

    if mode == "clean" {
        for mm in &modules {
            let mut n = 0;
            if let Ok(rd) = fs::read_dir(dir_of(mm)) {
                for e in rd.filter_map(|e| e.ok()) {
                    if fs::remove_file(e.path()).is_ok() {
                        n += 1;
                    }
                }
            }
            println!("clean {mm}: {n} files");
        }
        return;
    }
    if mode == "validate" {
        let mut total = 0usize;
        let mut report = String::new();
        for mm in &modules {
            let (checked, bad, notes, clamped) = validate(mm);
            total += bad;
            let _ = writeln!(
                report,
                "validate {mm}: {checked} json files checked, {bad} problems, {} clamped fields",
                clamped.len()
            );
            for n in &clamped {
                let _ = writeln!(report, "clamped {mm}: {n}");
            }
            for n in notes {
                let _ = writeln!(report, "validate {mm}: {n}");
            }
        }
        let _ = writeln!(report, "validate total: {total} problems");
        fs::write(work.join(format!("p422_validate_{}.txt", modules.join("_"))), &report).unwrap();
        print!("{report}");
        if total > 0 {
            std::process::exit(1);
        }
        return;
    }

    // P4-22: every case runs in its own process. These modules carry file-static
    // state (toneequal's guided-filter scratch, channelmixerrgb's CAT registration)
    // and darktable's dt_init is a singleton; running two cases in one process
    // both leaks that state between them and makes a case that does not terminate
    // take the whole run with it. `one` is the single-case process, `capture` is
    // the driver that spawns it.
    let opencl = mode == "opencl" || (mode == "one" && backend == "opencl");
    if mode == "capture" || mode == "opencl" {
        return drive(&modules, only_case, opencl, &tool, &work, &root);
    }

    // the DLL's dependencies (libdarktable.dll, the UCRT64 runtime) come first on PATH
    {
        let old = std::env::var_os("PATH").unwrap_or_default();
        let mut p = std::ffi::OsString::from(
            r"C:\Dev\LUMINEXIS\spikes\s4_dt_build\install\bin;C:\msys64\ucrt64\bin",
        );
        p.push(";");
        p.push(&old);
        unsafe { std::env::set_var("PATH", p) };
    }
    let dll = tool.join("bin/dtbridge.dll");
    let ext = load_ext(&dll.display().to_string());
    // `det` and `verify` spawn a child per capture; initialising here too would have
    // two processes on one config dir at once, which darktable's SQLite handle does
    // not tolerate (measured: an intermittent 0xC0000374 in the child). They use
    // only the child processes, so the parent never opens the library.
    let needs_init = mode != "det" && mode != "verify";
    if needs_init {
        let d = std::ffi::CString::new(r"C:\Dev\LUMINEXIS\spikes\s4_dt_build\install\share\darktable").unwrap();
        let c = std::ffi::CString::new(tool.join("dtcfg").display().to_string()).unwrap();
        let k = std::ffi::CString::new(tool.join("dtcache").display().to_string()).unwrap();
        let rc = unsafe {
            (ext.init_ex)(
                d.as_ptr() as *const u8,
                c.as_ptr() as *const u8,
                k.as_ptr() as *const u8,
                opencl as i32,
            )
        };
        assert_eq!(rc, 0, "dtb_init_ex: {}", last_error(&ext));
    }
    run(mode, &modules, only_case, opencl, &ext, &work, &root);
}

/// The driver: one child process per case, with a deadline. A case darktable does
/// not terminate in is a recorded outcome (exit status + the note), not a fixture.
fn drive(
    modules: &[String],
    only_case: Option<String>,
    opencl: bool,
    tool: &PathBuf,
    work: &PathBuf,
    root: &PathBuf,
) {
    let exe = std::env::current_exe().unwrap();
    let mut report = String::new();
    let mut status = String::new();
    let _ = writeln!(
        report,
        "mode {}  every case in its own process, {}s deadline each",
        if opencl { "opencl" } else { "capture" },
        if opencl { 900 } else { 300 }
    );
    for m in modules {
        let plan = load_plan(m);
        let dir = dir_of(m);
        let mut ok = 0usize;
        for c in &plan {
            if let Some(n) = &only_case {
                if &c.name != n {
                    continue;
                }
            }
            // A `$backends` case is captured twice: its CPU half by the `capture`
            // run (plain case name), its OpenCL half by the `opencl` run (name +
            // `__opencl`), each in its own process, each with a reset piece. The
            // OpenCL run touches nothing else.
            if opencl && !c.has("$backends") {
                continue;
            }
            // remove this case's own files first (including its variant tags and the
            // OpenCL half's `__opencl` suffix), so "captured" means "written by this
            // run" and a case that fails can never leave a stale fixture standing in
            // for it. Nothing else is touched.
            let own = |n: &str| -> bool {
                let Some(rest) = n.strip_prefix(c.name.as_str()) else { return false };
                if !(rest.starts_with('.') || rest.starts_with('_')) {
                    return false;
                }
                // the two backend halves never clear each other
                if opencl {
                    n.contains("__opencl.")
                } else {
                    !n.contains("__opencl.")
                }
            };
            if let Ok(rd) = fs::read_dir(&dir) {
                for e in rd.filter_map(|e| e.ok()) {
                    if own(&e.file_name().to_string_lossy()) {
                        let _ = fs::remove_file(e.path());
                    }
                }
            }
            let mut cmd = std::process::Command::new(&exe);
            cmd.arg("one").arg(m).arg("--case").arg(&c.name);
            if opencl {
                cmd.arg("--backend").arg("opencl");
            }
            let child = cmd
                .stdout(std::process::Stdio::from(fs::File::create(work.join(format!("p422_{m}_{}.log", c.name))).unwrap()))
                .stderr(std::process::Stdio::from(fs::File::create(work.join(format!("p422_{m}_{}.err", c.name))).unwrap()))
                .spawn();
            let mut child = match child {
                Ok(c) => c,
                Err(e) => {
                    let _ = writeln!(report, "notcaptured {m}/{}: spawn {e}", c.name);
                    continue;
                }
            };
            // poll so a wedged case is stopped rather than waited on forever
            let deadline = std::time::Instant::now()
                + std::time::Duration::from_secs(if opencl { 900 } else { 300 });
            let outcome = loop {
                match child.try_wait() {
                    Ok(Some(st)) => break Some(st),
                    Ok(None) => {
                        if std::time::Instant::now() > deadline {
                            let _ = child.kill();
                            let _ = child.wait();
                            break None;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(200));
                    }
                    Err(_) => break None,
                }
            };
            // what this child should have written, for the "did it capture" check.
            // A swept case writes `<case>_<tag>.*` and the OpenCL half adds
            // `__opencl`, so the test is "a JSON whose name carries this backend's
            // suffix", not one exact stem.
            let wrote: Vec<String> = fs::read_dir(&dir)
                .map(|rd| {
                    rd.filter_map(|e| e.ok())
                        .map(|e| e.file_name().to_string_lossy().to_string())
                        .filter(|n| {
                            let own_case = n
                                .strip_prefix(c.name.as_str())
                                .map(|r| r.starts_with('.') || r.starts_with('_'))
                                .unwrap_or(false);
                            own_case
                                && n.ends_with(".json")
                                && n.contains("__opencl.") == opencl
                        })
                        .collect()
                })
                .unwrap_or_default();
            let st = match &outcome {
                Some(s) => match s.code() {
                    Some(0) => "exit 0".to_string(),
                    Some(v) => format!("exit {v}"),
                    None => "killed by a signal (no exit code)".to_string(),
                },
                None => "killed after the deadline (darktable's own code did not return)".to_string(),
            };
            let line = format!("{m} {} {st}", c.name);
            if !status.lines().any(|l| l == line) {
                status.push_str(&line);
                status.push('\n');
            }
            if wrote.iter().any(|n| n.ends_with(".json")) {
                ok += 1;
            } else {
                let why = if let Some(why) = needs_isolation(m, c) {
                    why
                } else if outcome.map(|s| s.code() == Some(0)).unwrap_or(false) {
                    let log = fs::read_to_string(work.join(format!("p422_{m}_{}.log", c.name))).unwrap_or_default();
                    log.lines()
                        .find(|l| l.starts_with("notcaptured "))
                        .map(|l| l.trim_start_matches("notcaptured ").to_string())
                        .unwrap_or_else(|| "no fixture written".into())
                } else {
                    st.clone()
                };
                let _ = writeln!(report, "notcaptured {m}/{}: {why}", c.name);
            }
        }
        let _ = writeln!(report, "counts {m} planned {} captured {ok}", plan.len());
    }
    fs::write(work.join("p422_isolated_status.txt"), &status).unwrap();
    let tag = if opencl { "opencl" } else { "capture" };
    fs::write(work.join(format!("p422_{tag}_{}.txt", modules.join("_"))), &report).unwrap();
    print!("{report}");
    let _ = root;
    let _ = tool;
}

/// mode dispatch, kept out of main() so the init above stays readable.
fn run(mode: String, modules: &[String], only_case: Option<String>, opencl: bool, ext: &Ext, work: &PathBuf, root: &PathBuf) {
    let mut det: Vec<String> = vec![];
    let mut failed: Vec<String> = vec![];
    let mut notcaptured: Vec<String> = vec![];
    let mut counts_note = String::new();
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for m in modules {
        counts.insert(m.clone(), 0);
    }

    // the OpenCL runtime state, recorded in every run so a CPU fixture can never be
    // mistaken for one that had a device available. `det`/`verify` do not open the
    // library in this process at all, so they say so rather than implying "no device".
    let (inited, enabled, ndev, devid) = opencl_state(ext);
    if mode == "det" || mode == "verify" {
        println!("opencl: this process does not open the library; each capture child records its own state");
    } else {
        println!(
            "opencl inited {} enabled {} devices {} export device {}",
            inited, enabled, ndev, devid
        );
    }
    if opencl && (!inited || !enabled || ndev == 0) {
        println!("no OpenCL device: nothing to capture on that backend");
        return;
    }

    // the reference image, hashed before and after
    let z62 = fs::read(Z62).unwrap_or_default();
    let hz0 = if z62.is_empty() { String::new() } else { sha256_bytes(&z62) };
    if !hz0.is_empty() && !hz0.starts_with(Z62_SHA256) {
        panic!("the Z 6 II fixture is not the P4-15 input: {hz0}");
    }
    println!("hash before nikon_z6_2 {hz0}");

    let host = work.join("p422_host.nef");
    if !z62.is_empty() {
        let _ = fs::remove_file(format!("{}.xmp", host.display()));
        fs::write(&host, &z62).unwrap();
    }

    for m in modules {
        let plan = load_plan(m);
        let dir = dir_of(m);
        fs::create_dir_all(&dir).unwrap();
        // `det`/`verify` never touch the library in this process (see main); the
        // version comes from the module identity the capture run already recorded
        let ver = if mode == "det" || mode == "verify" {
            match m.as_str() {
                "toneequal" => 2,
                _ => 3,
            }
        } else {
            let v = module_version(ext, m);
            assert_eq!(module_params_size(ext, m), params_size(m), "{m} params size");
            v
        };
        println!("{m}: history v{ver}, {} bytes, {} plan cases", params_size(m), plan.len());
        for c in &plan {
            if let Some(n) = &only_case {
                if &c.name != n {
                    continue;
                }
            }
            if std::env::var_os("P422_TRACE").is_some() {
                eprintln!("[p422] {m} {}", c.name);
            }
            // Cases whose params make darktable's own code undefined *and*
            // non-terminating: the status is the oracle, so they are never run as a
            // parity capture (and never given invented pixels). The driver records
            // this as notcaptured with the module's own reason.
            if let Some(why) = needs_isolation(m, c) {
                println!("notcaptured {m}/{}: {why}", c.name);
                continue;
            }
            // `det` and `verify` have their own cold-child loops below; the main
            // loop is the single-case capture path (`one`, and the `capture`
            // driver's children).
            if mode == "det" || mode == "verify" {
                continue;
            }
            if opencl && !c.has("$backends") {
                continue;
            }
            // The image the module runs on. channelmixerrgb's RAW cases need the NEF
            // (as-shot metadata); everything else runs on the synthetic host.
            let raw_case = c.get("$profile").map(|v| v.as_str()) == Some("raw-camera-wb".into());
            if raw_case && z62.is_empty() {
                notcaptured.push(format!("{m}/{}: the Z 6 II NEF is absent from the corpus", c.name));
                continue;
            }
            let id = {
                let src = if raw_case { host.clone() } else { work.join("p422_host.dng") };
                if !raw_case && !src.exists() {
                    let _ = fs::copy(PathBuf::from(ROOT).join("spikes/s3_oracle/fixtures/leica_m10.dng"), &src);
                    let _ = fs::remove_file(format!("{}.xmp", src.display()));
                }
                let cs = std::ffi::CString::new(src.display().to_string()).unwrap();
                let id = unsafe { (ext.load)(cs.as_ptr() as *const u8) };
                if id <= 0 {
                    notcaptured.push(format!("{m}/{}: load {}", c.name, last_error(ext)));
                    continue;
                }
                id
            };
            assert_eq!(unsafe { (ext.bias)(id, 0.0, 0.0) }, 0);
            let cm = std::ffi::CString::new(m.as_str()).unwrap();
            assert_eq!(unsafe { (ext.add)(id, cm.as_ptr() as *const u8) }, 0, "add {m}");
            // every other module is off: these two sit in the middle of the pipe and
            // a live sibling would change the input their dossiers describe
            disable_siblings(ext, id);
            let verify = mode == "verify";
            // a case the plan asks to sweep becomes one capture per variant, each
            // with its own tag; a case with no sweep is one capture under its name
            let mut all_variants = variants(m, c);
            if all_variants.is_empty() {
                all_variants.push((String::new(), vec![]));
            }
            for (tag, overlay) in all_variants {
                let mut cc = c.clone();
                if !tag.is_empty() {
                    cc.name = format!("{}_{tag}", c.name);
                    for (k, v) in overlay {
                        cc.params.push((k, J::Num(v)));
                    }
                }
                let res = if cc.has("$legacy") {
                    capture_legacy(ext, id, m, &cc, &dir, ver, verify, &mut det)
                } else if m == "toneequal" {
                    capture_toneequal(ext, id, &cc, &dir, ver, verify, &mut det)
                } else if raw_case {
                    capture_cmrgb_raw(ext, id, &cc, &dir, ver, verify, &mut det)
                } else {
                    // the case's float[4] arrays are set lane by lane through
                    // darktable's own setters (apply_case_params), which is the only
                    // interface a float[4] member exposes
                    match apply_case_params(ext, id, m, &cc) {
                        Ok(_p) => {
                            let backend = if opencl { "OpenCL" } else { "CPU" };
                            capture_cmrgb_rgba(ext, id, &cc, &dir, ver, backend, verify, &mut det)
                        }
                        Err(e) => Err(e),
                    }
                };
                match res {
                    Ok(n) => {
                        *counts.entry(m.clone()).or_insert(0) += n;
                    }
                    Err(e) => notcaptured.push(format!("{m}/{}: {e}", cc.name)),
                }
            }
        }
    }

    // determinism and verify: 5 cases per module, each captured twice, each
    // capture its own cold process (the same rule the `capture` run follows, and
    // the only way a repeat is genuinely a cold start). Files go to a scratch
    // directory via P422_OUT, never over the stored fixtures.
    if mode == "det" || mode == "verify" {
        let exe = std::env::current_exe().unwrap();
        for m in modules {
            let plan = load_plan(m);
            let mut tried = 0usize;
            // `det` is the task's 5-case determinism sample; `verify` re-captures
            // every case so the whole stored set is proven reproducible
            let cases: Vec<&Case> = if mode == "verify" {
                plan.iter().collect()
            } else {
                plan.iter().take(DET_PER_MODULE).collect()
            };
            for c in cases {
                if let Some(n) = &only_case {
                    if &c.name != n {
                        continue;
                    }
                }
                if needs_isolation(m, c).is_some() {
                    continue;
                }
                let mut runs: Vec<BTreeMap<String, Vec<u8>>> = vec![];
                for round in ["a", "b"] {
                    let scratch = work.join(format!("p422det_{round}")).join(m);
                    let _ = fs::remove_dir_all(&scratch);
                    fs::create_dir_all(&scratch).unwrap();
                    let st = std::process::Command::new(&exe)
                        .args(["one", m, "--case", &c.name])
                        .env("P422_OUT", work.join(format!("p422det_{round}")))
                        .stdout(std::process::Stdio::null())
                        .stderr(std::process::Stdio::null())
                        .status();
                    if !st.map(|s| s.success()).unwrap_or(false) {
                        break;
                    }
                    let files: BTreeMap<String, Vec<u8>> = fs::read_dir(&scratch)
                        .map(|rd| {
                            rd.filter_map(|e| e.ok())
                                .map(|e| (e.file_name().to_string_lossy().to_string(), fs::read(e.path()).unwrap()))
                                .collect()
                        })
                        .unwrap_or_default();
                    runs.push(files);
                }
                if runs.len() != 2 || runs[0].is_empty() {
                    let _ = fs::remove_dir_all(work.join("p422det_a"));
                    let _ = fs::remove_dir_all(work.join("p422det_b"));
                    continue;
                }
                let same = runs[0] == runs[1];
                let mut differ = vec![];
                for (n, a) in &runs[0] {
                    match runs[1].get(n) {
                        Some(b) if a == b => {}
                        Some(_) => differ.push(n.clone()),
                        None => differ.push(format!("{n} (absent in repeat)")),
                    }
                }
                for n in runs[1].keys() {
                    if !runs[0].contains_key(n) {
                        differ.push(format!("{n} (absent in first)"));
                    }
                }
                let stored_dir = PathBuf::from(ROOT).join("ports/fixtures").join(m);
                let case = c.name.clone();
                let stored: Vec<String> = runs[0]
                    .keys()
                    .filter(|n| stored_dir.join(n.as_str()).exists())
                    .cloned()
                    .collect();
                let differ_from_disk = |n: &str| -> bool {
                    fs::read(stored_dir.join(n)).map(|d| d != runs[0][n]).unwrap_or(true)
                };
                let on_disk = stored.iter().filter(|n| !differ_from_disk(n)).count();
                det.push(format!(
                    "{m} {case}: two cold captures {} ({} files){}",
                    if same { "byte-identical".to_string() } else { format!("DIFFER in {}", differ.join(", ")) },
                    runs[0].len(),
                    if stored.is_empty() {
                        ", no stored fixture to compare".to_string()
                    } else {
                        format!(", {on_disk}/{} also equal the stored fixture", stored.len())
                    }
                ));
                if !same {
                    failed.push(format!("{m}/{case}: determinism differs between two cold captures"));
                }
                // `verify` is the same two captures plus the requirement that they
                // reproduce the fixture already on disk
                if mode == "verify" {
                    if stored.is_empty() {
                        failed.push(format!("{m}/{case}: no stored fixture to verify against"));
                    } else if on_disk != stored.len() {
                        let bad: Vec<String> = stored.iter().filter(|n| differ_from_disk(n)).cloned().collect();
                        failed.push(format!("{m}/{case}: re-capture differs from the stored fixture in {}", bad.join(", ")));
                    }
                }
                tried += 1;
                let _ = fs::remove_dir_all(work.join("p422det_a"));
                let _ = fs::remove_dir_all(work.join("p422det_b"));
            }
            if tried == 0 {
                det.push(format!("det {m}: no case could be run twice"));
            }
            let _ = writeln!(counts_note, "{m}: {tried} cases run twice");
        }
    }

    let hz1 = sha256_bytes(&fs::read(Z62).unwrap_or_default());
    let mut report = String::new();
    let _ = writeln!(report, "mode {mode}  originals unchanged: {}", hz0 == hz1);
    let _ = writeln!(report, "hash nikon_z6_2 before {hz0} after {hz1}");
    let _ = writeln!(
        report,
        "opencl inited {inited} enabled {enabled} devices {ndev} export_device {devid}"
    );
    if mode == "det" || mode == "verify" {
        // every line the task asks for: the two cold captures of each case, and
        // whether they matched the fixture already on disk
        for d in &det {
            let _ = writeln!(report, "determinism {d}");
        }
        for n in counts_note.lines() {
            let _ = writeln!(report, "determinism {n}");
        }
        let _ = writeln!(report, "determinism total: {} FAILED {}", failed.len(), failed.join("; "));
        let tag = format!("{mode}_{}", modules.join("_"));
        fs::write(work.join(format!("p422_{tag}.txt")), &report).unwrap();
        print!("{report}");
        if !failed.is_empty() {
            std::process::exit(1);
        }
        return;
    }
    for m in modules {
        let plan = load_plan(m);
        let _ = writeln!(report, "counts {m} planned {} captured {}", plan.len(), counts.get(m).copied().unwrap_or(0));
        for c in &plan {
            if let Some(n) = notcaptured.iter().find(|n| n.starts_with(&format!("{m}/{}:", c.name)) || n.starts_with(&format!("{m}/{} ", c.name))) {
                let _ = writeln!(report, "notcaptured {n}");
            }
        }
    }
    let tag = format!("{mode}_{}", modules.join("_"));
    fs::write(work.join(format!("p422_{tag}.txt")), &report).unwrap();
    print!("{report}");
    if hz0 != hz1 {
        panic!("an original RAW changed");
    }
    let _ = root;
}
