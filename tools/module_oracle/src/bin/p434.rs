//! P4-34: oracle fixtures for flip, crop, gamma, finalscale and colorout.
//!
//! usage: p434 <clean|capture|opencl|det|verify|validate|interpolator|fields|one> [module ...]
//!                 [--case NAME] [--backend cpu|opencl]
//!
//! Reads docs/ports/{flip,crop,gamma,finalscale,colorout}-fixtures.json and writes
//! ports/fixtures/{flip,crop,gamma,finalscale,colorout}/.
//!
//! What this adds over `plan.rs` (which only drives scalar-param RGBA modules):
//!   * the ROI/transform callbacks (`modify_roi_in/out`, `distort_transform`,
//!     `distort_backtransform`) are captured as the numbers they return, with the
//!     pipe fields they read set from the case;
//!   * `legacy_params()` is driven directly on packed little-endian blobs, with and
//!     without a live module (develop.c's two call sites), and with the framework's
//!     own history-row repair reproduced through a written XMP;
//!   * gamma's byte output (BGR + untouched byte 3) and its input-cache invalidation
//!     are recorded, which the f32-only planner could not express;
//!   * the committed piece data of each module is hex-dumped, and colorout's
//!     resolved ICC bytes are saved beside it.
//!
//! One process per plan case (dt_init is a singleton and these modules keep
//! process-wide state in the pipe); a case's own probes are then a cross product
//! inside that process, each its own fixture file.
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
const LEICA: &str = r"C:\Dev\LUMINEXIS\spikes\s3_oracle\fixtures\leica_m10.dng";
const MODULES: [&str; 5] = ["flip", "crop", "gamma", "finalscale", "colorout"];

/// Where a module's fixtures go. `P434_OUT` redirects it, which is how the
/// determinism and verify passes capture into a scratch directory.
fn dir_of(m: &str) -> PathBuf {
    match std::env::var_os("P434_OUT") {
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
            J::Str(s) => s.parse().unwrap_or(f64::NAN),
            _ => f64::NAN,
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
            other => format!("{other:?}"),
        }
    }
    fn as_arr(&self) -> &[J] {
        match self {
            J::Arr(a) => a,
            _ => &[],
        }
    }
    fn nums(&self) -> Vec<f64> {
        self.as_arr().iter().map(|x| x.as_f64()).collect()
    }
}

struct P<'a> {
    b: &'a [u8],
    i: usize,
    /// Remaining values this parse may produce. A malformed document must not be
    /// able to grow the result without bound; past the budget every further value
    /// is `Null`.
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
        let v = self.value_inner();
        // no arm may consume zero bytes, or a stray character would make an outer
        // loop spin forever and grow its result until the allocator fails
        if self.i == before {
            self.i += 1;
        }
        v
    }
    fn value_inner(&mut self) -> J {
        self.ws();
        if self.i >= self.b.len() {
            return J::Null;
        }
        match self.b[self.i] {
            b'{' => {
                self.i += 1;
                let mut v = vec![];
                loop {
                    self.ws();
                    if self.i >= self.b.len() || self.b[self.i] == b'}'
                        || self.budget == 0
                    {
                        self.i = (self.i + 1).min(self.b.len());
                        break;
                    }
                    let before = self.i;
                    let k = match self.value() {
                        J::Str(s) => s,
                        // JSON keys are strings, so this is a desynchronised read.
                        // The loop stops rather than name it: rendering the value
                        // here could be arbitrarily large, and continuing would
                        // append keys forever.
                        _ => {
                            if std::env::var_os("P434_TRACE").is_some() {
                                eprintln!("[p434] non-string key at byte {before} ({})", self.i);
                            }
                            self.i = self.i.max(before + 1);
                            break;
                        }
                    };
                    self.ws();
                    if self.i < self.b.len() && self.b[self.i] == b':' {
                        self.i += 1;
                    }
                    let val = self.value();
                    v.push((k, val));
                    // a key or value no arm consumed, or an exhausted budget, would
                    // otherwise make this loop append forever
                    if self.i == before || self.budget == 0 {
                        break;
                    }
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
                    if self.i >= self.b.len() || self.b[self.i] == b']' || self.budget == 0 {
                        self.i = (self.i + 1).min(self.b.len());
                        break;
                    }
                    let before = self.i;
                    v.push(self.value());
                    // a character no arm consumes would otherwise loop forever and
                    // grow this vector until the allocator fails
                    if self.i == before || self.budget == 0 {
                        self.i += 1;
                        break;
                    }
                    self.ws();
                    if self.i < self.b.len() && self.b[self.i] == b',' {
                        self.i += 1;
                    }
                }
                if std::env::var_os("P434_TRACE").is_some() && v.len() < 4 {
                    eprintln!("[p434] array closed early with {} values at byte {} of {}", v.len(), self.i, self.b.len());
                }
                J::Arr(v)
            }
            b'"' => {
                self.i += 1;
                let mut s = String::new();
                while self.i < self.b.len() && self.b[self.i] != b'"' {
                    let c = self.b[self.i];
                    if c == b'\\' {
                        self.i += 1;
                        let e = self.b[self.i.min(self.b.len() - 1)];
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
                        s.push_str(std::str::from_utf8(&self.b[start..self.i.min(self.b.len())]).unwrap_or("?"));
                    }
                }
                self.i += 1;
                J::Str(s)
            }
            b't' => {
                // t-r-u-e; advancing four bytes leaves the following delimiter in
                // place for the enclosing loop
                self.i += 4;
                J::Bool(true)
            }
            b'f' => {
                // f-a-l-s-e
                self.i += 5;
                J::Bool(false)
            }
            b'n' => {
                // n-u-l-l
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
                let t = std::str::from_utf8(&self.b[start..self.i]).unwrap_or("");
                J::Num(t.parse().unwrap_or(f64::NAN))
            }
        }
    }
}

fn parse_json(s: &str) -> J {
    // a generous but finite budget: every fixture in this tree is under a hundred
    // thousand values, while a runaway parse would otherwise exhaust memory
    let mut p = P { b: s.as_bytes(), i: 0, budget: 4_000_000 };
    p.value()
}

/// Keys that occur twice inside the same object. A standard parser keeps only the
/// last value for such a key, which would hide the first one from any consumer, so
/// a fixture must not contain one. The scan tracks a stack of key sets, one per
/// open object, and ignores strings' contents.
fn duplicate_keys(s: &str) -> Vec<String> {
    let b = s.as_bytes();
    // one entry per open container: Some(keys) for an object, None for an array, so
    // a key inside an array element is attributed to the object that element holds
    let mut stack: Vec<Option<Vec<String>>> = Vec::new();
    let mut found: Vec<String> = Vec::new();
    let mut in_str = false;
    let mut esc = false;
    let mut cur = String::new();
    let mut i = 0usize;
    while i < b.len() {
        let c = b[i];
        if in_str {
            if esc {
                esc = false;
                cur.push(c as char);
            } else if c == b'\\' {
                esc = true;
            } else if c == b'"' {
                in_str = false;
                let mut j = i + 1;
                while j < b.len() && matches!(b[j], b' ' | b'\t' | b'\r' | b'\n') {
                    j += 1;
                }
                if j < b.len() && b[j] == b':' {
                    if let Some(Some(top)) = stack.last_mut() {
                        if top.contains(&cur) {
                            if !found.contains(&cur) {
                                found.push(cur.clone());
                            }
                        } else {
                            top.push(cur.clone());
                        }
                    }
                }
            } else {
                cur.push(c as char);
            }
            i += 1;
            continue;
        }
        match c {
            b'"' => {
                in_str = true;
                cur.clear();
            }
            b'{' => stack.push(Some(Vec::new())),
            b'[' => stack.push(None),
            b'}' | b']' => {
                stack.pop();
            }
            _ => {}
        }
        i += 1;
    }
    found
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
    fn ints(&self, k: &str) -> Vec<i32> {
        self.get(k)
            .map(|v| v.nums().iter().map(|x| *x as i32).collect())
            .unwrap_or_default()
    }
    fn floats(&self, k: &str) -> Vec<f32> {
        self.get(k)
            .map(|v| v.nums().iter().map(|x| *x as f32).collect())
            .unwrap_or_default()
    }
    fn pairs(&self, k: &str) -> Vec<(f64, f64)> {
        self.get(k)
            .map(|v| {
                v.as_arr()
                    .iter()
                    .map(|d| {
                        let a = d.as_arr();
                        (
                            a.first().map(|x| x.as_f64()).unwrap_or(f64::NAN),
                            a.get(1).map(|x| x.as_f64()).unwrap_or(f64::NAN),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
    fn strs(&self, k: &str) -> Vec<String> {
        self.get(k)
            .map(|v| v.as_arr().iter().map(|x| x.as_str()).collect())
            .unwrap_or_default()
    }
    fn has(&self, k: &str) -> bool {
        self.get(k).is_some()
    }
}

/// A scale as a case-name fragment: integral values without a decimal point, so a
/// `1.0` and a `1` cannot produce two directories for the same capture.
fn scale_tag(s: f32) -> String {
    if s == s.trunc() && s.abs() < 1e6 {
        format!("{}", s as i64)
    } else {
        format!("{s}")
    }
}

fn load_plan(m: &str) -> Vec<Case> {
    let p = PathBuf::from(ROOT).join(format!("docs/ports/{m}-fixtures.json"));
    let j = parse_json(&fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display())));
    j.as_arr()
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
struct P434 {
    pipe_type: i32,
    late_scaling: i32,
    mask_display: i32,
    focus: i32,
    derive_profiles: i32,
    derive_roi: i32,
    use_opencl: i32,
    w: i32,
    h: i32,
    x: i32,
    y: i32,
    scale: f32,
    iscale: f32,
    buf_w: i32,
    buf_h: i32,
    in_channels: i32,
    in_cst: i32,
    work_profile: i32,
    out_profile: i32,
    icc_type: i32,
    icc_filename: *const u8,
    icc_intent: i32,
    cache_entries: i32,
    salt_slot: i32,
    img_w: i32,
    img_h: i32,
    stored_orientation: i32,
    ri_set: i32,
    ri_x: i32,
    ri_y: i32,
    ri_w: i32,
    ri_h: i32,
    ri_scale: f32,
}

impl Default for P434 {
    /// The state a live RGB pipe presents: FULL, 4-channel float RGB in, linear
    /// Rec.2020 work profile, no display flag, no orientation override.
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
            in_cst: 2,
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

impl P434 {
    fn frame(mut self, w: i32, h: i32) -> Self {
        self.w = w;
        self.h = h;
        self.buf_w = w;
        self.buf_h = h;
        self
    }
    fn full(self, w: i32, h: i32) -> Self {
        let mut s = self.frame(w, h);
        s.buf_w = w;
        s.buf_h = h;
        s
    }
    fn scale(mut self, s: f32) -> Self {
        self.scale = s;
        self.iscale = s;
        self
    }
    fn pipe(mut self, t: i32) -> Self {
        self.pipe_type = t;
        self
    }
    fn mask_flags(mut self, f: i32) -> Self {
        self.mask_display = f;
        self
    }
    fn chan(mut self, c: i32) -> Self {
        self.in_channels = c;
        self
    }
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryW(name: *const u16) -> *mut std::ffi::c_void;
    fn GetProcAddress(m: *mut std::ffi::c_void, n: *const u8) -> *mut std::ffi::c_void;
}

type InitExFn = unsafe extern "C" fn(*const u8, *const u8, *const u8, i32) -> i32;
type LoadFn = unsafe extern "C" fn(*const u8) -> i32;
type ApplyXmpFn = unsafe extern "C" fn(i32, *const u8) -> i32;
type AddFn = unsafe extern "C" fn(i32, *const u8) -> i32;
type EnableFn = unsafe extern "C" fn(i32, *const u8, i32) -> i32;
type SetParamFn = unsafe extern "C" fn(i32, *const u8, *const u8, f64) -> i32;
type SetStrFn = unsafe extern "C" fn(i32, *const u8, *const u8, *const u8) -> i32;
type BlobSetFn = unsafe extern "C" fn(i32, *const u8, *const u8, i32) -> i32;
type BlobGetFn = unsafe extern "C" fn(i32, *const u8, *mut u8, i32) -> i32;
type InfoFn = unsafe extern "C" fn(*const u8, *mut f32) -> i32;
type RoiFn = unsafe extern "C" fn(i32, *const u8, *const P434, i32, *mut f32, i32) -> i32;
type CommitFn =
    unsafe extern "C" fn(i32, *const u8, *const P434, *mut u8, i32, *mut f32, i32) -> i32;
type PointsFn =
    unsafe extern "C" fn(i32, *const u8, *const P434, *mut f32, i32, i32, *mut f32, i32) -> i32;
type ProcessFn = unsafe extern "C" fn(
    i32, *const u8, *const P434, *const u8, usize, *mut f32, *mut u8, usize, *mut f32, i32,
) -> i32;
type MaskFn =
    unsafe extern "C" fn(i32, *const u8, *const P434, *const f32, *mut f32, usize, *mut f32, i32) -> i32;
type TilingFn = unsafe extern "C" fn(i32, *const u8, *const P434, *mut f32, i32) -> i32;
type PieceFn =
    unsafe extern "C" fn(i32, *const u8, *const P434, *mut f32, i32, *mut f32, i32) -> i32;
type ProfBytesFn =
    unsafe extern "C" fn(i32, *const u8, *const P434, i32, *mut u8, i32, *mut f32, i32) -> i32;
type HistFn = unsafe extern "C" fn(i32, *const u8, *mut u8, i32, *mut f32, i32) -> i32;
type HistRowFn =
    unsafe extern "C" fn(*const u8, *const u8, i32, i32, i32, *mut u8, i32, *mut f32, i32) -> i32;
type ExifFn = unsafe extern "C" fn(i32) -> i32;
type OrientFn = unsafe extern "C" fn(i32, i32) -> i32;
type GetOrientFn = unsafe extern "C" fn(i32) -> i32;
type SetGeomFn = unsafe extern "C" fn(i32, i32, i32, i32) -> i32;
type LegacyDevFn =
    unsafe extern "C" fn(*const u8, *const u8, i32, i32, i32, *mut u8, i32, *mut f32) -> i32;
type ConfSetFn = unsafe extern "C" fn(*const u8, *const u8, f64, i32) -> i32;
type ConfGetFn = unsafe extern "C" fn(*const u8, *mut u8, usize, *mut f64) -> i32;
type ColorProfFn =
    unsafe extern "C" fn(i32, *const u8, i32, i32, *const u8, i32, i32, *const u8, i32, i32) -> i32;
type InterpFn = unsafe extern "C" fn(*mut f32, i32, *mut u8, usize) -> i32;
type FieldsFn = unsafe extern "C" fn(*const u8, *mut u8, usize) -> i32;
type IccShaperFn =
    unsafe extern "C" fn(*const u8, *const u8, i32, i32, i32, i32, *mut i32) -> i32;
type IccClutFn = unsafe extern "C" fn(*const u8, *const u8, i32, i32, *mut i32) -> i32;
type ClStateFn = unsafe extern "C" fn(*mut f32, i32) -> i32;
type ReloadFn =
    unsafe extern "C" fn(i32, *const u8, *mut u8, i32, *mut f64, i32, *mut f32) -> i32;
type UserCropFn = unsafe extern "C" fn(i32, *mut f32, i32) -> i32;
type SetUserCropFn = unsafe extern "C" fn(i32, *const f32, i32) -> i32;
type ClDevFn = unsafe extern "C" fn(i32, *mut u8, usize) -> i32;
type ProfilesFn = unsafe extern "C" fn(i32, *const u8, *const P434, *mut f32, i32) -> i32;

struct Ext {
    init_ex: InitExFn,
    load: LoadFn,
    apply_xmp: ApplyXmpFn,
    add: AddFn,
    enable: EnableFn,
    set_param: SetParamFn,
    set_str: SetStrFn,
    set_blob: BlobSetFn,
    get_blob: BlobGetFn,
    info: InfoFn,
    roi: RoiFn,
    commit: CommitFn,
    points: PointsFn,
    process: ProcessFn,
    mask: MaskFn,
    tiling: TilingFn,
    piece: PieceFn,
    prof_bytes: ProfBytesFn,
    hist: HistFn,
    hist_row: HistRowFn,
    exif: ExifFn,
    set_orient: OrientFn,
    set_geom: SetGeomFn,
    get_orient: GetOrientFn,
    legacy_dev: LegacyDevFn,
    conf_set: ConfSetFn,
    conf_get: ConfGetFn,
    color_profiles: ColorProfFn,
    interp: InterpFn,
    fields: FieldsFn,
    icc_shaper: IccShaperFn,
    icc_clut: IccClutFn,
    cl_state: ClStateFn,
    cl_dev: ClDevFn,
    reload: ReloadFn,
    get_usercrop: UserCropFn,
    set_usercrop: SetUserCropFn,
    profiles: ProfilesFn,
    last: unsafe extern "C" fn() -> *const u8,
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
            apply_xmp: std::mem::transmute(sym("dtb_apply_xmp")),
            add: std::mem::transmute(sym("dtb_add_module")),
            enable: std::mem::transmute(sym("dtb_set_enabled")),
            set_param: std::mem::transmute(sym("dtb_set_param")),
            set_str: std::mem::transmute(sym("dtb_set_param_str")),
            set_blob: std::mem::transmute(sym("dtb_set_params_blob")),
            get_blob: std::mem::transmute(sym("dtb_get_params_blob")),
            info: std::mem::transmute(sym("dtb_module_info")),
            roi: std::mem::transmute(sym("dtb_p434_roi")),
            commit: std::mem::transmute(sym("dtb_p434_commit")),
            points: std::mem::transmute(sym("dtb_p434_points")),
            process: std::mem::transmute(sym("dtb_p434_process")),
            mask: std::mem::transmute(sym("dtb_p434_mask")),
            tiling: std::mem::transmute(sym("dtb_p434_tiling")),
            piece: std::mem::transmute(sym("dtb_p434_piece_profile")),
            prof_bytes: std::mem::transmute(sym("dtb_p434_profile_bytes")),
            hist: std::mem::transmute(sym("dtb_p434_history")),
            hist_row: std::mem::transmute(sym("dtb_p434_history_row")),
            exif: std::mem::transmute(sym("dtb_p434_exif_bits")),
            set_orient: std::mem::transmute(sym("dtb_p434_set_orientation")),
            set_geom: std::mem::transmute(sym("dtb_p434_set_image_geom")),
            get_orient: std::mem::transmute(sym("dtb_p434_get_orientation")),
            legacy_dev: std::mem::transmute(sym("dtb_legacy_params_dev")),
            conf_set: std::mem::transmute(sym("dtb_conf_set")),
            conf_get: std::mem::transmute(sym("dtb_conf_get")),
            color_profiles: std::mem::transmute(sym("dtb_p434_color_profiles")),
            interp: std::mem::transmute(sym("dtb_p434_interpolator")),
            fields: std::mem::transmute(sym("dtb_p434_fields")),
            icc_shaper: std::mem::transmute(sym("dtb_p434_write_matrix_shaper_icc")),
            icc_clut: std::mem::transmute(sym("dtb_p434_write_clut_icc")),
            cl_state: std::mem::transmute(sym("dtb_opencl_state")),
            cl_dev: std::mem::transmute(sym("dtb_opencl_device")),
            reload: std::mem::transmute(sym("dtb_reload_defaults")),
            get_usercrop: std::mem::transmute(sym("dtb_p434_get_usercrop")),
            set_usercrop: std::mem::transmute(sym("dtb_p434_set_usercrop")),
            profiles: std::mem::transmute(sym("dtb_pipe_profiles")),
            last: std::mem::transmute(sym("dtb_last_error")),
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

fn cs(s: &str) -> std::ffi::CString {
    std::ffi::CString::new(s).unwrap()
}

// ---------------- formatting helpers ----------------
fn fbits(x: f32) -> String {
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

/// A bare f32 as JSON: finite values as numbers, everything else as its class.
/// The fixtures must stay strict JSON (no NaN/Infinity literals), so a special is
/// written as a string with its bit pattern in a sibling `_bits` object when the
/// caller groups them; here it is the compact form used for scalars.
fn num(x: f32) -> String {
    if x.is_nan() {
        "\"NaN\"".into()
    } else if x.is_infinite() {
        if x > 0.0 { "\"+Inf\"".into() } else { "\"-Inf\"".into() }
    } else if x == 0.0 && x.is_sign_negative() {
        "\"-0\"".into()
    } else if x.fract() == 0.0 && x.abs() < 1e15 {
        format!("{x:.1}")
    } else {
        format!("{x:?}")
    }
}

fn numf(x: f64) -> String {
    if x.is_nan() {
        "\"NaN\"".into()
    } else if x.is_infinite() {
        if x > 0.0 { "\"+Inf\"".into() } else { "\"-Inf\"".into() }
    } else if x.fract() == 0.0 && x.abs() < 1e15 {
        format!("{x:.1}")
    } else {
        format!("{x:?}")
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

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// The 256-bucket histogram of a byte buffer, so an exact byte comparison has a
/// compact form beside the raw `.bin` file.
fn byte_census(b: &[u8]) -> String {
    let mut hist = [0u32; 256];
    for x in b {
        hist[*x as usize] += 1;
    }
    let parts: Vec<String> = hist
        .iter()
        .enumerate()
        .filter(|(_, n)| **n > 0)
        .map(|(v, n)| format!("\"{v}\": {n}"))
        .collect();
    format!("{{{}}}", parts.join(", "))
}

fn bytes_of(buf: &[f32]) -> Vec<u8> {
    buf.iter().flat_map(|x| x.to_le_bytes()).collect()
}

fn f32s(d: &[u8]) -> Vec<f32> {
    d.chunks_exact(4)
        .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect()
}

/// Exceptional-value census by class, with signed zero counted separately
/// (`classify` in p422; the dossiers ask for the class, not a tolerance).
fn classify(buf: &[f32]) -> String {
    let (mut nan, mut pinf, mut ninf, mut nzero, mut pzero) = (0usize, 0usize, 0usize, 0usize, 0usize);
    let (mut mn, mut mx) = (f32::INFINITY, f32::NEG_INFINITY);
    for x in buf {
        if x.is_nan() {
            nan += 1;
        } else if x.is_infinite() {
            if *x > 0.0 { pinf += 1 } else { ninf += 1 }
        } else {
            if *x == 0.0 {
                if x.is_sign_negative() { nzero += 1 } else { pzero += 1 }
            }
            if *x < mn { mn = *x }
            if *x > mx { mx = *x }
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

/// Every bit pattern of a buffer as hex, for an exact-comparison file. Written to
/// a `.out.f32`/`.out.bin` sibling rather than the JSON, which stays readable.
fn bits_json(buf: &[f32]) -> String {
    let mut s = String::from("[");
    for (i, x) in buf.iter().enumerate() {
        if i > 0 {
            s.push_str(", ");
        }
        let _ = write!(s, "\"0x{:08x}\"", x.to_bits());
    }
    s.push(']');
    s
}

// ---------------- pixel buffers ----------------
/// Coordinate- and lane-coded RGBA f32: every lane's value encodes its own x, y,
/// channel and origin so a misplaced sample is visible in the fixture, with
/// specials placed where a case asks for them.
fn coded_rgba(w: usize, h: usize, origin: (i32, i32)) -> Vec<f32> {
    let mut px = vec![0f32; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let o = (y * w + x) * 4;
            let gx = origin.0 + x as i32;
            let gy = origin.1 + y as i32;
            for c in 0..4 {
                // 0.5 + (x*4 + c)/512 + y/4096: distinct per lane, monotone in
                // both axes, and exactly representable as f32 at these sizes
                px[o + c] = 0.5 + (x * 4 + c) as f32 / 512.0 + y as f32 / 4096.0
                    + (gx as f32) / 65536.0 + (gy as f32) / 1048576.0;
            }
        }
    }
    px
}

/// The same coding in one lane (masks), with the value kept in [0.05, 0.95].
fn coded_mask(w: usize, h: usize) -> Vec<f32> {
    let mut px = vec![0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            px[y * w + x] = 0.05 + (x % 17) as f32 / 32.0 + (y % 13) as f32 / 64.0;
        }
    }
    px
}

fn px_value(v: &J) -> f32 {
    match v {
        J::Num(n) => *n as f32,
        J::Str(s) => match s.as_str() {
            "NaN" => f32::NAN,
            "+Inf" => f32::INFINITY,
            "-Inf" => f32::NEG_INFINITY,
            "-0" => -0.0,
            other => other.parse().unwrap_or(f32::NAN),
        },
        J::Bool(b) => *b as i32 as f32,
        other => panic!("bad pixel {other:?}"),
    }
}

// ---------------- fixture writer ----------------
struct Fix {
    module: String,
    version: u32,
    image: String,
    case: String,
    tap: String,
    note: String,
    extra: String,
}

/// A case name as a filesystem-safe stem: a plan name like "0/1 hard edge" would
/// otherwise become a path separator and the write would land somewhere else (or
/// fail), so every reserved character and every space becomes a dash or underscore.
fn safe_stem(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            ' ' => '_',
            c if (c as u32) < 0x20 => '_',
            c => c,
        })
        .collect()
}

fn write_fix(dir: &PathBuf, f: &Fix, files: &[(&str, Vec<u8>)]) {
    fs::create_dir_all(dir).unwrap();
    let stem = safe_stem(&f.case);
    for (sfx, data) in files {
        fs::write(dir.join(format!("{stem}.{sfx}")), data).unwrap();
    }
    let values = files
        .iter()
        .find(|(s, _)| *s == "out.f32")
        .map(|(_, d)| classify(&f32s(d)))
        .unwrap_or_else(|| "\"none\"".into());
    let json = format!(
        "{{\n  \"module\": \"{}\",\n  \"module_version\": {},\n  \"image\": \"{}\",\n  \
         \"case\": \"{}\",\n  \"tap\": {},\n  \"note\": {},\n  \"out_values\": {},\n  \
         {}\n}}\n",
        f.module, f.version, f.image, f.case, quote(&f.tap), quote(&f.note), values, f.extra
    );
    fs::write(dir.join(format!("{stem}.json")), json).unwrap();
}

// ---------------- probe helpers ----------------
const INFO: usize = 40;

struct Roi {
    in_x: i32,
    in_y: i32,
    in_w: i32,
    in_h: i32,
    in_scale: f32,
    out_x: i32,
    out_y: i32,
    out_w: i32,
    out_h: i32,
    out_scale: f32,
    derived_x: i32,
    derived_y: i32,
    derived_w: i32,
    derived_h: i32,
    derived_scale: f32,
    enabled: bool,
    cl_ready: bool,
    pipe_type: i32,
    colors: i32,
    buf_in_w: i32,
    buf_in_h: i32,
    buf_out_w: i32,
    buf_out_h: i32,
}

fn bitf(v: f32) -> f32 {
    // the bridge reports a scale as its exact f32 bits in a float slot
    f32::from_bits(v.to_bits())
}

fn roi_of(info: &[f32; INFO]) -> Roi {
    Roi {
        in_x: info[0] as i32,
        in_y: info[1] as i32,
        in_w: info[2] as i32,
        in_h: info[3] as i32,
        in_scale: info[4],
        out_x: info[5] as i32,
        out_y: info[6] as i32,
        out_w: info[7] as i32,
        out_h: info[8] as i32,
        out_scale: info[9],
        derived_x: info[10] as i32,
        derived_y: info[11] as i32,
        derived_w: info[12] as i32,
        derived_h: info[13] as i32,
        derived_scale: info[14],
        enabled: info[15] > 0.5,
        cl_ready: info[16] > 0.5,
        pipe_type: info[17] as i32,
        colors: info[18] as i32,
        buf_in_w: info[19] as i32,
        buf_in_h: info[20] as i32,
        buf_out_w: info[21] as i32,
        buf_out_h: info[22] as i32,
    }
}

/// The ROI outcome as a bare JSON object, for use where a value is expected.
fn roi_obj(r: &Roi) -> String {
    format!(
        "{{\"roi_in\": {{\"x\": {}, \"y\": {}, \"w\": {}, \"h\": {}, \"scale\": {}}}, \
         \"roi_out\": {{\"x\": {}, \"y\": {}, \"w\": {}, \"h\": {}, \"scale\": {}}}, \
         \"derived_roi_in\": {}, \"enabled\": {}, \"process_cl_ready\": {}, \
         \"pipe_type\": {}, \"colors\": {}, \"buf_in_wh\": [{}, {}], \"buf_out_wh\": [{}, {}]}}",
        r.in_x,
        r.in_y,
        r.in_w,
        r.in_h,
        fbits(r.in_scale),
        r.out_x,
        r.out_y,
        r.out_w,
        r.out_h,
        fbits(r.out_scale),
        if r.derived_w == 0 && r.derived_h == 0 && r.derived_x == 0 && r.derived_y == 0 {
            "null".to_string()
        } else {
            format!(
                "{{\"x\": {}, \"y\": {}, \"w\": {}, \"h\": {}, \"scale\": {}}}",
                r.derived_x,
                r.derived_y,
                r.derived_w,
                r.derived_h,
                fbits(r.derived_scale)
            )
        },
        r.enabled,
        r.cl_ready,
        r.pipe_type,
        r.colors,
        r.buf_in_w,
        r.buf_in_h,
        r.buf_out_w,
        r.buf_out_h
    )
}

/// The same ROI outcome with its key, for inlining into a composed JSON object.
fn roi_keyed(r: &Roi) -> String {
    format!("\"roi\": {}", roi_obj(r))
}

/// The bare ROI object, for a value position inside a row.
fn roi_json(r: &Roi) -> String {
    roi_obj(r)
}

fn do_roi(ext: &Ext, id: i32, m: &str, cfg: &P434, mode: i32) -> Result<Roi, String> {
    let cm = cs(m);
    let mut info = [0f32; INFO];
    let rc = unsafe { (ext.roi)(id, cm.as_ptr() as *const u8, cfg, mode, info.as_mut_ptr(), INFO as i32) };
    if rc != 0 {
        return Err(format!("roi mode {mode}: {}", last_error(ext)));
    }
    Ok(roi_of(&info))
}

struct Commit {
    bytes: Vec<u8>,
    enabled: bool,
    cl_ready: bool,
    iop_order: i32,
    in_cst: i32,
    out_cst: i32,
    colors: i32,
    out_ch: i32,
    out_u16: bool,
    out_cst_dsc: i32,
}

fn do_commit(ext: &Ext, id: i32, m: &str, cfg: &P434, nbytes: usize) -> Result<Commit, String> {
    let cm = cs(m);
    let mut buf = vec![0u8; nbytes.max(1)];
    let mut info = [0f32; INFO];
    let rc = unsafe {
        (ext.commit)(
            id,
            cm.as_ptr() as *const u8,
            cfg,
            buf.as_mut_ptr(),
            nbytes as i32,
            info.as_mut_ptr(),
            INFO as i32,
        )
    };
    if rc != 0 {
        return Err(format!("commit: {}", last_error(ext)));
    }
    Ok(Commit {
        bytes: buf[..nbytes].to_vec(),
        enabled: info[0] > 0.5,
        cl_ready: info[1] > 0.5,
        iop_order: info[2] as i32,
        in_cst: info[3] as i32,
        out_cst: info[4] as i32,
        colors: info[5] as i32,
        out_ch: info[6] as i32,
        out_u16: info[7] > 0.5,
        out_cst_dsc: info[8] as i32,
    })
}

/// The commit outcome as a keyed fragment, for the same reason as `proc_json`.
fn commit_json(c: &Commit) -> String {
    format!(
        "\"commit\": {{\"enabled\": {}, \"process_cl_ready\": {}, \"iop_order\": {}, \
         \"input_cst\": {}, \"output_cst\": {}, \"colors\": {}, \"dsc_out_channels\": {}, \
         \"dsc_out_uint16\": {}, \"dsc_out_cst\": {}}}",
        c.enabled, c.cl_ready, c.iop_order, c.in_cst, c.out_cst, c.colors, c.out_ch, c.out_u16,
        c.out_cst_dsc
    )
}

/// The committed piece bytes on their own, so a captured piece stays readable in
/// the JSON without the outcome fields around it.
fn commit_hex_json(c: &Commit) -> String {
    format!("\"commit_data_hex\": \"{}\"", hex(&c.bytes))
}

struct Proc {
    roi: Roi,
    ran_gpu: bool,
    cl_error: i32,
    device: i32,
    piece_enabled: bool,
    cache_invalidated: bool,
    out_ch: i32,
    in_w: i32,
    in_h: i32,
    /// Whether the case asked for the device path; a case that asked and did not
    /// get it is a recorded failure, not a quiet CPU capture.
    cl_requested: bool,
}

/// The ROI block of a process call. The bridge leaves the third rectangle absent
/// there (the process has no "derived" roi), and it fills that slot with a
/// placeholder, so this clears it rather than reporting the placeholder as geometry.
fn roi_only(info: &[f32; INFO]) -> Roi {
    let mut r = roi_of(info);
    r.derived_x = 0;
    r.derived_y = 0;
    r.derived_w = 0;
    r.derived_h = 0;
    r.derived_scale = 0.0;
    r
}

fn do_process(
    ext: &Ext,
    id: i32,
    m: &str,
    cfg: &P434,
    input: &[f32],
    bytes_out: bool,
    out_wh: (i32, i32),
) -> Result<(Proc, Vec<f32>, Vec<u8>), String> {
    let cm = cs(m);
    let mut info = [0f32; INFO];
    let mut out_f = vec![0f32; (out_wh.0 as usize * out_wh.1 as usize * 4).max(4)];
    let mut out_b = vec![0u8; (out_wh.0 as usize * out_wh.1 as usize * 4).max(4)];
    let in_bytes = input.len() * 4;
    let (fp, bp, cap) = if bytes_out {
        (std::ptr::null_mut(), out_b.as_mut_ptr(), out_b.len())
    } else {
        (out_f.as_mut_ptr(), std::ptr::null_mut(), out_f.len() * 4)
    };
    let rc = unsafe {
        (ext.process)(
            id,
            cm.as_ptr() as *const u8,
            cfg,
            input.as_ptr() as *const u8,
            in_bytes,
            fp,
            bp,
            cap,
            info.as_mut_ptr(),
            INFO as i32,
        )
    };
    if rc != 0 {
        return Err(format!("process: {}", last_error(ext)));
    }
    let p = Proc {
        // the process call reports only the ROI block as geometry (info[0..15)),
        // because its slots from 15 on carry the process outcome instead
        roi: roi_only(&info),
        ran_gpu: info[15] > 0.5,
        cl_error: info[16] as i32,
        device: info[17] as i32,
        piece_enabled: info[18] > 0.5,
        cache_invalidated: info[19] > 0.5,
        out_ch: info[20] as i32,
        in_w: info[21] as i32,
        in_h: info[22] as i32,
        cl_requested: info[23] > 0.5,
    };
    // the module writes its own roi_out, which derive_roi may have changed from
    // the requested rectangle; the fixture must carry exactly what was written
    let written = (p.roi.out_w.max(0) as usize) * (p.roi.out_h.max(0) as usize);
    if bytes_out {
        out_b.truncate((written * 4).min(out_b.len()));
    } else {
        out_f.truncate((written * 4).min(out_f.len()));
    }
    Ok((p, out_f, out_b))
}

/// The buffer trimmed to the pixels the module actually wrote: the bridge sizes
/// its arrays for the requested rectangle, while a module that negotiated a
/// different one fills only its own.
fn trim_f32(buf: &[f32], n: usize) -> Vec<f32> {
    buf[..n.min(buf.len())].to_vec()
}

fn trim_u8(buf: &[u8], n: usize) -> Vec<u8> {
    buf[..n.min(buf.len())].to_vec()
}

/// The process outcome as a keyed fragment: every caller that inlines this into a
/// JSON object is composing one object, so the key comes with it.
fn proc_json(p: &Proc) -> String {
    format!(
        "\"process\": {{\"roi_in\": {{\"x\": {}, \"y\": {}, \"w\": {}, \"h\": {}, \"scale\": {}}}, \
         \"roi_out\": {{\"x\": {}, \"y\": {}, \"w\": {}, \"h\": {}, \"scale\": {}}}, \
         \"backend\": {}, \"ran_on_gpu\": {}, \"cl_error\": {}, \"device\": {}, \
         \"piece_enabled\": {}, \"input_cache_invalidated\": {}, \"out_channels\": {}, \
         \"supplied_input_wh\": [{}, {}], \"opencl_requested\": {}}}",
        p.roi.in_x,
        p.roi.in_y,
        p.roi.in_w,
        p.roi.in_h,
        fbits(p.roi.in_scale),
        p.roi.out_x,
        p.roi.out_y,
        p.roi.out_w,
        p.roi.out_h,
        fbits(p.roi.out_scale),
        quote(if p.ran_gpu {
            "OpenCL"
        } else if p.cl_requested {
            "CPU (OpenCL requested, did not run)"
        } else {
            "CPU"
        }),
        p.ran_gpu,
        p.cl_error,
        p.device,
        p.piece_enabled,
        p.cache_invalidated,
        p.out_ch,
        p.in_w,
        p.in_h,
        p.cl_requested
    )
}

fn do_mask(
    ext: &Ext,
    id: i32,
    m: &str,
    cfg: &P434,
    input: &[f32],
    out_wh: (i32, i32),
) -> Result<(Roi, Vec<f32>), String> {
    let cm = cs(m);
    let mut info = [0f32; INFO];
    let mut out = vec![0f32; (out_wh.0 as usize * out_wh.1 as usize).max(4)];
    let rc = unsafe {
        (ext.mask)(
            id,
            cm.as_ptr() as *const u8,
            cfg,
            input.as_ptr(),
            out.as_mut_ptr(),
            out.len() * 4,
            info.as_mut_ptr(),
            INFO as i32,
        )
    };
    if rc != 0 {
        return Err(format!("distort_mask: {}", last_error(ext)));
    }
    let r = roi_of(&info);
    let written = (r.out_w.max(0) as usize) * (r.out_h.max(0) as usize);
    let mut out = out;
    out.truncate(written.min(out.len()));
    Ok((r, out))
}

fn do_tiling(ext: &Ext, id: i32, m: &str, cfg: &P434) -> Result<[f32; 7], String> {
    let cm = cs(m);
    let mut info = [0f32; INFO];
    let rc = unsafe { (ext.tiling)(id, cm.as_ptr() as *const u8, cfg, info.as_mut_ptr(), INFO as i32) };
    if rc != 0 {
        return Err(format!("tiling: {}", last_error(ext)));
    }
    Ok([info[0], info[1], info[2], info[3], info[4], info[5], info[6]])
}

fn tiling_json(t: &[f32; 7]) -> String {
    format!(
        "{{\"factor\": {}, \"factor_cl\": {}, \"maxbuf\": {}, \"maxbuf_cl\": {}, \
         \"overhead\": {}, \"overlap\": {}, \"align\": {}}}",
        num(t[0]),
        num(t[1]),
        num(t[2]),
        num(t[3]),
        num(t[4]),
        num(t[5]),
        num(t[6])
    )
}

fn do_points(
    ext: &Ext,
    id: i32,
    m: &str,
    cfg: &P434,
    pts: &mut [f32],
    dir: i32,
) -> Result<bool, String> {
    let cm = cs(m);
    let mut info = [0f32; 4];
    let n = pts.len() / 2;
    let rc = unsafe {
        (ext.points)(
            id,
            cm.as_ptr() as *const u8,
            cfg,
            pts.as_mut_ptr(),
            n as i32,
            dir,
            info.as_mut_ptr(),
            4,
        )
    };
    if rc != 0 {
        return Err(format!("distort dir {dir}: {}", last_error(ext)));
    }
    Ok(info[0] > 0.5)
}

fn module_version(ext: &Ext, m: &str) -> u32 {
    let mut info = [0f32; 4];
    let cm = cs(m);
    let rc = unsafe { (ext.info)(cm.as_ptr() as *const u8, info.as_mut_ptr()) };
    assert_eq!(rc, 0, "module_info {m}: {}", last_error(ext));
    info[0] as u32
}

fn module_params_size(ext: &Ext, m: &str) -> usize {
    let mut info = [0f32; 4];
    let cm = cs(m);
    let rc = unsafe { (ext.info)(cm.as_ptr() as *const u8, info.as_mut_ptr()) };
    assert_eq!(rc, 0, "module_info {m}");
    info[1] as usize
}

fn set_param(ext: &Ext, id: i32, m: &str, field: &str, v: f64) -> Result<(), String> {
    let cm = cs(m);
    let cf = cs(field);
    let rc = unsafe { (ext.set_param)(id, cm.as_ptr() as *const u8, cf.as_ptr() as *const u8, v) };
    if rc != 0 {
        return Err(format!("{m}.{field}: {}", last_error(ext)));
    }
    Ok(())
}

fn set_str(ext: &Ext, id: i32, m: &str, field: &str, v: &str) -> Result<(), String> {
    let cm = cs(m);
    let cf = cs(field);
    let cv = cs(v);
    let rc = unsafe {
        (ext.set_str)(id, cm.as_ptr() as *const u8, cf.as_ptr() as *const u8, cv.as_ptr() as *const u8)
    };
    if rc != 0 {
        return Err(format!("{m}.{field}: {}", last_error(ext)));
    }
    Ok(())
}

fn set_params_blob(ext: &Ext, id: i32, m: &str, bytes: &[u8]) -> Result<(), String> {
    let cm = cs(m);
    let rc = unsafe {
        (ext.set_blob)(id, cm.as_ptr() as *const u8, bytes.as_ptr(), bytes.len() as i32)
    };
    if rc != 0 {
        return Err(format!("{m} params blob: {}", last_error(ext)));
    }
    Ok(())
}

fn get_params_blob(ext: &Ext, id: i32, m: &str, n: usize) -> Result<Vec<u8>, String> {
    let cm = cs(m);
    let mut b = vec![0u8; n];
    let rc = unsafe { (ext.get_blob)(id, cm.as_ptr() as *const u8, b.as_mut_ptr(), n as i32) };
    if rc != 0 {
        return Err(format!("{m} read params: {}", last_error(ext)));
    }
    Ok(b)
}

fn table_json(head: &str, rows: &[String]) -> String {
    format!("{head}, \"probes\": [\n    {}\n  ]", rows.join(",\n    "))
}

/// Hex of `bytes` as a JSON string when `cond`, else an empty string. Borrowed
/// temporaries cannot satisfy `quote`, so every hex field goes through this.
fn qhex(bytes: &[u8], cond: bool) -> String {
    if cond { quote(&hex(bytes)) } else { quote("") }
}

// ---------------- flip ----------------
/// flip's params are one i32 orientation; its piece data is the committed
/// orientation. The cases name dimensions, planes and taps, so the harness walks
/// the plan's own arrays rather than a fixed list.
fn flip_params(orientation: i32) -> Vec<u8> {
    orientation.to_le_bytes().to_vec()
}

fn set_flip(ext: &Ext, id: i32, orientation: i32) -> Result<(), String> {
    set_params_blob(ext, id, "flip", &flip_params(orientation))
}

/// What flip's commit produced: the orientation it stored, from the piece.
fn flip_committed(ext: &Ext, id: i32, cfg: &P434) -> Result<i32, String> {
    let c = do_commit(ext, id, "flip", cfg, 4)?;
    if c.bytes.len() < 4 {
        return Err("flip piece is shorter than 4 bytes".into());
    }
    Ok(i32::from_le_bytes([c.bytes[0], c.bytes[1], c.bytes[2], c.bytes[3]]))
}

/// `orientation-all-eight`: every orientation value on every planned dimension,
/// RGBA and a one-lane mask, comparing the pixel permutation to the module's own
/// ROI numbers. A flip only permutes, so the fixture asserts exact bits.
fn capture_flip_orientations(
    ext: &Ext,
    id: i32,
    c: &Case,
    dir: &PathBuf,
    ver: u32,
) -> Result<usize, String> {
    let orients: Vec<i32> = c.get("orientation_values").map(|v| v.nums().iter().map(|x| *x as i32).collect()).unwrap_or_default();
    let dims: Vec<(i32, i32)> = c
        .get("dimensions")
        .map(|v| v.as_arr().iter().map(|d| (d.as_arr()[0].as_i64() as i32, d.as_arr()[1].as_i64() as i32)).collect())
        .unwrap_or_default();
    let mut rows = vec![];
    let mut n = 0usize;
    for &o in &orients {
        set_flip(ext, id, o)?;
        for &(w, h) in &dims {
            if w <= 0 || h <= 0 {
                continue;
            }
            // the piece for the whole frame; the pipe then asks for the same rect
            let cfg = P434::default().full(w, h);
            let commit = do_commit(ext, id, "flip", &cfg, 4)?;
            let stored = i32::from_le_bytes([commit.bytes[0], commit.bytes[1], commit.bytes[2], commit.bytes[3]]);
            // the requested output is the swapped rectangle when the swap bit is set
            let swapped = stored & 4 != 0;
            let (ow, oh) = if swapped { (h, w) } else { (w, h) };
            let proc_cfg = P434 {
                w: ow,
                h: oh,
                x: 0,
                y: 0,
                ri_set: 1,
                ri_x: 0,
                ri_y: 0,
                ri_w: w,
                ri_h: h,
                ri_scale: 1.0,
                ..P434::default()
            };
            let px = coded_rgba(w as usize, h as usize, (0, 0));
            let case = format!("orientation-all-eight_o{o}y_{w}x{h}");
            let (p, out, _) = do_process(ext, id, "flip", &proc_cfg, &px, false, (ow, oh))?;
            // the mask has one lane, and flip's distort_mask is the same
            // permutation on it
            let mask_in = coded_mask(w as usize, h as usize);
            let (_, mask_out) = do_mask(ext, id, "flip", &proc_cfg, &mask_in, (ow, oh))?;
            let extra = format!(
                "{}, \"requested_orientation\": {}, \"stored_orientation\": {}, \
                 \"identity_copy\": {}, {}, {}",
                proc_json(&p),
                o,
                stored,
                stored == 0,
                commit_json(&commit),
                commit_hex_json(&commit)
            );
            let f = Fix {
                module: "flip".into(),
                version: ver,
                image: "synthetic".into(),
                case: case.clone(),
                tap: "process() + distort_mask() directly; piece from commit_params".into(),
                note: c.note.clone(),
                extra,
            };
            write_fix(
                dir,
                &f,
                &[
                    ("in.f32", bytes_of(&px)),
                    ("out.f32", bytes_of(&out)),
                    ("mask_in.f32", bytes_of(&mask_in)),
                    ("mask_out.f32", bytes_of(&mask_out)),
                ],
            );
            rows.push(format!(
                "{{\"orientation\": {o}, \"dims\": [{w}, {h}], \"case\": {}}}",
                quote(&case)
            ));
            n += 1;
        }
    }
    Ok(n)
}

/// `auto-and-explicit-overrides`: decode every EXIF code through the image's own
/// mapping, then commit AUTO against each stored orientation, and each explicit
/// value. The two are separate oracles and are recorded side by side.
fn capture_flip_auto(
    ext: &Ext,
    id: i32,
    c: &Case,
    dir: &PathBuf,
    ver: u32,
) -> Result<usize, String> {
    let orients: Vec<i32> = c.get("orientation_values").map(|v| v.nums().iter().map(|x| *x as i32).collect()).unwrap_or_default();
    let exif: Vec<i32> = c.get("exif_codes").map(|v| v.nums().iter().map(|x| *x as i32).collect()).unwrap_or_default();
    let stored: Vec<i32> = c
        .get("stored_image_orientations")
        .map(|v| v.nums().iter().map(|x| *x as i32).collect())
        .unwrap_or_default();
    // EXIF decoding is a pure function of the code
    let mut exif_rows = vec![];
    for &e in &exif {
        let bits = unsafe { (ext.exif)(e) };
        exif_rows.push(format!("{{\"exif\": {e}, \"flip_bits\": {bits}}}"));
    }
    let (w, h) = (7i32, 5i32);
    let mut rows = vec![];
    let mut n = 0usize;
    // AUTO (-1) resolved against each stored orientation: the commit reads the
    // image, so the image's stored value is the input that matters
    for &s in &stored {
        unsafe { (ext.set_orient)(id, s) };
        let cfg = P434::default().full(w, h);
        set_flip(ext, id, -1)?;
        let stored_piece = flip_committed(ext, id, &cfg)?;
        let enabled_auto = do_commit(ext, id, "flip", &cfg, 4)?.enabled;
        rows.push(format!(
            "{{\"stored\": {s}, \"requested\": \"AUTO\", \"committed\": {stored_piece}, \
             \"enabled\": {enabled_auto}}}"
        ));
        // and each explicit override against the same stored orientation
        for &o in &orients {
            set_flip(ext, id, o)?;
            let got = flip_committed(ext, id, &cfg)?;
            rows.push(format!(
                "{{\"stored\": {s}, \"requested\": {o}, \"committed\": {got}}}"
            ));
            n += 1;
        }
        n += 1;
    }
    // leave the image with no recorded orientation for the other cases
    unsafe { (ext.set_orient)(id, -1) };
    let extra = table_json(
        &format!(
            "\"image_orientation_after\": {}, \"dims\": [{w}, {h}], \"exif_decoding\": [{}]",
            unsafe { (ext.get_orient)(id) },
            exif_rows.join(", ")
        ),
        &rows,
    );
    let f = Fix {
        module: "flip".into(),
        version: ver,
        image: "synthetic".into(),
        case: c.name.clone(),
        tap: "commit_params only: AUTO vs explicit, per stored image orientation".into(),
        note: c.note.clone(),
        extra,
    };
    write_fix(dir, &f, &[]);
    Ok(n)
}

/// An XMP with one history row for `module`. Kept for reference: the sidecar
/// reader needs a complete darktable XMP (an iop order list and the rest), so the
/// row decisions are driven through `dtb_p434_history_row` instead.
#[allow(dead_code)]
fn xmp_one(module: &str, version: i32, params: &[u8], enabled: bool) -> String {
    let b64 = b64(params);
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <x:xmpmeta xmlns:x=\"adobe:ns:meta/\" x:xmptk=\"LUMINEXIS p434\">\n\
          <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n\
           <rdf:Description rdf:about=\"\" xmlns:darktable=\"http://darktable.sf.net/\"\n\
            darktable:xmp_version=\"5\" darktable:raw_params=\"0\" \
         darktable:auto_presets_applied=\"0\" darktable:history_end=\"1\">\n\
            <darktable:history><rdf:Seq><rdf:li darktable:num=\"0\" \
         darktable:operation=\"{module}\" darktable:enabled=\"{}\" \
         darktable:modversion=\"{version}\" darktable:params=\"{b64}\" \
         darktable:multi_name=\"\" darktable:multi_name_hand_edited=\"0\" \
         darktable:multi_priority=\"0\" darktable:blendop_version=\"14\" \
         darktable:blendop_params=\"gz11eJxjYGBgkGAAgRNODESDBnsIHll8ALZBGQQ=\"/></rdf:Seq></darktable:history>\n\
           </rdf:Description>\n\
          </rdf:RDF>\n\
         </x:xmpmeta>\n",
        if enabled { 1 } else { 0 }
    )
}

fn b64(b: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut o = String::new();
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        o.push(T[(n >> 18) as usize & 63] as char);
        o.push(T[(n >> 12) as usize & 63] as char);
        o.push(if c.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        o.push(if c.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    o
}

/// `legacy-v1`: the complete composition table plus the no-image preset path, and
/// the framework's repair of a disabled migrated row, driven through a real XMP.
fn capture_flip_legacy(
    ext: &Ext,
    id: i32,
    c: &Case,
    dir: &PathBuf,
    ver: u32,
) -> Result<usize, String> {
    let versions: Vec<i32> = c.get("versions").map(|v| v.nums().iter().map(|x| *x as i32).collect()).unwrap_or_default();
    let orients: Vec<i32> = c.get("orientation_values").map(|v| v.nums().iter().map(|x| *x as i32).collect()).unwrap_or_default();
    // `image_contexts` names the image state each v1 row is migrated against. The
    // plan asks for the complete 8x8 composition, so "stored 0–7" is the whole
    // range rather than a single representative: every user transform against every
    // raw orientation is the table flip's merge_two_orientations defines.
    let storeds: Vec<i32> = c
        .get("image_contexts")
        .map(|v| {
            let mut out: Vec<i32> = vec![];
            for x in v.as_arr() {
                match x.as_str().as_str() {
                    "none" => out.push(-9999),
                    "stored -1" => out.push(-1),
                    s if s.starts_with("stored 0") => out.extend(0..=7),
                    _ => out.push(0),
                }
            }
            out
        })
        .unwrap_or_default();
    let mut rows = vec![];
    let mut n = 0usize;
    // the module's own version, so "the current version" and "a version it never
    // had" are both named by the plan rather than assumed here
    let current = module_version(ext, "flip") as i32;
    for &v in &versions {
        for &o in &orients {
            if v == 0 || v > current {
                // a direct request for a version this module never had: the
                // module's own rejection, not the framework's version gate
                let mut out = vec![0u8; 4096];
                let mut info = [0f32; 8];
                let cm = cs("flip");
                let packed = flip_params(o);
                let rc = unsafe {
                    (ext.legacy_dev)(
                        cm.as_ptr() as *const u8,
                        packed.as_ptr(),
                        packed.len() as i32,
                        v,
                        2,
                        out.as_mut_ptr(),
                        out.len() as i32,
                        info.as_mut_ptr(),
                    )
                };
                let ret = if rc < 0 { -1 } else { info[0] as i32 };
                let migh = if ret == 0 && info[2] > 0.0 {
                    qhex(&out[..info[2] as usize], true)
                } else {
                    quote("")
                };
                rows.push(format!(
                    "{{\"version\": {v}, \"user\": {o}, \"stored\": null, \"with_dev\": \"direct\", \
                     \"probe\": \"legacy_params\", \"return\": {ret}, \"new_version\": {}, \
                     \"new_size\": {}, \"current_version\": {}, \"migrated_hex\": {migh}}}",
                    info[1] as i32,
                    if ret == 0 { info[2] as i32 } else { 0 },
                    info[3] as i32,
                ));
                n += 1;
                continue;
            }
            if v == current {
                // the current version: the framework copies the bytes through
                // (develop.c:2630) and the module is never called
                let mut out = vec![0u8; 64];
                let mut info = [0f32; 8];
                let cm = cs("flip");
                let packed = flip_params(o);
                let rc = unsafe {
                    (ext.legacy_dev)(
                        cm.as_ptr() as *const u8,
                        packed.as_ptr(),
                        packed.len() as i32,
                        v,
                        1,
                        out.as_mut_ptr(),
                        out.len() as i32,
                        info.as_mut_ptr(),
                    )
                };
                if rc < 0 {
                    return Err(format!("legacy_params: {}", last_error(ext)));
                }
                let nbytes = info[2] as i32;
                rows.push(format!(
                    "{{\"version\": {v}, \"user\": {o}, \"stored\": null, \
                     \"with_dev\": \"history copy-through\", \"probe\": \"framework\", \
                     \"return\": {}, \"new_version\": {}, \"new_size\": {nbytes}, \
                     \"current_version\": {}, \"path\": {}, \"migrated_hex\": {}}}",
                    info[0] as i32,
                    info[1] as i32,
                    info[3] as i32,
                    info[5] as i32,
                    qhex(&out[..(nbytes.max(0) as usize)], nbytes > 0)
                ));
                n += 1;
                continue;
            }
            for &s in &storeds {
                for (label, with_dev) in [("live dev", 1i32), ("no dev (preset path)", 0i32)] {
                    if s == -9999 && with_dev == 0 {
                        continue;
                    }
                    let stored = if s == -9999 { -1 } else { s };
                    if with_dev == 1 {
                        unsafe { (ext.set_orient)(id, stored) };
                    }
                    let mut out = vec![0u8; 64];
                    let mut info = [0f32; 8];
                    let cm = cs("flip");
                    let packed = flip_params(o);
                    let rc = unsafe {
                        (ext.legacy_dev)(
                            cm.as_ptr() as *const u8,
                            packed.as_ptr(),
                            packed.len() as i32,
                            1,
                            with_dev,
                            out.as_mut_ptr(),
                            out.len() as i32,
                            info.as_mut_ptr(),
                        )
                    };
                    if rc < 0 {
                        return Err(format!("legacy_params: {}", last_error(ext)));
                    }
                    let ret = info[0] as i32;
                    let newsize = info[2] as i32;
                    let migrated = if ret == 0 && newsize >= 4 {
                        i32::from_le_bytes([out[0], out[1], out[2], out[3]])
                    } else {
                        i32::MIN
                    };
                    let migh = qhex(&out[..4], ret == 0 && newsize >= 4);
                    rows.push(format!(
                        "{{\"version\": 1, \"user\": {o}, \"stored\": {}, \"with_dev\": {}, \
                         \"path\": {}, \"return\": {ret}, \"new_version\": {}, \"new_size\": {newsize}, \
                         \"current_version\": {}, \"saw_live_module\": {}, \"composed\": {}, \
                         \"migrated_hex\": {migh}}}",
                        if s == -9999 { "null".to_string() } else { format!("{stored}") },
                        with_dev,
                        quote(label),
                        info[1] as i32,
                        info[3] as i32,
                        info[4] > 0.5,
                        if migrated == i32::MIN { "null".to_string() } else { format!("{migrated}") },
                    ));
                    n += 1;
                }
            }
        }
    }
    // the framework's row decisions, driven through darktable's own
    // dt_iop_legacy_params plus the two post-steps develop.c applies
    let mut repaired = vec![];
    let current = module_version(ext, "flip");
    for enabled in [false, true] {
        for &o in orients.iter().take(4) {
            for &mv in &[1i32, current as i32] {
                let mut params = vec![0u8; 4];
                let mut info = [0f32; 10];
                let cm = cs("flip");
                let packed = flip_params(o);
                let nbytes = unsafe {
                    (ext.hist_row)(
                        cm.as_ptr() as *const u8,
                        packed.as_ptr(),
                        packed.len() as i32,
                        mv,
                        enabled as i32,
                        params.as_mut_ptr(),
                        params.len() as i32,
                        info.as_mut_ptr(),
                        10,
                    )
                };
                if nbytes < 0 {
                    return Err(format!("history row: {}", last_error(ext)));
                }
                let composed = if nbytes >= 4 {
                    i32::from_le_bytes([params[0], params[1], params[2], params[3]])
                } else {
                    i32::MIN
                };
                repaired.push(format!(
                    "{{\"row_enabled\": {enabled}, \"user\": {o}, \"row_modversion\": {mv}, \
                     \"current_version\": {current}, \"bytes\": {nbytes}, \"enabled_after\": {}, \
                     \"survived\": {}, \"legacy_conversion_ran\": {}, \"flip_repair_fired\": {}, \
                     \"always_on_rule_fired\": {}, \"params_hex\": {}, \"composed\": {}}}",
                    info[0] > 0.5,
                    info[1] > 0.5,
                    info[2] > 0.5,
                    info[3] > 0.5,
                    info[4] > 0.5,
                    qhex(&params[..nbytes.max(0) as usize], nbytes > 0),
                    if composed == i32::MIN {
                        "null".to_string()
                    } else {
                        format!("{composed}")
                    }
                ));
                n += 1;
            }
        }
    }
    let extra = format!(
        "\"composition\": [\n    {}\n  ], \"history_repair\": [\n    {}\n  ], \
         \"history_repair_note\": \"develop.c:2688-2696 installs default_params and enables a \
         disabled row whose modversion is 1; a current-version (v2) row is left exactly as \
         written, including disabled, which is the difference the plan asks for.\"",
        rows.join(",\n    "),
        repaired.join(",\n    ")
    );
    let f = Fix {
        module: "flip".into(),
        version: ver,
        image: "synthetic".into(),
        case: c.name.clone(),
        tap: "legacy_params() directly, then the framework's history reader via XMP".into(),
        note: c.note.clone(),
        extra,
    };
    write_fix(dir, &f, &[]);
    unsafe { (ext.set_orient)(id, -1) };
    Ok(n)
}

/// `scaled-inclusive-roi`: forward ROI (dimension swap only) against inverse ROI
/// (inclusive four-corner bounds), on asymmetric extents and scaled extents just
/// below/at/above an integer.
fn capture_flip_roi(ext: &Ext, id: i32, c: &Case, dir: &PathBuf, ver: u32) -> Result<usize, String> {
    let orients: Vec<i32> = c.get("orientation_values").map(|v| v.nums().iter().map(|x| *x as i32).collect()).unwrap_or_default();
    let scales: Vec<f32> = c.get("scales").map(|v| v.nums().iter().map(|x| *x as f32).collect()).unwrap_or_default();
    let origins: Vec<(i32, i32)> = c
        .get("origins")
        .map(|v| v.as_arr().iter().map(|d| (d.as_arr()[0].as_i64() as i32, d.as_arr()[1].as_i64() as i32)).collect())
        .unwrap_or_default();
    let extents: Vec<(i32, i32)> = c
        .get("extents")
        .map(|v| v.as_arr().iter().map(|d| (d.as_arr()[0].as_i64() as i32, d.as_arr()[1].as_i64() as i32)).collect())
        .unwrap_or_default();
    // the buffer's own extent is chosen asymmetric and larger than any request,
    // and scaled extents are chosen to straddle an integer after f32 multiply
    let (buf_w, buf_h) = (97i32, 41i32);
    let mut rows = vec![];
    let mut n = 0usize;
    for &o in &orients {
        set_flip(ext, id, o)?;
        for &s in &scales {
            for &(ox, oy) in &origins {
                for &(ew, eh) in &extents {
                    let cfg = P434 {
                        w: ew,
                        h: eh,
                        x: ox,
                        y: oy,
                        scale: s,
                        iscale: s,
                        buf_w,
                        buf_h,
                        ..P434::default()
                    };
                    let fwd = do_roi(ext, id, "flip", &cfg, 1)?;
                    // the inverse's roi_out is the forward's roi_out
                    let inv_cfg = P434 { w: fwd.out_w, h: fwd.out_h, x: fwd.out_x, y: fwd.out_y, scale: fwd.out_scale, iscale: s, buf_w, buf_h, ..P434::default() };
                    let inv = do_roi(ext, id, "flip", &inv_cfg, 2)?;
                    rows.push(format!(
                        "{{\"orientation\": {o}, \"scale\": {}, \"origin\": [{ox}, {oy}], \
                         \"request\": [{ew}, {eh}], \"forward\": {}, \"inverse\": {}}}",
                        fbits(s),
                        roi_json(&fwd),
                        roi_json(&inv)
                    ));
                    n += 1;
                }
            }
        }
    }
    let extra = table_json(&format!("\"buffer_wh\": [{buf_w}, {buf_h}]"), &rows);
    let f = Fix {
        module: "flip".into(),
        version: ver,
        image: "synthetic".into(),
        case: c.name.clone(),
        tap: "modify_roi_out + modify_roi_in through the module's own callbacks".into(),
        note: c.note.clone(),
        extra,
    };
    write_fix(dir, &f, &[]);
    Ok(n)
}

/// `continuous-points`: distort_transform / distort_backtransform on supplied
/// points, with the point count swept across the 500-point parallel threshold and
/// the specials included as bit patterns.
fn capture_flip_points(ext: &Ext, id: i32, c: &Case, dir: &PathBuf, ver: u32) -> Result<usize, String> {
    let orients: Vec<i32> = c.get("orientation_values").map(|v| v.nums().iter().map(|x| *x as i32).collect()).unwrap_or_default();
    let dims: Vec<(i32, i32)> = c
        .get("dimensions")
        .map(|v| v.as_arr().iter().map(|d| (d.as_arr()[0].as_i64() as i32, d.as_arr()[1].as_i64() as i32)).collect())
        .unwrap_or_default();
    let points: Vec<(f32, f32)> = c
        .get("points")
        .map(|v| v.as_arr().iter().map(|p| (p.as_arr()[0].as_f64() as f32, p.as_arr()[1].as_f64() as f32)).collect())
        .unwrap_or_default();
    let counts: Vec<i32> = c.get("point_counts").map(|v| v.nums().iter().map(|x| *x as i32).collect()).unwrap_or_default();
    let specials: Vec<f32> = vec![
        0.0,
        -0.0,
        f32::from_bits(1),
        f32::from_bits(0x7fc0_0001),
        f32::INFINITY,
        f32::NEG_INFINITY,
    ];
    let mut rows = vec![];
    let mut n = 0usize;
    for &o in &orients {
        set_flip(ext, id, o)?;
        for &(w, h) in &dims {
            let cfg = P434::default().full(w, h);
            for &count in &counts {
                let mut pts: Vec<f32> = Vec::new();
                if count == 0 {
                    // the empty array is itself the probe
                } else {
                    let mut i = 0usize;
                    while pts.len() < (count as usize) * 2 {
                        let (x, y) = points[i % points.len().max(1)];
                        pts.push(x);
                        pts.push(y);
                        i += 1;
                    }
                }
                let mut fwd = pts.clone();
                let fr = do_points(ext, id, "flip", &cfg, &mut fwd, 0)?;
                let mut back = pts.clone();
                let br = do_points(ext, id, "flip", &cfg, &mut back, 1)?;
                // the round trip on independently supplied points
                let mut rt = fwd.clone();
                let _ = do_points(ext, id, "flip", &cfg, &mut rt, 1)?;
                let mut rt_bits = 0usize;
                let mut shown = 0usize;
                for k in 0..rt.len() {
                    if rt[k].to_bits() == pts[k].to_bits() {
                        rt_bits += 1;
                    } else {
                        shown += 1;
                    }
                }
                rows.push(format!(
                    "{{\"orientation\": {o}, \"dims\": [{w}, {h}], \"count\": {count}, \
                     \"fwd_return\": {fr}, \"back_return\": {br}, \"round_trip_equal_lanes\": {rt_bits}, \
                     \"round_trip_lanes\": {}, \"round_trip_differing\": {shown}, \
                     \"first_points\": {}, \"forward_points\": {}, \"backward_points\": {}}}",
                    pts.len(),
                    bit_pairs(&pts, 6),
                    bit_pairs(&fwd, 6),
                    bit_pairs(&back, 6)
                ));
                n += 1;
            }
            // the specials, one per call so nothing is confused by a neighbour
            for sp in &specials {
                for axis in 0..2 {
                    let mut p = if axis == 0 { vec![*sp, 0.5] } else { vec![0.5, *sp] };
                    let original = p.clone();
                    let fr = do_points(ext, id, "flip", &cfg, &mut p, 0)?;
                    let mut b = original.clone();
                    let br = do_points(ext, id, "flip", &cfg, &mut b, 1)?;
                    rows.push(format!(
                        "{{\"orientation\": {o}, \"dims\": [{w}, {h}], \"special_axis\": {axis}, \
                         \"fwd_return\": {fr}, \"back_return\": {br}, \"in\": {}, \
                         \"forward\": {}, \"backward\": {}}}",
                        bit_pairs(&original, 1),
                        bit_pairs(&p, 1),
                        bit_pairs(&b, 1)
                    ));
                    n += 1;
                }
            }
        }
    }
    let extra = table_json(
        &format!(
            "\"special_probe_note\": \"signed zero, subnormal, a NaN payload, +Inf and -Inf are \
             passed one at a time so a reflected Inf is visible as an ordinary sign change rather \
             than as a batch statistic; the 500-point threshold is crossed by the count sweep.\""
        ),
        &rows,
    );
    let f = Fix {
        module: "flip".into(),
        version: ver,
        image: "synthetic".into(),
        case: c.name.clone(),
        tap: "distort_transform + distort_backtransform directly".into(),
        note: c.note.clone(),
        extra,
    };
    write_fix(dir, &f, &[]);
    Ok(n)
}

fn bit_pairs(buf: &[f32], max: usize) -> String {
    let mut s = String::from("[");
    for (i, x) in buf.chunks_exact(2).take(max).enumerate() {
        if i > 0 {
            s.push_str(", ");
        }
        let _ = write!(s, "[{}, {}]", fbits(x[0]), fbits(x[1]));
    }
    if buf.len() / 2 > max {
        let _ = write!(s, ", \"... {} more pairs\"", buf.len() / 2 - max);
    }
    s.push(']');
    s
}

// ---------------- dispatch (one module case) ----------------
fn capture_case(
    ext: &Ext,
    id: i32,
    m: &str,
    c: &Case,
    dir: &PathBuf,
    ver: u32,
    backend: &str,
) -> Result<usize, String> {
    match (m, c.name.as_str()) {
        ("flip", "orientation-all-eight") => capture_flip_orientations(ext, id, c, dir, ver),
        ("flip", "auto-and-explicit-overrides") => capture_flip_auto(ext, id, c, dir, ver),
        ("flip", "legacy-v1") => capture_flip_legacy(ext, id, c, dir, ver),
        ("flip", "scaled-inclusive-roi") => capture_flip_roi(ext, id, c, dir, ver),
        ("flip", "continuous-points") => capture_flip_points(ext, id, c, dir, ver),
        ("flip", "tiling-and-opencl") => capture_flip_tiles(ext, id, c, dir, ver, backend),
        ("crop", "defaults-focus-and-clamp") => capture_crop_defaults(ext, id, c, dir, ver),
        ("crop", "ratio-modes-and-export-alignment") => capture_crop_ratios(ext, id, c, dir, ver),
        ("crop", "legacy-version-chain") => capture_crop_legacy(ext, id, c, dir, ver),
        ("crop", "roi-and-point-transform-sequence") => capture_crop_sequence(ext, id, c, dir, ver),
        ("crop", "roi-copy-mask-and-device") => capture_crop_copy(ext, id, c, dir, ver),
        ("crop", "tile-boundaries-and-malformed-state") => capture_crop_tiles(ext, id, c, dir, ver),
        ("gamma", "ordinary-byte-encode") => capture_gamma_bytes(ext, id, c, dir, ver),
        ("gamma", "overlay-transfer-and-mix") => capture_gamma_overlay(ext, id, c, dir, ver),
        ("gamma", "all-false-color-channels") => capture_gamma_channels(ext, id, c, dir, ver),
        ("gamma", "dispatch-and-cache") => capture_gamma_dispatch(ext, id, c, dir, ver),
        ("gamma", "shape-history-and-no-gamma") => capture_gamma_shape(ext, id, c, dir, ver),
        ("gamma", "colorout-boundary-and-display-twin") => capture_co_lab(ext, id, c, dir, ver),
        ("finalscale", "pipe-enable-policy") => capture_fs_enable(ext, id, c, dir, ver),
        ("finalscale", "history-v1-dummy") => capture_fs_history(ext, id, c, dir, ver),
        ("finalscale", "scale-and-roi-boundaries") => capture_fs_roi(ext, id, c, dir, ver),
        ("finalscale", "preferences-and-wrapper-phase") => capture_fs_prefs(ext, id, c, dir, ver),
        ("finalscale", "unity-copy-and-padding") => capture_fs_pixels(ext, id, c, dir, ver, backend),
        ("finalscale", "tap-generation-and-edge-replication") => capture_fs_taps(ext, id, c, dir, ver),
        ("finalscale", "mask-resample") => capture_fs_mask(ext, id, c, dir, ver, backend),
        ("finalscale", "tile-seams-threading-and-devices") => capture_fs_mask(ext, id, c, dir, ver, backend),
        ("finalscale", "allocation-and-special-values") => capture_fs_specials(ext, id, c, dir, ver),
        ("colorout", "builtins-matrix-trc-and-intent") => capture_co_builtins(ext, id, c, dir, ver),
        ("colorout", "lab-inverse-and-shaper-boundaries") => capture_co_lab(ext, id, c, dir, ver),
        ("colorout", "channel-sentinels-and-fit") => capture_co_sentinels(ext, id, c, dir, ver),
        ("colorout", "output-resolution-and-metadata") => capture_co_metadata(ext, id, c, dir, ver),
        ("colorout", "identity-xyz-and-format-guard") => capture_co_identity(ext, id, c, dir, ver),
        ("colorout", "lcms-output-icc-and-reject-reasons") => capture_co_lcms(ext, id, c, dir, ver),
        ("colorout", "proofing-fallback-and-gamut") => capture_co_proof(ext, id, c, dir, ver),
        ("colorout", "history-versions-and-fixed-names") => capture_co_history(ext, id, c, dir, ver),
        ("colorout", "thread-tiles-and-lane-three") => capture_co_threads(ext, id, c, dir, ver),
        _ => Err(format!("no capture for {m}/{}", c.name)),
    }
}


// ---------------- crop ----------------
fn crop_params(cx: f32, cy: f32, cw: f32, ch: f32, rn: i32, rd: i32) -> Vec<u8> {
    let mut b = Vec::with_capacity(24);
    for v in [cx, cy, cw, ch] {
        b.extend_from_slice(&v.to_le_bytes());
    }
    b.extend_from_slice(&rn.to_le_bytes());
    b.extend_from_slice(&rd.to_le_bytes());
    b
}

fn set_crop(ext: &Ext, id: i32, cx: f32, cy: f32, cw: f32, ch: f32, rn: i32, rd: i32) -> Result<(), String> {
    set_params_blob(ext, id, "crop", &crop_params(cx, cy, cw, ch, rn, rd))
}

/// crop's piece data is { aspect; cx; cy; cw; ch; ratio_n; ratio_d } (28 bytes).
fn crop_piece(bytes: &[u8]) -> String {
    if bytes.len() < 28 {
        return "{\"error\": \"piece shorter than 28\"}".into();
    }
    let f = |o: usize| f32::from_le_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]]);
    let i = |o: usize| i32::from_le_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]]);
    format!(
        "{{\"aspect\": {}, \"cx\": {}, \"cy\": {}, \"cw\": {}, \"ch\": {}, \
         \"ratio_n\": {}, \"ratio_d\": {}}}",
        fbits(f(0)),
        fbits(f(4)),
        fbits(f(8)),
        fbits(f(12)),
        fbits(f(16)),
        i(20),
        i(24)
    )
}

const DT_DEV_PIXELPIPE_FULL: i32 = 1 << 1;
const DT_DEV_PIXELPIPE_PREVIEW: i32 = 1 << 2;
const DT_DEV_PIXELPIPE_THUMBNAIL: i32 = 1 << 3;
const DT_DEV_PIXELPIPE_EXPORT: i32 = 1 << 0;

fn pipe_bits(name: &str) -> i32 {
    match name {
        "EXPORT" => DT_DEV_PIXELPIPE_EXPORT,
        "FULL" | "BASIC" | "IMAGE|IMAGE_FINAL" => DT_DEV_PIXELPIPE_FULL,
        "PREVIEW" => DT_DEV_PIXELPIPE_PREVIEW,
        "PREVIEW2" => 1 << 4,
        "THUMBNAIL" | "THUMB" => DT_DEV_PIXELPIPE_THUMBNAIL,
        "CANVAS" => DT_DEV_PIXELPIPE_FULL | (1 << 4),
        "IMAGE" => (1 << 9) | DT_DEV_PIXELPIPE_FULL,
        "IMAGE_FINAL without IMAGE" => 1 << 10,
        other => {
            if let Some(rest) = other.strip_prefix("IMAGE|") {
                // a combined list, e.g. "IMAGE|IMAGE_FINAL"
                let mut bits = DT_DEV_PIXELPIPE_FULL | (1 << 9);
                for p in rest.split('|') {
                    bits |= match p.trim() {
                        "IMAGE_FINAL" => 1 << 10,
                        "EXPORT" => DT_DEV_PIXELPIPE_EXPORT,
                        _ => 0,
                    };
                }
                bits
            } else {
                DT_DEV_PIXELPIPE_FULL
            }
        }
    }
}

/// `defaults-focus-and-clamp`: the independent clamps, the focused BASIC override
/// with the ratios retained, and the minimum output size.
fn capture_crop_defaults(ext: &Ext, id: i32, c: &Case, dir: &PathBuf, ver: u32) -> Result<usize, String> {
    let rects: Vec<[f32; 4]> = c
        .get("crops")
        .or_else(|| c.get("crop_rectangles"))
        .map(|v| {
            v.as_arr()
                .iter()
                .map(|r| {
                    let a = r.as_arr();
                    let mut o = [0f32; 4];
                    for (i, x) in a.iter().enumerate().take(4) {
                        o[i] = x.as_f64() as f32;
                    }
                    o
                })
                .collect()
        })
        .unwrap_or_default();
    let focus: Vec<bool> = c
        .get("focus")
        .map(|v| v.as_arr().iter().map(|x| matches!(x, J::Bool(true))).collect())
        .unwrap_or_default();
    let pipes = c.strs("pipe_kinds");
    let dims: Vec<(i32, i32)> = c.pairs("dimensions").iter().map(|(a, b)| (*a as i32, *b as i32)).collect();
    let mut rows = vec![];
    let mut n = 0usize;

    // The plan's `usercrop` axis is about reload_defaults, not commit: the image's
    // stored box is mapped into the four edge fields by the module's own
    // reload_defaults, and the clamp then happens in commit. Each box is installed
    // on the image, the module's defaults are re-derived, and both the produced
    // default params and the committed piece are recorded.
    let ucb: Vec<[f32; 4]> = c
        .get("usercrop")
        .map(|v| {
            v.as_arr()
                .iter()
                .map(|r| {
                    let a = r.as_arr();
                    let mut o = [0f32; 4];
                    for (i, x) in a.iter().enumerate().take(4) {
                        o[i] = x.as_f64() as f32;
                    }
                    // the plan writes [left, top, right, bottom]; dt_image_t stores
                    // [top, left, bottom, right]
                    [o[1], o[0], o[3], o[2]]
                })
                .collect()
        })
        .unwrap_or_default();
    for box_r in &ucb {
        unsafe { (ext.set_usercrop)(id, box_r.as_ptr(), 4) };
        // dt_image_t order for the fixture, so the mapping is checkable
        let mut back = [0f32; 4];
        unsafe { (ext.get_usercrop)(id, back.as_mut_ptr(), 4) };
        let mut def = vec![0u8; 24];
        let mut chroma = [0f64; 13];
        let mut flags = [0f32; 2];
        let cm = cs("crop");
        let rc = unsafe {
            (ext.reload)(id, cm.as_ptr() as *const u8, def.as_mut_ptr(), 24, chroma.as_mut_ptr(), 13, flags.as_mut_ptr())
        };
        let (w, h) = dims.first().copied().unwrap_or((4, 4));
        // install the reloaded defaults as the active params, so the commit below
        // converts exactly what reload_defaults produced from this usercrop
        let _ = set_params_blob(ext, id, "crop", &def);
        let cfg = P434 { pipe_type: pipe_bits(pipes.first().map(|s| s.as_str()).unwrap_or("BASIC")), focus: 0, buf_w: w, buf_h: h, w, h, ..P434::default() };
        let commit = do_commit(ext, id, "crop", &cfg, 28)?;
        rows.push(format!(
            "{{\"probe\": \"reload_defaults\", \"usercrop_ltbr\": [{}, {}, {}, {}], \
             \"usercrop_tlbr_stored\": [{}, {}, {}, {}], \"rc\": {rc}, \
             \"default_params\": {}, \"committed_piece\": {}}}",
            num(back[1]),
            num(back[0]),
            num(back[3]),
            num(back[2]),
            num(back[0]),
            num(back[1]),
            num(back[2]),
            num(back[3]),
            crop_params_json(&def),
            crop_piece(&commit.bytes)
        ));
        n += 1;
    }
    unsafe {
        let zero = [0f32, 0.0, 1.0, 1.0];
        (ext.set_usercrop)(id, zero.as_ptr(), 4);
    }

    for &r in &rects {
        for &f in &focus {
            for p in &pipes {
                let bits = pipe_bits(p);
                for &(w, h) in &dims {
                    set_crop(ext, id, r[0], r[1], r[2], r[3], -1, -1)?;
                    let cfg = P434 {
                        pipe_type: bits,
                        focus: f as i32,
                        buf_w: w,
                        buf_h: h,
                        w,
                        h,
                        ..P434::default()
                    };
                    let commit = do_commit(ext, id, "crop", &cfg, 28)?;
                    // the ROI pair, as the pipe negotiates it on a full frame
                    let roi = do_roi(ext, id, "crop", &cfg, 0)?;
                    rows.push(format!(
                        "{{\"requested\": [{}, {}, {}, {}], \"focus\": {f}, \"pipe\": {}, \
                         \"dims\": [{w}, {h}], \"piece\": {}, \"roi\": {}}}",
                        num(r[0]),
                        num(r[1]),
                        num(r[2]),
                        num(r[3]),
                        quote(p),
                        crop_piece(&commit.bytes),
                        roi_json(&roi)
                    ));
                    n += 1;
                }
            }
        }
    }
    let extra = table_json(
        "\"clamp_note\": \"left/top clamp to [0, 1-0.01] and right/bottom to [0.01, 1] \
         independently, so an ordered pair is not enforced; a focused BASIC pipe forces \
         [0,0,1,1] and aspect 0 while still copying both ratio fields. The minimum output is \
         MAX(4, ...) on each axis, which the 1x1 and 3x5 frames show.\"",
        &rows,
    );
    let f = Fix {
        module: "crop".into(),
        version: ver,
        image: "synthetic".into(),
        case: c.name.clone(),
        tap: "commit_params + modify_roi_out/modify_roi_in".into(),
        note: c.note.clone(),
        extra,
    };
    write_fix(dir, &f, &[]);
    Ok(n)
}

/// `ratio-modes-and-export-alignment`: the aligner reductions, the modulus shift
/// and the export-only alignment branch, with the tentative ratio sizes that only
/// feed logging left out of the fixture (the plan says they must not replace the
/// actual modulus-aligned sizes).
fn capture_crop_ratios(ext: &Ext, id: i32, c: &Case, dir: &PathBuf, ver: u32) -> Result<usize, String> {
    let ratios: Vec<(i32, i32)> = c.pairs("ratios_n_d").iter().map(|(a, b)| (*a as i32, *b as i32)).collect();
    let pipes = c.strs("pipe_kinds");
    let dims: Vec<(i32, i32)> = c.pairs("dimensions").iter().map(|(a, b)| (*a as i32, *b as i32)).collect();
    let mut rows = vec![];
    let mut n = 0usize;
    for &(rn, rd) in &ratios {
        for p in &pipes {
            let bits = pipe_bits(p);
            for &(w, h) in &dims {
                // a crop box that keeps the requested ratio's shape class, so the
                // alignment branch is reached with a plausible box
                set_crop(ext, id, 0.0, 0.0, 0.75, 0.75, rn, rd)?;
                let cfg = P434 { pipe_type: bits, buf_w: w, buf_h: h, w, h, ..P434::default() };
                let commit = do_commit(ext, id, "crop", &cfg, 28)?;
                let roi = do_roi(ext, id, "crop", &cfg, 0)?;
                // the point maps use the actual integer roi_out origin, so they
                // are captured on the same piece
                let mut pts = vec![0.0f32, 0.0, 1.0, 1.0, (w as f32) * 0.5, (h as f32) * 0.5];
                let fwd = do_points(ext, id, "crop", &cfg, &mut pts, 0)?;
                let mut back = vec![0.0f32, 0.0, 1.0, 1.0, (w as f32) * 0.5, (h as f32) * 0.5];
                let bwd = do_points(ext, id, "crop", &cfg, &mut back, 1)?;
                rows.push(format!(
                    "{{\"ratio_n\": {rn}, \"ratio_d\": {rd}, \"pipe\": {}, \"dims\": [{w}, {h}], \
                     \"piece\": {}, \"roi\": {}, \"distort_return\": {fwd}, \"back_return\": {bwd}, \
                     \"points_forward\": {}, \"points_back\": {}}}",
                    quote(p),
                    crop_piece(&commit.bytes),
                    roi_json(&roi),
                    bit_pairs(&pts, 3),
                    bit_pairs(&back, 3)
                ));
                n += 1;
            }
        }
    }
    let extra = format!(
        "\"alignment_note\": \"_reduce_aligners divides out common factors 7..2 only (a repeated \
         division, not a GCD), so a common prime such as 11 survives; the reduced pair is used \
         only when both values are <=16 and at least one exceeds 1. The remainder is taken as \
         width%align_w and the origin shifted by the integer half of it, which rounds down on an \
         odd remainder. Only export and thumbnail pipes with both ratio fields nonzero reach this \
         branch, and the tentative ratio-preserving sizes it computes feed the log only, so no \
         fixture records them as geometry.\", \"aligner_table\": [{}]",
        aligner_table()
    );
    let extra = table_json(&extra, &rows);
    let f = Fix {
        module: "crop".into(),
        version: ver,
        image: "synthetic".into(),
        case: c.name.clone(),
        tap: "commit_params + ROI, export/thumbnail alignment included".into(),
        note: c.note.clone(),
        extra,
    };
    write_fix(dir, &f, &[]);
    Ok(n)
}

/// The aligner reduction reproduced from the source (crop.c:305-322) so the
/// fixture carries the expected pairs beside the measured geometry.
fn aligner_table() -> String {
    let pairs: [(i32, i32); 18] = [
        (0, 0), (-1, -1), (0, 1), (0, -1), (0, 2), (1, 0), (1, 1), (2, 3), (3, -4), (9, 16),
        (16, 9), (6, 9), (11, 22), (7, 14), (4, 16), (1, 16), (1, 17), (5, 7),
    ];
    let mut rows = vec![];
    for (a, b) in pairs {
        let mut aw = a.abs().max(1);
        let mut ah = b.abs().max(1);
        for i in (2..=7).rev() {
            while aw % i == 0 && ah % i == 0 {
                aw /= i;
                ah /= i;
            }
        }
        let exact = aw <= 16 && ah <= 16 && (aw > 1 || ah > 1);
        rows.push(format!(
            "{{\"in\": [{a}, {b}], \"reduced\": [{aw}, {ah}], \"exact\": {exact}}}"
        ));
    }
    rows.join(", ")
}

/// crop's *params* v3 layout: cx, cy, cw, ch (f32), ratio_n, ratio_d (i32), 24 B.
/// The piece data is the same six fields plus a leading aspect, so a migrated
/// blob is read with this and a committed piece with `crop_piece`.
fn crop_params_json(bytes: &[u8]) -> String {
    if bytes.len() < 24 {
        return "null".into();
    }
    let f = |o: usize| f32::from_le_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]]);
    let i = |o: usize| i32::from_le_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]]);
    format!(
        "{{\"cx\": {}, \"cy\": {}, \"cw\": {}, \"ch\": {}, \"ratio_n\": {}, \"ratio_d\": {}}}",
        fbits(f(0)),
        fbits(f(4)),
        fbits(f(8)),
        fbits(f(12)),
        i(16),
        i(20)
    )
}

/// `legacy-version-chain`: v1 -> v2 (append the aligned flag), v2 -> v3 (the four
/// orientation/sign repairs plus the safe/unsafe geometry), and a direct request
/// for a version that does not exist. Every transition is the module's own
/// legacy_params through the framework's loop, so a v1 blob shows both steps.
fn capture_crop_legacy(ext: &Ext, id: i32, c: &Case, dir: &PathBuf, ver: u32) -> Result<usize, String> {
    let versions = c.ints("versions");
    let v2_aligned = c.ints("v2_aligned");
    let contexts = c.strs("image_contexts");
    let ratios: Vec<(i32, i32)> = c.pairs("ratios_n_d").iter().map(|(a, b)| (*a as i32, *b as i32)).collect();
    let rects = c.strs("rectangles");
    // the image contexts are geometry the repair reads: processor width/height
    // and the stored orientation's swap bit (which this path trusts literally)
    let ctx: Vec<(i32, i32, i32)> = contexts
        .iter()
        .map(|s| match s.as_str() {
            "none" => (0, 0, -9999),
            "landscape no swap" => (6016, 4016, 0),
            "portrait with swap" => (6016, 4016, 6),
            "stored -1" => (6016, 4016, -1),
            "square" => (4000, 4000, 0),
            "width or height <=4" => (4, 3, 0),
            _ => (6016, 4016, 0),
        })
        .collect();
    // The repair compares dx/dy (and its reciprocal) against the sensor ratio, so
    // the boxes are chosen as pixel-space extents and converted to fractions here:
    // that is the only way to land exactly on the "correct aspect", "correct
    // reciprocal", "corrupt square" and "wrong non-square" cases.
    let box_for = |name: &str, pw: i32, ph: i32| -> [f32; 4] {
        let wd = if pw > 0 { pw as f32 } else { 6016.0 };
        let ht = if ph > 0 { ph as f32 } else { 4016.0 };
        // top-left at (0.2, 0.2) of the frame, with the extent named in pixels
        let (dx, dy): (f32, f32) = match name {
            // dx/dy equals the reference ratio (wd/ht): the crop is already right
            "correct aspect" => (2400.0, 2400.0 * ht / wd),
            // dy/dx equals the reference ratio instead: the reciprocal is right
            "correct reciprocal" => (1600.0, 1600.0 * wd / ht),
            // square in pixels: dx == dy, which is wrong for a non-square sensor
            "corrupt square" => (2000.0, 2000.0),
            // neither direction matches: the box is genuinely wrong
            "wrong non-square" => (600.0, 1800.0),
            // exactly the 0.01 clamp boundary and a neighbour
            "strict 0.01 boundary and neighbors" => (0.01 * wd, 0.01 * ht),
            // a zero-width box (the clamp then decides)
            "zero width or height" => (0.0, 0.4 * ht),
            _ => (wd, ht),
        };
        let cx = 0.2f32.min(1.0f32);
        let cy = 0.2f32;
        [
            cx,
            cy,
            (cx * wd + dx) / wd,
            (cy * ht + dy) / ht,
        ]
    };
    let mut rows = vec![];
    let mut n = 0usize;
    let current = module_version(ext, "crop") as i32;
    for &v in &versions {
        for (ci, &(pw, ph, orient)) in ctx.iter().enumerate() {
            for &(rn, rd) in &ratios {
                for name in &rects {
                    let r = box_for(name, pw, ph);
                    let cfg_meta = format!(
                        "{{\"version\": {v}, \"context\": {}, \"p_wh\": [{pw}, {ph}], \
                         \"stored_orientation\": {}, \"ratio\": [{rn}, {rd}], \"box\": {}, \
                         \"box_name\": {}",
                        quote(contexts.get(ci).map(|s| s.as_str()).unwrap_or("?")),
                        orient,
                        quote(&format!("[{}, {}, {}, {}]", num(r[0]), num(r[1]), num(r[2]), num(r[3]))),
                        quote(name)
                    );
                    if v < 1 || v > current {
                        // a version this module never had, asked directly
                        let mut out = vec![0u8; 128];
                        let mut info = [0f32; 8];
                        let cm = cs("crop");
                        let packed = crop_params(r[0], r[1], r[2], r[3], rn, rd);
                        let rc = unsafe {
                            (ext.legacy_dev)(
                                cm.as_ptr() as *const u8,
                                packed.as_ptr(),
                                packed.len() as i32,
                                v,
                                2,
                                out.as_mut_ptr(),
                                out.len() as i32,
                                info.as_mut_ptr(),
                            )
                        };
                        if rc < 0 {
                            return Err(format!("crop legacy_params: {}", last_error(ext)));
                        }
                        let ret = info[0] as i32;
                        let sz = if ret == 0 { info[2] as i32 } else { 0 };
                        let migh = qhex(&out[..sz.max(0) as usize], ret == 0 && sz > 0);
                        rows.push(format!(
                            "{cfg_meta}, \"probe\": \"direct\", \"return\": {ret}, \
                             \"new_version\": {}, \"new_size\": {sz}, \"migrated_hex\": {migh}}}",
                            info[1] as i32
                        ));
                        n += 1;
                        continue;
                    }
                    // v1 and v2 go through the framework's loop, which is what
                    // develop.c does; the image state the repair reads is set first
                    if pw > 0 && ph > 0 {
                        let _ = set_orient_img(ext, id, pw, ph, orient);
                    }
                    let mut out = vec![0u8; 128];
                    let mut info = [0f32; 8];
                    let cm = cs("crop");
                    let packed = if v == 1 {
                        // v1 has no aligned flag: 24 bytes
                        crop_params(r[0], r[1], r[2], r[3], rn, rd)
                    } else {
                        // v2 appends a 32-bit gboolean
                        let mut b = crop_params(r[0], r[1], r[2], r[3], rn, rd);
                        let al = v2_aligned.first().copied().unwrap_or(0);
                        b.extend_from_slice(&al.to_le_bytes());
                        b
                    };
                    // the framework loops until the requested version; asking for
                    // the current one is what develop.c:2650 does
                    let rc = unsafe {
                        (ext.legacy_dev)(
                            cm.as_ptr() as *const u8,
                            packed.as_ptr(),
                            packed.len() as i32,
                            v,
                            1,
                            out.as_mut_ptr(),
                            out.len() as i32,
                            info.as_mut_ptr(),
                        )
                    };
                    if rc < 0 {
                        return Err(format!("crop legacy_params: {}", last_error(ext)));
                    }
                    let ret = info[0] as i32;
                    let sz = if ret == 0 { info[2] as i32 } else { 0 };
                    let piece = if ret == 0 && sz >= 24 { crop_params_json(&out) } else { "null".into() };
                    let migh = qhex(&out[..sz.max(0) as usize], ret == 0 && sz > 0);
                    rows.push(format!(
                        "{cfg_meta}, \"probe\": \"framework chain\", \"steps\": {}, \
                         \"return\": {ret}, \"new_version\": {}, \"new_size\": {sz}, \
                         \"migrated_params\": {piece}, \"migrated_hex\": {migh}}}",
                        info[5] as i32,
                        info[1] as i32
                    ));
                    n += 1;
                }
            }
        }
    }
    let extra = format!(
        "\"history_note\": \"v1 is 24 bytes and migrates to v2 (28, the aligned flag appended); \
         v2 repairs only when self and dev exist, ratio_n is 0 and abs(ratio_d) is 1, both \
         processed dimensions exceed 4, and the box's aspect is not already within 0.01 of the \
         reference. All four signed/orientation combinations are in the table. A request for v3 \
         or above is rejected, which is the 'direct unsupported version' row.\", \
         \"composition\": [\n    {}\n  ]",
        rows.join(",\n    ")
    );
    let f = Fix {
        module: "crop".into(),
        version: ver,
        image: "synthetic".into(),
        case: c.name.clone(),
        tap: "legacy_params() over the whole version chain".into(),
        note: c.note.clone(),
        extra,
    };
    write_fix(dir, &f, &[]);
    let _ = set_orient_img(ext, id, 0, 0, -9999);
    Ok(n)
}

fn set_orient_img(ext: &Ext, id: i32, pw: i32, ph: i32, orient: i32) -> Result<(), String> {
    let rc = unsafe { (ext.set_geom)(id, pw, ph, orient) };
    if rc != 0 {
        return Err(format!("set_image_geom: {}", last_error(ext)));
    }
    Ok(())
}

// ---------------- gamma ----------------
const DISPLAY_MASK: i32 = 1 << 0;
const DISPLAY_CHANNEL: i32 = 1 << 1;
const DISPLAY_OUTPUT: i32 = 1 << 2;
/// The ordinal channel selectors are shifted left three bits; the plan names them.
fn channel_bits(name: &str) -> i32 {
    let ord = match name {
        "L" | "Lab L" => 1,
        "a" | "Lab a" => 2,
        "b" | "Lab b" => 3,
        "R" => 4,
        "G" => 5,
        "B" => 6,
        "gray" | "GRAY" => 7,
        "LCh C" => 8,
        "LCh h" => 9,
        "HSL H" => 10,
        "HSL S" => 11,
        "HSL l" => 12,
        "Jz" | "JzCzhz Jz" => 13,
        "Jz Cz" | "JzCzhz Cz" => 14,
        "Jz hz" | "JzCzhz hz" => 15,
        "PASSTHRU" => 16,
        _ => 0,
    };
    ord << 3
}

/// gamma is one flag word away from its three branches; the plan names the flag
/// combinations, so each becomes the bits the module tests.
fn display_flags(name: &str) -> i32 {
    match name {
        "none" => 0,
        "MASK only" => DISPLAY_MASK,
        "CHANNEL without ANY" => DISPLAY_CHANNEL,
        "ANY without CHANNEL" => DISPLAY_OUTPUT,
        "CHANNEL plus ANY" => DISPLAY_CHANNEL | (4 << 3),
        "CHANNEL plus ANY plus MASK" => DISPLAY_MASK | DISPLAY_CHANNEL | (4 << 3),
        "CHANNEL plus ANY plus OUTPUT" => DISPLAY_CHANNEL | DISPLAY_OUTPUT | (4 << 3),
        "CHANNEL plus OUTPUT without a channel selector" => DISPLAY_CHANNEL | DISPLAY_OUTPUT,
        "OUTPUT only" => DISPLAY_OUTPUT,
        other => {
            // "CHANNEL plus <selector>" forms
            if let Some(sel) = other.strip_prefix("CHANNEL plus ") {
                DISPLAY_CHANNEL | DISPLAY_OUTPUT | channel_bits(sel.trim())
            } else {
                0
            }
        }
    }
}

/// One value the plan names, as the f32 the module will quantize.
fn named_value(name: &str) -> Vec<f32> {
    match name {
        "negative" => vec![-0.25, -1.0, -1e-6],
        "-0" => vec![-0.0],
        "+0" => vec![0.0],
        "subnormal" => vec![f32::from_bits(1), f32::from_bits(0x007f_ffff)],
        "0.0031308f and adjacent values" => vec![
            f32::from_bits(0.0031308f32.to_bits() - 1),
            0.0031308,
            f32::from_bits(0.0031308f32.to_bits() + 1),
        ],
        "1 and adjacent values" => vec![
            f32::from_bits(1.0f32.to_bits() - 1),
            1.0,
            f32::from_bits(1.0f32.to_bits() + 1),
        ],
        "above 1" => vec![1.0000001, 4.0, 24.0],
        "NaN" => vec![f32::NAN],
        "+Inf" => vec![f32::INFINITY],
        "-Inf" => vec![f32::NEG_INFINITY],
        other => other.parse::<f32>().map(|v| vec![v]).unwrap_or_else(|_| vec![]),
    }
}

/// `ordinary-byte-encode`: the normal conversion, its exact BGR byte order, the
/// untouched byte 3 and the half-step lattice. The half-step sweep probes the
/// nearest f32 to (n+0.5)/255 plus its two neighbours for every n, which is what
/// the s4 inlined rounding makes observable.
fn capture_gamma_bytes(ext: &Ext, id: i32, c: &Case, dir: &PathBuf, ver: u32) -> Result<usize, String> {
    let values = c.strs("values");
    let mut rows = vec![];
    let mut n = 0usize;
    let mut px: Vec<f32> = vec![];
    let mut labels: Vec<String> = vec![];
    // distinct RGB per pixel so the BGR swap cannot be mistaken for identity, and
    // a distinct alpha so its absence from the bytes is observable
    for name in &values {
        for (k, v) in named_value(name).iter().enumerate() {
            px.extend_from_slice(&[*v, *v * 0.5, *v * 0.25, 0.75]);
            labels.push(format!("{}[{k}]", name));
            n += 1;
        }
    }
    // the half-step lattice: n = 0..254, nearest f32 to (n+0.5)/255 and neighbours
    let mut half = vec![];
    for i in 0..255u32 {
        let target = (i as f64 + 0.5) / 255.0;
        let v = target as f32;
        let lo = f32::from_bits(v.to_bits() - 1);
        let hi = f32::from_bits(v.to_bits() + 1);
        for (k, s) in [lo, v, hi].iter().enumerate() {
            half.push((i, k, *s));
        }
    }
    let count = px.len() / 4;
    // The module writes only 3 bytes per pixel and leaves byte 3 alone, so the
    // output buffer is prefilled with 0xA5 to make that visible.
    let cfg = P434::default().full(count as i32, 1);
    let mut out_b = vec![0xA5u8; count * 4];
    let cm = cs("gamma");
    let mut info = [0f32; INFO];
    let rc = unsafe {
        (ext.process)(
            id,
            cm.as_ptr() as *const u8,
            &cfg,
            px.as_ptr() as *const u8,
            px.len() * 4,
            std::ptr::null_mut(),
            out_b.as_mut_ptr(),
            out_b.len(),
            info.as_mut_ptr(),
            INFO as i32,
        )
    };
    if rc != 0 {
        return Err(format!("gamma process: {}", last_error(ext)));
    }
    let p = roi_of(&info);
    for i in 0..count {
        let o = i * 4;
        rows.push(format!(
            "{{\"label\": {}, \"in_rgba\": [{}, {}, {}, {}], \"out_bytes\": [{}, {}, {}, {}], \
             \"byte3_preserved\": {}}}",
            quote(&labels[i]),
            fbits(px[o]),
            fbits(px[o + 1]),
            fbits(px[o + 2]),
            fbits(px[o + 3]),
            out_b[o],
            out_b[o + 1],
            out_b[o + 2],
            out_b[o + 3],
            out_b[o + 3] == 0xA5
        ));
    }
    // the half-step sweep, same module state, one wide row
    let mut hpx: Vec<f32> = vec![];
    for (_, _, s) in &half {
        hpx.extend_from_slice(&[*s, *s, *s, 0.5]);
    }
    let hcount = half.len();
    let hcfg = P434::default().full(hcount as i32, 1);
    let mut hb = vec![0xA5u8; hcount * 4];
    let hrc = unsafe {
        (ext.process)(
            id,
            cm.as_ptr() as *const u8,
            &hcfg,
            hpx.as_ptr() as *const u8,
            hpx.len() * 4,
            std::ptr::null_mut(),
            hb.as_mut_ptr(),
            hb.len(),
            info.as_mut_ptr(),
            INFO as i32,
        )
    };
    if hrc != 0 {
        return Err(format!("gamma half-step process: {}", last_error(ext)));
    }
    let mut hrows = vec![];
    for (k, (i, which, s)) in half.iter().enumerate() {
        hrows.push(format!(
            "{{\"n\": {i}, \"probe\": {which}, \"in_bits\": \"0x{:08x}\", \"out_byte\": {},\
             \"scaled_bits\": \"0x{:08x}\"}}",
            s.to_bits(),
            hb[k * 4 + 1],
            (255.0f32 * *s).to_bits()
        ));
    }
    let extra = format!(
        "{}, \"half_step_rows\": {hcount}, \"byte3_canary\": 165, \
         \"byte3_all_preserved\": {}, \"out_byte_census\": {}, \
         \"values\": [\n    {}\n  ], \"half_steps\": [\n    {}\n  ]",
        roi_keyed(&p),
        out_b.iter().skip(3).step_by(4).all(|b| *b == 0xA5),
        byte_census(&out_b),
        rows.join(",\n    "),
        hrows.join(",\n    ")
    );
    let f = Fix {
        module: "gamma".into(),
        version: ver,
        image: "synthetic".into(),
        case: format!("{}_bytes", c.name),
        tap: "process() directly, byte output".into(),
        note: c.note.clone(),
        extra,
    };
    write_fix(dir, &f, &[("in.f32", bytes_of(&px)), ("out.bin", out_b.clone())]);
    let f2 = Fix {
        module: "gamma".into(),
        version: ver,
        image: "synthetic".into(),
        case: format!("{}_halfstep", c.name),
        tap: "process() directly, half-step lattice".into(),
        note: c.note.clone(),
        extra: format!("\"half_step_rows\": {hcount}"),
    };
    write_fix(dir, &f2, &[("in.f32", bytes_of(&hpx)), ("out.bin", hb)]);
    Ok(2)
}

fn conf_set_str(ext: &Ext, name: &str, v: &str) -> Result<(), String> {
    let cn = cs(name);
    let cv = cs(v);
    let rc = unsafe { (ext.conf_set)(cn.as_ptr() as *const u8, cv.as_ptr() as *const u8, 0.0, 0) };
    if rc != 0 {
        return Err(format!("conf {name}: {}", last_error(ext)));
    }
    Ok(())
}

fn conf_set_float(ext: &Ext, name: &str, v: f64) -> Result<(), String> {
    let cn = cs(name);
    let rc = unsafe { (ext.conf_set)(cn.as_ptr() as *const u8, std::ptr::null(), v, 1) };
    if rc != 0 {
        return Err(format!("conf {name}: {}", last_error(ext)));
    }
    Ok(())
}

fn conf_get_float(ext: &Ext, name: &str) -> (String, f64) {
    let cn = cs(name);
    let mut buf = vec![0u8; 256];
    let mut num = 0f64;
    unsafe { (ext.conf_get)(cn.as_ptr() as *const u8, buf.as_mut_ptr(), buf.len(), &mut num) };
    let s = String::from_utf8_lossy(&buf)
        .split('\0')
        .next()
        .unwrap_or("")
        .to_string();
    (s, num)
}

/// The mix a mask-only or channel overlay received: `CLIP(darkoom/ui/develop_mask_mix)`
/// for the mask branch, and the flag-derived alpha otherwise. The plan names the
/// mix values, so each is written to the configuration the module reads.
fn set_mask_mix(ext: &Ext, v: &str) -> Result<String, String> {
    match v {
        "NaN" => {
            conf_set_str(ext, "darkroom/ui/develop_mask_mix", "nan")?;
            Ok("nan".into())
        }
        other => {
            conf_set_str(ext, "darkroom/ui/develop_mask_mix", other)?;
            Ok(other.into())
        }
    }
}

/// One gamma run over a pixel list, returning the raw bytes and the ROI the
/// module saw. Shared by the overlay, false-color and dispatch captures.
fn gamma_run(
    ext: &Ext,
    id: i32,
    px: &[f32],
    flags: i32,
    w: i32,
    h: i32,
) -> Result<(Vec<u8>, Roi), String> {
    let count = px.len() / 4;
    let cfg = P434 { mask_display: flags, ..P434::default().full(w.max(count as i32), h) };
    let mut out_b = vec![0xA5u8; count * 4];
    let cm = cs("gamma");
    let mut info = [0f32; INFO];
    let rc = unsafe {
        (ext.process)(
            id,
            cm.as_ptr() as *const u8,
            &cfg,
            px.as_ptr() as *const u8,
            px.len() * 4,
            std::ptr::null_mut(),
            out_b.as_mut_ptr(),
            out_b.len(),
            info.as_mut_ptr(),
            INFO as i32,
        )
    };
    if rc != 0 {
        return Err(format!("gamma process: {}", last_error(ext)));
    }
    Ok((out_b, roi_of(&info)))
}

/// `overlay-transfer-and-mix`: the mask-only branch (which blends in encoded
/// space against yellow) and the monochrome channel branch, across the alpha
/// multiplier and the plan's mix values.
fn capture_gamma_overlay(ext: &Ext, id: i32, c: &Case, dir: &PathBuf, ver: u32) -> Result<usize, String> {
    let modes = c.strs("mode");
    let mixes = c.get("pref_mix").map(|v| v.as_arr().iter().map(|x| x.as_str()).collect::<Vec<_>>()).unwrap_or_default();
    let values = c.strs("channel_values");
    let alphas = c.get("alpha_lane").map(|v| v.as_arr().iter().map(|x| x.as_str()).collect::<Vec<_>>()).unwrap_or_default();
    let orig_display = conf_get_float(ext, "channel_display");
    let orig_mix = conf_get_float(ext, "darkroom/ui/develop_mask_mix");
    let mut rows = vec![];
    let mut n = 0usize;
    for mode in &modes {
        for mix in &mixes {
            let mixw = set_mask_mix(ext, mix)?;
            for name in &values {
                for alpha in &alphas {
                    let a: f32 = match alpha.as_str() {
                        "NaN" => f32::NAN,
                        other => other.parse().unwrap_or(0.0),
                    };
                    let mut px = vec![];
                    for v in named_value(name) {
                        px.extend_from_slice(&[v, v * 0.5 + 0.1, v * 0.25 + 0.05, a]);
                    }
                    if px.is_empty() {
                        continue;
                    }
                    let (flags, label) = match mode.as_str() {
                        "mask only" => (DISPLAY_MASK, "MASK branch, alpha forced to 1 by the source"),
                        "channel monochrome" => (
                            DISPLAY_CHANNEL | DISPLAY_OUTPUT | channel_bits("R"),
                            "monochrome channel branch, alpha = lane3 * (MASK ? 1 : 0)",
                        ),
                        "channel false-color" => (
                            DISPLAY_CHANNEL | DISPLAY_OUTPUT | channel_bits("b"),
                            "false-color channel branch on Lab b",
                        ),
                        _ => (0, "unrecognised mode"),
                    };
                    if mode == "channel monochrome" || mode == "channel false-color" {
                        conf_set_str(ext, "channel_display", if mode == "channel monochrome" { "monochrome" } else { "false color" })?;
                    }
                    let (out, p) = gamma_run(ext, id, &px, flags, px.len() as i32 / 4, 1)?;
                    let mut bytes = vec![];
                    for i in 0..(px.len() / 4) {
                        let o = i * 4;
                        bytes.push(format!(
                            "[{}, {}, {}, {}]",
                            out[o], out[o + 1], out[o + 2], out[o + 3]
                        ));
                    }
                    rows.push(format!(
                        "{{\"mode\": {}, \"mix\": {}, \"value\": {}, \"alpha\": {}, \
                         \"flags\": {flags}, \"branch\": {}, \"in_rgba\": {}, \"out_bytes\": {}, \
                         \"byte3_preserved\": {}}}",
                        quote(mode),
                        quote(&mixw),
                        quote(name),
                        fbits(a),
                        quote(label),
                        fbits_pairs(&px),
                        format!("[{}]", bytes.join(", ")),
                        out.iter().skip(3).step_by(4).all(|b| *b == 0xA5)
                    ));
                    n += 1;
                }
            }
        }
    }
    let _ = conf_set_str(ext, "channel_display", &orig_display.0);
    let _ = conf_set_float(ext, "darkroom/ui/develop_mask_mix", orig_mix.1);
    let extra = table_json(
        "\"detail\": \"the mask branch computes gray = mix*(lane3 - 0.3r-0.59g-0.11b) + p, then \
         replicates it and uses lane3 as the blend alpha (alpha is 1 for MASK). The channel \
         branches use lane3 * (MASK ? 1 : 0). Both composite in encoded space: E(x) = 12.92x \
         below 0.0031308, else 1.055*x^(1/2.4) - 0.055, then E*(1-alpha) + [1,1,0]*alpha, \
         with no early clamp and a post-blend half step.\"",
        &rows,
    );
    let f = Fix {
        module: "gamma".into(),
        version: ver,
        image: "synthetic".into(),
        case: c.name.clone(),
        tap: "process() with display flags, byte output".into(),
        note: c.note.clone(),
        extra,
    };
    write_fix(dir, &f, &[]);
    Ok(n)
}

fn fbits_pairs(px: &[f32]) -> String {
    let mut s = String::from("[");
    for (i, p) in px.chunks_exact(4).enumerate() {
        if i > 0 {
            s.push_str(", ");
        }
        let _ = write!(
            s,
            "[{}, {}, {}, {}]",
            fbits(p[0]),
            fbits(p[1]),
            fbits(p[2]),
            fbits(p[3])
        );
    }
    s.push(']');
    s
}

/// `all-false-color-channels`: every ordinal selector, both preferences, the mask
/// flag on and off, and the aliasing selector combinations the source allows.
fn capture_gamma_channels(ext: &Ext, id: i32, c: &Case, dir: &PathBuf, ver: u32) -> Result<usize, String> {
    let channels = c.strs("channels");
    let also_mask = c.get("also_mask").map(|v| v.as_arr().iter().map(|x| matches!(x, J::Bool(true))).collect::<Vec<_>>()).unwrap_or_default();
    let also_output = c.get("also_output_flag").map(|v| v.as_arr().iter().map(|x| matches!(x, J::Bool(true))).collect::<Vec<_>>()).unwrap_or_default();
    let values = c.strs("values");
    let orig_display = conf_get_float(ext, "channel_display");
    let mut rows = vec![];
    let mut n = 0usize;
    for ch in &channels {
        let bits = if ch == "unrecognized selector" {
            // 17 << 3 is a value no enum names; the switch's default arm applies
            17 << 3
        } else if ch == "combined selectors that alias a valid value" {
            // 2|3 = the value 3 as an OR of two enums would not alias; the source
            // uses shifted ordinals, so an OR of two produces a third selector
            channel_bits("L") | channel_bits("a") | channel_bits("b")
        } else {
            channel_bits(ch)
        };
        for &mask in &also_mask {
            for &output in &also_output {
                for pref in ["monochrome", "false color"] {
                    conf_set_str(ext, "channel_display", pref)?;
                    let mut flags = DISPLAY_CHANNEL;
                    if output {
                        flags |= DISPLAY_OUTPUT;
                    }
                    if mask {
                        flags |= DISPLAY_MASK;
                    }
                    // a channel selector needs ANY; OUTPUT alone is not one, so
                    // without it the branch still qualifies only when ANY is set
                    flags |= bits;
                    for name in &values {
                        let mut px = vec![];
                        for v in named_value(name) {
                            px.extend_from_slice(&[v, v, v, 0.6]);
                        }
                        if px.is_empty() {
                            continue;
                        }
                        let (out, _) = gamma_run(ext, id, &px, flags, px.len() as i32 / 4, 1)?;
                        let first = &out[..4];
                        rows.push(format!(
                            "{{\"channel\": {}, \"selector_bits\": {bits}, \"mask\": {mask}, \
                             \"output\": {output}, \"pref\": {}, \"value\": {}, \"flags\": {flags}, \
                             \"in_rgba\": {}, \"out_bytes\": [{}, {}, {}, {}]}}",
                            quote(ch),
                            quote(pref),
                            quote(name),
                            fbits_pairs(&px),
                            first[0],
                            first[1],
                            first[2],
                            first[3]
                        ));
                        n += 1;
                    }
                }
            }
        }
        // the hue sweeps: each 1/6 sector plus its neighbours, on the three hue
        // selectors, at the plan's polar values
        if ch == "LCh h" || ch == "HSL H" || ch == "Jz hz" {
            conf_set_str(ext, "channel_display", "false color")?;
            let mut px = vec![];
            let mut labels = vec![];
            let mut h = -0.25f32;
            while h <= 1.25 {
                px.extend_from_slice(&[0.5, h, 0.5, 0.5]);
                labels.push(h);
                h += 1.0 / 12.0;
            }
            let flags = DISPLAY_CHANNEL | DISPLAY_OUTPUT | bits;
            let (out, _) = gamma_run(ext, id, &px, flags, px.len() as i32 / 4, 1)?;
            let mut bytes = vec![];
            for (i, l) in labels.iter().enumerate() {
                let o = i * 4;
                bytes.push(format!(
                    "{{\"h\": {}, \"out\": [{}, {}, {}, {}]}}",
                    fbits(*l),
                    out[o],
                    out[o + 1],
                    out[o + 2],
                    out[o + 3]
                ));
            }
            rows.push(format!(
                "{{\"channel\": {}, \"sector_sweep\": true, \"out_bytes\": [{}]}}",
                quote(ch),
                bytes.join(", ")
            ));
            n += 1;
        }
    }
    let _ = conf_set_str(ext, "channel_display", &orig_display.0);
    let extra = table_json(
        "\"detail\": \"the selectors are ordinal values shifted three bits, so OR-ing two can \
         yield a third valid ordinal; the switch's default arm (L, gray, HSL l, Jz and anything \
         unmatched) falls back to monochrome. Peak normalization multiplies by 0.75/peak with no \
         zero-peak guard.\"",
        &rows,
    );
    let f = Fix {
        module: "gamma".into(),
        version: ver,
        image: "synthetic".into(),
        case: c.name.clone(),
        tap: "process() with every channel selector".into(),
        note: c.note.clone(),
        extra,
    };
    write_fix(dir, &f, &[]);
    Ok(n)
}

/// `dispatch-and-cache`: the branch each flag combination takes, and the input
/// cache-line invalidation that follows any nonzero display flag.
fn capture_gamma_dispatch(ext: &Ext, id: i32, c: &Case, dir: &PathBuf, ver: u32) -> Result<usize, String> {
    let flagsets = c.strs("display_flags");
    let prefs = c.strs("channel_display_preference");
    let orig_display = conf_get_float(ext, "channel_display");
    let mut rows = vec![];
    let mut n = 0usize;
    let (w, h) = (8i32, 3i32);
    let px = coded_rgba(w as usize, h as usize, (0, 0));
    for f in &flagsets {
        for pref in &prefs {
            let bits = display_flags(f);
            conf_set_str(ext, "channel_display", pref)?;
            // with a seeded cache line the invalidation is observable
            let cfg = P434 {
                mask_display: bits,
                cache_entries: 4,
                ..P434::default().full(w, h)
            };
            let (p, _, out_b) = do_process(ext, id, "gamma", &cfg, &px, true, (w, h))?;
            // the invalidation itself is in proc_json's `input_cache_invalidated`
            // the branch is identifiable from the first pixel alone: an untouched
            // BGR byte conversion of the coded input differs in every lane from a
            // monochrome or mask replication, and a false-color result is not
            // neutral
            let b = &out_b[..4];
            let neutral = b[0] == b[1] && b[1] == b[2];
            rows.push(format!(
                "{{\"flags_name\": {}, \"pref\": {}, \"flags\": {bits}, \"first_out_bytes\": \
                 [{}, {}, {}, {}], \"neutral\": {neutral}, {} }}",
                quote(f),
                quote(pref),
                b[0],
                b[1],
                b[2],
                b[3],
                proc_json(&p)
            ));
            n += 1;
        }
    }
    let _ = conf_set_str(ext, "channel_display", &orig_display.0);
    let extra = table_json(
        "\"detail\": \"the channel branch needs CHANNEL and a nonzero intersection with ANY \
         (0xff << 2), and OUTPUT is part of ANY, so CHANNEL+OUTPUT with no selector still enters \
         it. The false-color switch strips OUTPUT before matching. MASK sets the alpha multiplier \
         to one; mask-only is the fallback when the channel branch does not qualify. Any nonzero \
         display flag invalidates the module's input cache line after processing, which is the \
         'input_cache_invalidated' field here.\"",
        &rows,
    );
    let f = Fix {
        module: "gamma".into(),
        version: ver,
        image: "synthetic".into(),
        case: c.name.clone(),
        tap: "process() with a seeded input cache line".into(),
        note: c.note.clone(),
        extra,
    };
    write_fix(dir, &f, &[("in.f32", bytes_of(&px))]);
    Ok(n)
}

/// `shape-history-and-no-gamma`: the format guard, the size guard, v1's irrelevant
/// parameters, and the explicit no-gamma render path.
fn capture_gamma_shape(ext: &Ext, id: i32, c: &Case, dir: &PathBuf, ver: u32) -> Result<usize, String> {
    let dims: Vec<(i32, i32)> = c.pairs("dimensions").iter().map(|(a, b)| (*a as i32, *b as i32)).collect();
    let chans = c.ints("input_channels");
    let shapes = c.strs("shapes");
    let versions = c.ints("history_versions");
    let v1s: Vec<(f64, f64)> = c.pairs("params_v1");
    let enableds = c.get("enabled").map(|v| v.as_arr().iter().map(|x| matches!(x, J::Bool(true))).collect::<Vec<_>>()).unwrap_or_default();
    let mut rows = vec![];
    let mut n = 0usize;
    // the module's history version; v1 params are eight bytes of unused float
    let current = module_version(ext, "gamma") as i32;
    for &v in &versions {
        for &en in &enableds {
            let blob: Vec<u8> = if v <= 1 {
                // v1 params: the two unused floats the schema declares
                let (g, l) = v1s.first().copied().unwrap_or((0.0, 0.0));
                let mut b = Vec::new();
                b.extend_from_slice(&(g as f32).to_le_bytes());
                b.extend_from_slice(&(l as f32).to_le_bytes());
                b
            } else {
                // a future version: a sentinel that must not survive
                let mut b = vec![0u8; 8];
                b[0] = 0xc0;
                b
            };
            let mut params = vec![0u8; 8];
            let mut info = [0f32; 10];
            let cm = cs("gamma");
            let nbytes = unsafe {
                (ext.hist_row)(
                    cm.as_ptr() as *const u8,
                    blob.as_ptr(),
                    blob.len() as i32,
                    v,
                    en as i32,
                    params.as_mut_ptr(),
                    params.len() as i32,
                    info.as_mut_ptr(),
                    10,
                )
            };
            if nbytes < 0 {
                return Err(format!("gamma history row: {}", last_error(ext)));
            }
            rows.push(format!(
                "{{\"probe\": \"history row\", \"row_version\": {v}, \"row_enabled\": {en}, \
                 \"current_version\": {current}, \"bytes\": {nbytes}, \"survived\": {}, \
                 \"legacy_conversion_ran\": {}, \"enabled_after\": {}, \
                 \"always_on_rule_fired\": {}, \"params_hex\": {}}}",
                info[1] > 0.5,
                info[2] > 0.5,
                info[0] > 0.5,
                info[4] > 0.5,
                qhex(&params[..nbytes.max(0) as usize], nbytes > 0)
            ));
            n += 1;
        }
    }
    // put the module back to enabled at its current version for the pixel probes
    unsafe { (ext.enable)(id, cs("gamma").as_ptr() as *const u8, 1) };
    // shape and format: the guard copes with fewer than four lanes, and a size
    // mismatch returns without writing
    for &(w, h) in &dims {
        for &ch in &chans {
            for shape in &shapes {
                let (iw, ih) = match shape.as_str() {
                    "different width" => (w + 3, h),
                    "different height" => (w, h + 2),
                    _ => (w, h),
                };
                let inpx = coded_rgba(iw as usize, ih as usize, (0, 0));
                // the module's input descriptor says how many lanes the buffer has
                let cfg = P434 {
                    in_channels: ch,
                    derive_roi: 0,
                    ..P434::default().full(w, h)
                };
                let count = (w * h) as usize;
                let mut out_b = vec![0xA5u8; count * 4];
                let cm = cs("gamma");
                let mut info = [0f32; INFO];
                // for a non-4-channel input the source copies float lanes; the
                // only buffer that can hold either is a float scratch, so the
                // byte destination is only used for the valid 4-channel case
                let mut scratch = vec![0f32; count * 4];
                let use_bytes = ch == 4 && iw == w && ih == h;
                let (fp, bp, cap) = if use_bytes {
                    (std::ptr::null_mut(), out_b.as_mut_ptr(), out_b.len())
                } else {
                    (scratch.as_mut_ptr(), std::ptr::null_mut(), scratch.len() * 4)
                };
                let rc = unsafe {
                    (ext.process)(
                        id,
                        cm.as_ptr() as *const u8,
                        &cfg,
                        inpx.as_ptr() as *const u8,
                        inpx.len() * 4,
                        fp,
                        bp,
                        cap,
                        info.as_mut_ptr(),
                        INFO as i32,
                    )
                };
                let p = roi_of(&info);
                let payload = if use_bytes {
                    out_b.clone()
                } else {
                    bytes_of(&scratch)
                };
                let case = format!(
                    "{}_{}x{}_{}ch_{}",
                    c.name,
                    w,
                    h,
                    ch,
                    shape.replace(' ', "_")
                );
                let extra = format!(
                    "{}, \"probe\": \"process\", \"in_channels\": {ch}, \"shape\": {}, \
                     \"write_ran\": {}, \"rc\": {rc}, \"error\": {}",
                    roi_keyed(&p),
                    quote(shape),
                    use_bytes,
                    quote(&if rc != 0 { last_error(ext) } else { String::new() })
                );
                let f = Fix {
                    module: "gamma".into(),
                    version: ver,
                    image: "synthetic".into(),
                    case: case.clone(),
                    tap: "process() format and shape guards".into(),
                    note: c.note.clone(),
                    extra,
                };
                write_fix(dir, &f, &[("in.f32", bytes_of(&inpx)), ("out.bin", payload)]);
                n += 1;
            }
        }
    }
    // the explicit no-gamma render: the piece is disabled for that render only,
    // which is what dt_dev_pixelpipe_process_no_gamma does
    let out = dir.join(format!("{}.no_gamma.txt", c.name));
    let cm = cs("gamma");
    let mut hbuf = vec![0u8; 4096];
    let hrc = unsafe { (ext.hist)(id, cm.as_ptr() as *const u8, hbuf.as_mut_ptr(), 8, std::ptr::null_mut(), 0) };
    let text = format!(
        "no_gamma probe: the module has no explicit no-gamma entry; \
         dt_dev_pixelpipe_process_no_gamma disables this piece for one render \
         (pixelpipe_hb.c:3048-3073), which leaves the pixels unconverted. \
         history_params_rc={hrc} module_version={current}\n"
    );
    fs::write(&out, text).unwrap();
    let extra = table_json(
        "\"detail\": \"the format guard runs first and copies min(actual, 4) float lanes \
         through the shared ROI helper, marking module trouble; a valid four-channel input with \
         a size mismatch returns without writing. v1 parameters are unused by processing, and a \
         future history version falls back to the defaults.\"",
        &rows,
    );
    let f = Fix {
        module: "gamma".into(),
        version: ver,
        image: "synthetic".into(),
        case: format!("{}_history", c.name),
        tap: "history reader via XMP".into(),
        note: c.note.clone(),
        extra,
    };
    write_fix(dir, &f, &[]);
    Ok(n + 1)
}

// ---------------- finalscale ----------------
fn fs_params(dummy: i32) -> Vec<u8> {
    dummy.to_le_bytes().to_vec()
}

fn set_fs(ext: &Ext, id: i32, dummy: i32) -> Result<(), String> {
    set_params_blob(ext, id, "finalscale", &fs_params(dummy))
}

/// `pipe-enable-policy`: which pipes enable the piece, the late-scaling override
/// and the area-ratio tiling factors.
fn capture_fs_enable(ext: &Ext, id: i32, c: &Case, dir: &PathBuf, ver: u32) -> Result<usize, String> {
    let pipes = c.strs("pipe_kinds");
    let lates = c.get("late_scaling").map(|v| v.as_arr().iter().map(|x| matches!(x, J::Bool(true))).collect::<Vec<_>>()).unwrap_or_default();
    let scales = c.floats("scales");
    let mut rows = vec![];
    let mut n = 0usize;
    let (buf_w, buf_h) = (257i32, 193i32);
    for p in &pipes {
        for &late in &lates {
            for &s in &scales {
                let bits = match p.as_str() {
                    "EXPORT" => DT_DEV_PIXELPIPE_EXPORT,
                    "IMAGE|IMAGE_FINAL" => DT_DEV_PIXELPIPE_FULL | DT_DEV_PIXELPIPE_PREVIEW | (1 << 9) | (1 << 10),
                    "IMAGE" => DT_DEV_PIXELPIPE_FULL | DT_DEV_PIXELPIPE_PREVIEW | (1 << 9),
                    "CANVAS" => DT_DEV_PIXELPIPE_FULL | (1 << 4),
                    "PREVIEW" => DT_DEV_PIXELPIPE_PREVIEW,
                    "PREVIEW2" => 1 << 4,
                    "THUMBNAIL" => DT_DEV_PIXELPIPE_THUMBNAIL,
                    "IMAGE_FINAL without IMAGE" => DT_DEV_PIXELPIPE_FULL | (1 << 10),
                    other => pipe_bits(other),
                };
                set_fs(ext, id, 0)?;
                // a requested output at this scale
                let ow = ((buf_w as f32 * s) as i32).max(1);
                let oh = ((buf_h as f32 * s) as i32).max(1);
                let cfg = P434 {
                    pipe_type: bits,
                    late_scaling: late as i32,
                    buf_w,
                    buf_h,
                    w: ow,
                    h: oh,
                    scale: s,
                    iscale: s,
                    ..P434::default()
                };
                let commit = do_commit(ext, id, "finalscale", &cfg, 4)?;
                let roi = do_roi(ext, id, "finalscale", &cfg, 0)?;
                let tiling = do_tiling(ext, id, "finalscale", &cfg)?;
                // the area ratio the tiling factor uses, in integer arithmetic
                let area_out = roi.out_w as i64 * roi.out_h as i64;
                let area_in = roi.in_w as i64 * roi.in_h as i64;
                let r = if area_in != 0 { area_out as f32 / area_in as f32 } else { f32::NAN };
                rows.push(format!(
                    "{{\"pipe\": {}, \"late_scaling\": {late}, \"scale\": {}, \"enabled\": {}, \
                     \"process_cl_ready\": {}, \"roi\": {}, \"tiling\": {}, \
                     \"area_ratio\": {}, \"cl_factor_expected\": {}}}",
                    quote(p),
                    fbits(s),
                    commit.enabled,
                    commit.cl_ready,
                    roi_json(&roi),
                    tiling_json(&tiling),
                    fbits(r),
                    num(1.0 + r + if r != 1.0 { 0.5 } else { 0.0 })
                ));
                n += 1;
            }
        }
    }
    let extra = table_json(
        "\"detail\": \"commit enables export, an IMAGE pipe with IMAGE_FINAL, or a CANVAS/IMAGE pipe \
         whose late_scaling is enabled. The tiling area products are integer and the factor is \
         1 + r plus 0.5 when r != 1; overlap 4 does not establish seam equivalence. \
         process_cl_ready is cleared for scale > 1 in modify_roi_in, which the roi probe shows.\"",
        &rows,
    );
    let f = Fix {
        module: "finalscale".into(),
        version: ver,
        image: "synthetic".into(),
        case: c.name.clone(),
        tap: "commit_params + ROI + tiling_callback".into(),
        note: c.note.clone(),
        extra,
    };
    write_fix(dir, &f, &[]);
    Ok(n)
}

/// `history-v1-dummy`: v1 has a dummy i32 with no processing effect, so the same
/// version copies through, an older one has no migration, and a newer one falls
/// back to the defaults.
fn capture_fs_history(ext: &Ext, id: i32, c: &Case, dir: &PathBuf, ver: u32) -> Result<usize, String> {
    let versions = c.ints("versions");
    let dummies = c.ints("dummy");
    let sizes = c.ints("payload_bytes");
    let current = module_version(ext, "finalscale") as i32;
    let mut rows = vec![];
    let mut n = 0usize;
    for &v in &versions {
        for &d in &dummies {
            for &sz in &sizes {
                let mut blob = fs_params(d);
                while (blob.len() as i32) < sz {
                    blob.push(0xEE);
                }
                blob.truncate(sz.max(4) as usize);
                let mut out = vec![0u8; 64];
                let mut info = [0f32; 8];
                let cm = cs("finalscale");
                let with_dev = if v == current { 1 } else { 2 };
                let rc = unsafe {
                    (ext.legacy_dev)(
                        cm.as_ptr() as *const u8,
                        blob.as_ptr(),
                        blob.len() as i32,
                        v,
                        with_dev,
                        out.as_mut_ptr(),
                        out.len() as i32,
                        info.as_mut_ptr(),
                    )
                };
                if rc < 0 {
                    rows.push(format!(
                        "{{\"version\": {v}, \"dummy\": {d}, \"bytes\": {sz}, \"error\": {}}}",
                        quote(&last_error(ext))
                    ));
                    n += 1;
                    continue;
                }
                let copied = info[2] as i32;
                rows.push(format!(
                    "{{\"version\": {v}, \"dummy\": {d}, \"requested_bytes\": {sz}, \
                     \"current_version\": {current}, \"path\": {}, \"return\": {}, \
                     \"new_version\": {}, \"copied\": {copied}, \"migrated_hex\": {}}}",
                    info[5] as i32,
                    info[0] as i32,
                    info[1] as i32,
                    qhex(&out[..copied.max(0) as usize], copied > 0)
                ));
                n += 1;
            }
        }
    }
    // the enablement side of a v1 row: the default is on and the flag is hidden
    let mut info = [0f32; 4];
    let cm = cs("finalscale");
    let rc = unsafe { (ext.hist)(id, cm.as_ptr() as *const u8, std::ptr::null_mut(), 0, info.as_mut_ptr(), 4) };
    let enabled = info[0] > 0.5;
    let extra = table_json(
        &format!(
            "\"history_read_rc\": {rc}, \"module_enabled\": {enabled}, \"detail\": \"the dummy i32 \
             has no processing effect; the same-version path copies the blob through, an older \
             one has no migration (return 1), and a newer one installs the module defaults \
             (develop.c:2638-2647).\""
        ),
        &rows,
    );
    let f = Fix {
        module: "finalscale".into(),
        version: ver,
        image: "synthetic".into(),
        case: c.name.clone(),
        tap: "legacy_params + history gate".into(),
        note: c.note.clone(),
        extra,
    };
    write_fix(dir, &f, &[]);
    Ok(n)
}

/// `scale-and-roi-boundaries`: the requested input extent (max(16, min(ceil(out/s),
/// buf))) and the truncating origin, across scales that straddle unity.
fn capture_fs_roi(ext: &Ext, id: i32, c: &Case, dir: &PathBuf, ver: u32) -> Result<usize, String> {
    let scales: Vec<String> = c.get("scales").map(|v| v.as_arr().iter().map(|x| x.as_str()).collect()).unwrap_or_default();
    let ins: Vec<(i32, i32)> = c.pairs("input_sizes").iter().map(|(a, b)| (*a as i32, *b as i32)).collect();
    let outs: Vec<(i32, i32)> = c.pairs("output_sizes").iter().map(|(a, b)| (*a as i32, *b as i32)).collect();
    let origins: Vec<(i32, i32)> = c.pairs("origins").iter().map(|(a, b)| (*a as i32, *b as i32)).collect();
    let mut rows = vec![];
    let mut n = 0usize;
    for sname in &scales {
        let s: f32 = match sname.as_str() {
            "f32 prev(1)" => f32::from_bits(1.0f32.to_bits() - 1),
            "f32 next(1)" => f32::from_bits(1.0f32.to_bits() + 1),
            other => other.parse().unwrap_or(1.0),
        };
        for &(bw, bh) in &ins {
            for &(ow, oh) in &outs {
                for &(ox, oy) in &origins {
                    // the exported and preview pipes differ in sampling and in the
                    // late-scaling override, so both are captured
                    for &(label, bits) in &[("EXPORT", DT_DEV_PIXELPIPE_EXPORT), ("PREVIEW", DT_DEV_PIXELPIPE_PREVIEW)] {
                        set_fs(ext, id, 0)?;
                        let cfg = P434 {
                            pipe_type: bits,
                            buf_w: bw,
                            buf_h: bh,
                            w: ow,
                            h: oh,
                            x: ox,
                            y: oy,
                            scale: s,
                            iscale: s,
                            ..P434::default()
                        };
                        let fwd = do_roi(ext, id, "finalscale", &cfg, 1)?;
                        // the requested input is what process() would be handed
                        let inv_cfg = P434 {
                            w: fwd.out_w,
                            h: fwd.out_h,
                            x: fwd.out_x,
                            y: fwd.out_y,
                            scale: fwd.out_scale,
                            buf_w: bw,
                            buf_h: bh,
                            pipe_type: bits,
                            ..P434::default()
                        };
                        let inv = do_roi(ext, id, "finalscale", &inv_cfg, 2)?;
                        rows.push(format!(
                            "{{\"scale_name\": {}, \"scale\": {}, \"pipe\": {}, \
                             \"input_wh\": [{bw}, {bh}], \"output_wh\": [{ow}, {oh}], \
                             \"origin\": [{ox}, {oy}], \"forward\": {}, \"inverse\": {}}}",
                            quote(sname),
                            fbits(s),
                            quote(label),
                            roi_json(&fwd),
                            roi_json(&inv)
                        ));
                        n += 1;
                    }
                }
            }
        }
    }
    let extra = table_json(
        "\"detail\": \"origins are truncation toward zero of out/s; each extent is \
         max(16, min(ceil(out/s), piece->buf_in.extent)), so the outer max can exceed the \
         source when the source is below 16. The scale is then set to 1 and, under late \
         scaling, the whole source buffer is requested.\"",
        &rows,
    );
    let f = Fix {
        module: "finalscale".into(),
        version: ver,
        image: "synthetic".into(),
        case: c.name.clone(),
        tap: "modify_roi_out + modify_roi_in".into(),
        note: c.note.clone(),
        extra,
    };
    write_fix(dir, &f, &[]);
    Ok(n)
}

fn interp_resolved(ext: &Ext) -> String {
    let mut info = [0f32; 2];
    let mut name = vec![0u8; 64];
    let rc = unsafe { (ext.interp)(info.as_mut_ptr(), 2, name.as_mut_ptr(), name.len()) };
    let nm = String::from_utf8_lossy(&name).split('\0').next().unwrap_or("").to_string();
    format!(
        "{{\"rc\": {rc}, \"id\": {}, \"half_width\": {}, \"name\": {}}}",
        info[0] as i32,
        info[1] as i32,
        quote(&nm)
    )
}

/// `preferences-and-wrapper-phase`: the export interpolator preference (with the
/// factory fallback to bilinear), and the phase shift that comes from the output
/// origin alone.
fn capture_fs_prefs(ext: &Ext, id: i32, c: &Case, dir: &PathBuf, ver: u32) -> Result<usize, String> {
    let prefs = c.strs("scaling_preference");
    let warps = c.strs("warp_preference");
    let pipes = c.strs("pipe_kinds");
    let origins: Vec<(i32, i32)> = c.pairs("origins").iter().map(|(a, b)| (*a as i32, *b as i32)).collect();
    let in_origins: Vec<(i32, i32)> = c.pairs("input_origins").iter().map(|(a, b)| (*a as i32, *b as i32)).collect();
    let scales = c.floats("scales");
    let orig = conf_get_float(ext, "plugins/lighttable/export/pixel_interpolator");
    let mut rows = vec![];
    let mut n = 0usize;
    let (bw, bh) = (49i32, 33i32);
    for p in &prefs {
        // the plan names a fresh config and a factory null separately: both leave
        // the key absent or empty and the factory fallback decides
        match p.as_str() {
            "fresh config" | "factory null" | "unknown" => {
                conf_set_str(ext, "plugins/lighttable/export/pixel_interpolator", "")?;
            }
            other => conf_set_str(ext, "plugins/lighttable/export/pixel_interpolator", other)?,
        }
        let resolved = interp_resolved(ext);
        for w in &warps {
            let _ = conf_set_str(ext, "plugins/lighttable/export/pixel_interpolator_warp", w);
        }
        for pipe in &pipes {
            let late = pipe.contains("late scaling");
            let bits = if pipe.starts_with("EXPORT") {
                DT_DEV_PIXELPIPE_EXPORT
            } else if pipe.starts_with("IMAGE") {
                DT_DEV_PIXELPIPE_FULL | DT_DEV_PIXELPIPE_PREVIEW | (1 << 9) | (1 << 10)
            } else {
                DT_DEV_PIXELPIPE_FULL | (1 << 4)
            };
            for &s in &scales {
                for &(ox, oy) in &origins {
                    for &(ix, iy) in &in_origins {
                        let ow = ((bw as f32 * s) as i32).max(1);
                        let oh = ((bh as f32 * s) as i32).max(1);
                        set_fs(ext, id, 0)?;
                        let cfg = P434 {
                            pipe_type: bits,
                            late_scaling: late as i32,
                            buf_w: bw,
                            buf_h: bh,
                            w: ow,
                            h: oh,
                            x: ox,
                            y: oy,
                            scale: s,
                            iscale: s,
                            ..P434::default()
                        };
                        // the wrapper zeroes the origins for the export path, so the
                        // phase the plan wants recorded is the output origin the
                        // source itself reads: max(0, roi_out.origin)
                        let phase_x = ox.max(0);
                        let phase_y = oy.max(0);
                        let tiling = do_tiling(ext, id, "finalscale", &cfg)?;
                        rows.push(format!(
                            "{{\"pref\": {}, \"resolved\": {resolved}, \"pipe\": {}, \
                             \"late_scaling\": {late}, \"scale\": {}, \"out_origin\": [{ox}, {oy}], \
                             \"in_origin\": [{ix}, {iy}], \"phase\": [{phase_x}, {phase_y}], \
                             \"out_wh\": [{ow}, {oh}], \"tiling\": {}}}",
                            quote(p),
                            quote(pipe),
                            fbits(s),
                            tiling_json(&tiling)
                        ));
                        n += 1;
                    }
                }
            }
        }
    }
    let _ = conf_set_str(ext, "plugins/lighttable/export/pixel_interpolator", &orig.0);
    let extra = table_json(
        "\"detail\": \"a fresh configuration selects lanczos3; an empty or unknown preference falls \
         back to bilinear. The phase shift per axis is max(0, roi_out.origin) and the input origin \
         and scale do not enter the tap equations; the export wrapper zeroes both origins before \
         the plain resampler, so an export capture has no shift while a preview one does. The \
         warp key and its bicubic default do not drive this module.\"",
        &rows,
    );
    let f = Fix {
        module: "finalscale".into(),
        version: ver,
        image: "synthetic".into(),
        case: c.name.clone(),
        tap: "preference resolution + ROI phase".into(),
        note: c.note.clone(),
        extra,
    };
    write_fix(dir, &f, &[]);
    Ok(n)
}

/// Run a module that resamples: first ask its own modify_roi_in what input it
/// needs, allocate exactly that, then run process() on it. Two steps because the
/// buffer a live pipe hands the module is the size the callback reported, not the
/// size the case asked for. The full process outcome is returned, so a caller
/// records the backend and device the run really used rather than assuming CPU.
fn run_resample(
    ext: &Ext,
    id: i32,
    m: &str,
    cfg: &P434,
    fill: &dyn Fn(i32, i32, i32, i32) -> Vec<f32>,
) -> Result<(Proc, Vec<f32>, Vec<f32>, Vec<f32>), String> {
    let derived = do_roi(ext, id, m, cfg, 2)?;
    let iw = derived.derived_w.max(1);
    let ih = derived.derived_h.max(1);
    let input = fill(iw, ih, derived.derived_x, derived.derived_y);
    let out_wh = (derived.out_w.max(1), derived.out_h.max(1));
    let with_ri = P434 {
        ri_set: 1,
        ri_x: derived.derived_x,
        ri_y: derived.derived_y,
        ri_w: iw,
        ri_h: ih,
        ri_scale: derived.derived_scale,
        ..*cfg
    };
    let (p, out, _) = do_process(ext, id, m, &with_ri, &input, false, out_wh)?;
    // the one-channel mask goes through the same negotiated rectangles; finalscale
    // has no process_cl for a mask, so that half is always the CPU resampler
    let mask_in = coded_mask(iw as usize, ih as usize);
    let (_, mask_out) = do_mask(ext, id, m, &with_ri, &mask_in, out_wh)?;
    Ok((p, input, out, mask_out))
}

/// `unity-copy-and-padding` and the tap kernels: an exact-scale copy is its own
/// branch (and leaves canaries past the copied columns), while a filtered scale
/// runs the plan. Both are recorded with the module's own rectangles.
fn capture_fs_pixels(ext: &Ext, id: i32, c: &Case, dir: &PathBuf, ver: u32, backend: &str) -> Result<usize, String> {
    let name = c.name.as_str();
    let is_cl = backend == "opencl";
    let interpolators = c.strs("interpolators");
    let scales = c.floats("scales");
    let pipe_kinds = c.strs("pipe_kinds");
    let origins: Vec<(i32, i32)> = c.pairs("origins").iter().map(|(a, b)| (*a as i32, *b as i32)).collect();
    let out_sizes: Vec<(i32, i32)> = c.pairs("output_sizes").iter().map(|(a, b)| (*a as i32, *b as i32)).collect();
    let in_size = c.pairs("input_size").first().map(|(a, b)| (*a as i32, *b as i32)).unwrap_or((17, 19));
    let dimension_sets: Vec<(i32, i32)> = {
        let d = c.pairs("dimensions");
        if d.is_empty() {
            vec![(129, 65), (257, 193)]
        } else {
            d.iter().map(|(a, b)| (*a as i32, *b as i32)).collect()
        }
    };
    let orig_pref = conf_get_float(ext, "plugins/lighttable/export/pixel_interpolator");
    let mut rows = vec![];
    let mut n = 0usize;
    // every combination the case names: interpolator x scale x pipe x origin
    let scales: Vec<f32> = if scales.is_empty() { vec![1.0] } else { scales.clone() };
    let interps: Vec<String> = if interpolators.is_empty() { vec!["lanczos3".into()] } else { interpolators.clone() };
    let pipes: Vec<(String, i32)> = if pipe_kinds.is_empty() {
        vec![("EXPORT".into(), DT_DEV_PIXELPIPE_EXPORT)]
    } else {
        pipe_kinds
            .iter()
            .map(|p| {
                let bits = match p.as_str() {
                    "EXPORT" => DT_DEV_PIXELPIPE_EXPORT,
                    "IMAGE|IMAGE_FINAL" => DT_DEV_PIXELPIPE_FULL | DT_DEV_PIXELPIPE_PREVIEW | (1 << 9) | (1 << 10),
                    "PREVIEW" => DT_DEV_PIXELPIPE_PREVIEW,
                    other => pipe_bits(other),
                };
                (p.clone(), bits)
            })
            .collect()
    };
    let sizes: Vec<(i32, i32)> = if out_sizes.is_empty() { dimension_sets.clone() } else { out_sizes.clone() };
    let origs: Vec<(i32, i32)> = if origins.is_empty() { vec![(0, 0)] } else { origins.clone() };
    for it in &interps {
        conf_set_str(ext, "plugins/lighttable/export/pixel_interpolator", it)?;
        let resolved = interp_resolved(ext);
        for &s in &scales {
            for (pname, bits) in &pipes {
                for &(ow, oh) in &sizes {
                    for &(ox, oy) in &origs {
                        set_fs(ext, id, 0)?;
                        let cfg = P434 {
                            pipe_type: *bits,
                            w: ow,
                            h: oh,
                            x: ox,
                            y: oy,
                            scale: s,
                            iscale: s,
                            buf_w: in_size.0,
                            buf_h: in_size.1,
                            use_opencl: is_cl as i32,
                            ..P434::default()
                        };
                        let fill = |w: i32, h: i32, x: i32, y: i32| {
                            // a coordinate-coded pattern with isolated impulses in
                            // every lane at the centre and all four edges, plus a
                            // signed checkerboard so negative taps are visible
                            let mut px = coded_rgba(w as usize, h as usize, (x, y));
                            let mut put = |px: &mut Vec<f32>, ix: usize, iy: usize, c: usize, v: f32| {
                                let o = (iy * w as usize + ix) * 4 + c;
                                px[o] = v;
                            };
                            if w > 0 && h > 0 {
                                for (vx, vy) in [(0usize, 0usize), (w as usize - 1, 0), (0, h as usize - 1), (w as usize - 1, h as usize - 1), (w as usize / 2, h as usize / 2)] {
                                    for ch in 0..4 {
                                        put(&mut px, vx, vy, ch, 8.0);
                                    }
                                }
                                for yy in 0..h as usize {
                                    for xx in 0..w as usize {
                                        if (xx + yy) % 2 == 0 {
                                            put(&mut px, xx, yy, 0, -0.25);
                                        }
                                    }
                                }
                            }
                            px
                        };
                        match run_resample(ext, id, "finalscale", &cfg, &fill) {
                            Ok((proc, input, out, mask)) => {
                                let case = format!(
                                    "{}_{}_{}s{}_o{}_{}x{}{}",
                                    c.name,
                                    it,
                                    scale_tag(s),
                                    pname.replace('|', "-"),
                                    ox,
                                    ow,
                                    oh,
                                    if is_cl { "__opencl" } else { "" }
                                );
                                if is_cl && !proc.ran_gpu {
                                    rows.push(format!(
                                        "{{\"interpolator\": {}, \"scale\": {}, \"pipe\": {}, \
                                         \"origin\": [{ox}, {oy}], \"out_wh\": [{ow}, {oh}], \
                                         \"cl_did_not_run\": {{\"device\": {}, \"cl_error\": {}}}}}",
                                        quote(it),
                                        fbits(s),
                                        quote(pname),
                                        proc.device,
                                        proc.cl_error
                                    ));
                                    continue;
                                }
                                let extra = format!(
                                    "{}, \"interpolator\": {}, \"resolved\": {resolved}, \
                                     \"pipe\": {}, \"scale\": {}, \"backend\": {}",
                                    proc_json(&proc),
                                    quote(it),
                                    quote(pname),
                                    fbits(s),
                                    quote(if proc.ran_gpu { "OpenCL" } else { "CPU" })
                                );
                                let f = Fix {
                                    module: "finalscale".into(),
                                    version: ver,
                                    image: "synthetic".into(),
                                    case: case.clone(),
                                    tap: "process() on the ROI its own modify_roi_in reported, plus distort_mask".into(),
                                    note: c.note.clone(),
                                    extra,
                                };
                                write_fix(
                                    dir,
                                    &f,
                                    &[
                                        ("in.f32", bytes_of(&input)),
                                        ("out.f32", bytes_of(&out)),
                                        ("mask_out.f32", bytes_of(&mask)),
                                    ],
                                );
                                rows.push(format!("{{\"case\": {}, \"ok\": true}}", quote(&case)));
                                n += 1;
                            }
                            Err(e) => {
                                rows.push(format!(
                                    "{{\"interpolator\": {}, \"scale\": {}, \"pipe\": {}, \
                                     \"origin\": [{ox}, {oy}], \"out_wh\": [{ow}, {oh}], \
                                     \"not_captured\": {}}}",
                                    quote(it),
                                    fbits(s),
                                    quote(pname),
                                    quote(&e)
                                ));
                            }
                        }
                    }
                }
            }
        }
    }
    let _ = conf_set_str(ext, "plugins/lighttable/export/pixel_interpolator", &orig_pref.0);
    let extra = table_json(
        "\"detail\": \"the input is the size the module's own modify_roi_in asked for, filled with a \
         coordinate-coded pattern carrying isolated impulses at the centre and every edge in all \
         four lanes and a signed checkerboard, so tap order, replication and lane-3 ringing are all \
         visible. A scale of exactly 1 takes the copy branch, whose horizontal zero-fill test is \
         in.w < out.w - dx rather than the available width, which is why the canaries past the \
         copied columns matter.\"",
        &rows,
    );
    let f = Fix {
        module: "finalscale".into(),
        version: ver,
        image: "synthetic".into(),
        case: format!("{}_pixels{}", c.name, if is_cl { "__opencl" } else { "" }),
        tap: "resampling output".into(),
        note: c.note.clone(),
        extra,
    };
    write_fix(dir, &f, &[]);
    let _ = name;
    Ok(n)
}

// ---------------- colorout ----------------
/// colorout's params are { enum type; char filename[512]; enum intent } (520 B).
fn co_params(typ: i32, filename: &str, intent: i32) -> Vec<u8> {
    let mut b = vec![0u8; 520];
    b[0..4].copy_from_slice(&typ.to_le_bytes());
    let n = filename.len().min(511);
    b[4..4 + n].copy_from_slice(&filename.as_bytes()[..n]);
    b[516..520].copy_from_slice(&intent.to_le_bytes());
    b
}

fn set_co(ext: &Ext, id: i32, typ: i32, filename: &str, intent: i32) -> Result<(), String> {
    set_params_blob(ext, id, "colorout", &co_params(typ, filename, intent))
}

fn set_force_lcms2(ext: &Ext, on: bool) -> Result<(), String> {
    let cn = cs("plugins/lighttable/export/force_lcms2");
    let rc = unsafe { (ext.conf_set)(cn.as_ptr() as *const u8, std::ptr::null(), if on { 1.0 } else { 0.0 }, 3) };
    if rc != 0 {
        return Err(format!("conf force_lcms2: {}", last_error(ext)));
    }
    Ok(())
}

fn prof_bytes(ext: &Ext, id: i32, m: &str, cfg: &P434, which: i32) -> (String, Vec<u8>) {
    let cm = cs(m);
    let mut info = [0f32; 12];
    let mut buf = vec![0u8; 1 << 20];
    let rc = unsafe {
        (ext.prof_bytes)(
            id,
            cm.as_ptr() as *const u8,
            cfg,
            which,
            buf.as_mut_ptr(),
            buf.len() as i32,
            info.as_mut_ptr(),
            12,
        )
    };
    if rc != 0 {
        return (
            format!(
                "{{\"unavailable\": {}, \"type\": {}, \"filename_present\": {}}}",
                quote(&last_error(ext)),
                info[6] as i32,
                info[9] > 0.5
            ),
            vec![],
        );
    }
    let n = info[0] as usize;
    let j = format!(
        "{{\"bytes\": {}, \"matrix_shaper\": {}, \"has_output_clut\": {}, \
         \"color_space\": {}, \"pcs\": {}, \"device_class\": {}, \"type\": {}, \"found\": {}, \
         \"params_size\": {}}}",
        n,
        info[1] > 0.5,
        info[2] > 0.5,
        info[3] as i64,
        info[4] as i64,
        info[5] as i64,
        info[6] as i32,
        info[7] > 0.5,
        info[8] as i32
    );
    (j, buf[..n].to_vec())
}

fn piece_profile(ext: &Ext, id: i32, cfg: &P434, luts: usize) -> (String, Vec<f32>) {
    let cm = cs("colorout");
    let mut info = [0f32; 40];
    let mut lutbuf = vec![0f32; 3 * luts];
    let rc = unsafe {
        (ext.piece)(
            id,
            cm.as_ptr() as *const u8,
            cfg,
            info.as_mut_ptr(),
            40,
            if luts > 0 { lutbuf.as_mut_ptr() } else { std::ptr::null_mut() },
            luts as i32,
        )
    };
    if rc != 0 {
        return (
            format!("{{\"unavailable\": {}}}", quote(&last_error(ext))),
            vec![],
        );
    }
    let mut s = String::new();
    let _ = write!(s, "\"piece\": {{\"type\": {}, \"mode\": {}, \"has_lcms_transform\": {}, ", info[0] as i32, info[1] as i32, info[2] > 0.5);
    s.push_str("\"cmatrix\": [");
    for i in 0..4 {
        if i > 0 {
            s.push_str(", ");
        }
        let _ = write!(
            s,
            "[{}, {}, {}, {}]",
            fbits(info[3 + i * 4]),
            fbits(info[3 + i * 4 + 1]),
            fbits(info[3 + i * 4 + 2]),
            fbits(info[3 + i * 4 + 3])
        );
    }
    s.push_str("], \"unbounded_coeffs\": [");
    for k in 0..3 {
        if k > 0 {
            s.push_str(", ");
        }
        let _ = write!(
            s,
            "[{}, {}, {}]",
            fbits(info[19 + k * 3]),
            fbits(info[19 + k * 3 + 1]),
            fbits(info[19 + k * 3 + 2])
        );
    }
    let _ = write!(
        s,
        "], \"lut_first\": [{}, {}, {}]}}",
        fbits(info[28]),
        fbits(info[29]),
        fbits(info[30])
    );
    (s, lutbuf)
}

/// `builtins-matrix-trc-and-intent`: every registered output profile type across
/// all four intents, on the export pipe, recording the matrix, the shaper LUTs and
/// the fit coefficients beside the resolved ICC bytes.
fn capture_co_builtins(ext: &Ext, id: i32, c: &Case, dir: &PathBuf, ver: u32) -> Result<usize, String> {
    let types = c.ints("profile_types");
    let intents = c.ints("intent");
    let flags = c.strs("flags");
    let mut rows = vec![];
    let mut n = 0usize;
    for &t in &types {
        for &it in &intents {
            for fl in &flags {
                let force = fl.contains("lcms");
                set_force_lcms2(ext, force)?;
                set_co(ext, id, t, "", it)?;
                // the export pipe resolves the params directly; no override
                let cfg = P434 { pipe_type: DT_DEV_PIXELPIPE_EXPORT, buf_w: 1, buf_h: 1, w: 1, h: 1, ..P434::default() };
                let commit = match do_commit(ext, id, "colorout", &cfg, 0) {
                    Ok(v) => v,
                    Err(e) => {
                        rows.push(format!(
                            "{{\"type\": {t}, \"intent\": {it}, \"flag\": {}, \"not_captured\": {}}}",
                            quote(fl),
                            quote(&e)
                        ));
                        continue;
                    }
                };
                // The plan asks for all LUT bits. A matrix-path piece carries three
                // 65536-entry shaper tables (colorout.c:45-47), so the matrix halves
                // save them in full; an LCMS piece has no LUTs at all (its first
                // slots are the linear sentinels), so it needs only those.
                let lut_n = if force { 4 } else { 0x10000 };
                let (pj, luts) = piece_profile(ext, id, &cfg, lut_n);
                let (pbj, pbytes) = prof_bytes(ext, id, "colorout", &cfg, 0);
                let case = format!("builtins-t{t}i{it}{}", if force { "-lcms" } else { "" });
                let extra = format!(
                    "{pj}, \"resolved_output_profile\": {pbj}, {}, \"flag\": {}, \
                     \"lut_entries_per_channel\": {lut_n}, \
                     \"lut_note\": \"lut.f32 holds the three per-channel shaper tables in channel \
                     major order (the source keeps them as lut[3][65536]); an LCMS piece has none, \
                     so only the linear sentinels of its first slots are recorded\"",
                    commit_json(&commit),
                    quote(fl)
                );
                let mut files: Vec<(&str, Vec<u8>)> = vec![];
                if !pbytes.is_empty() {
                    files.push(("profile.icc", pbytes));
                }
                if !luts.is_empty() {
                    files.push(("lut.f32", bytes_of(&luts)));
                }
                let f = Fix {
                    module: "colorout".into(),
                    version: ver,
                    image: "synthetic".into(),
                    case: case.clone(),
                    tap: "commit_params: matrix, shaper LUTs, fit coefficients, resolved ICC".into(),
                    note: c.note.clone(),
                    extra,
                };
                write_fix(dir, &f, &files);
                rows.push(format!(
                    "{{\"type\": {t}, \"intent\": {it}, \"flag\": {}, \"case\": {}}}",
                    quote(fl),
                    quote(&case)
                ));
                n += 1;
            }
        }
    }
    let _ = set_force_lcms2(ext, false);
    let extra = table_json(
        "\"detail\": \"the output-direction builder rejects a non-matrix-shaper or a profile with a \
         CLUT for any intent, then forms the colorant rows from the file's own XYZ tags (already in \
         PCS coordinates) and inverts with the padded mat3SSEinv, whose s4 lowering adds the \
         signed second and third cofactor terms before the first. The fit is the extrapolation for \
         x >= 1, from the shaper sampled at 0.7/0.8/0.9/1.\"",
        &rows,
    );
    let f = Fix {
        module: "colorout".into(),
        version: ver,
        image: "synthetic".into(),
        case: format!("{}_summary", c.name),
        tap: "commit_params summary".into(),
        note: c.note.clone(),
        extra,
    };
    write_fix(dir, &f, &[]);
    Ok(n)
}

/// Every colorout pixel probe: LabA in, the module's own Lab -> XYZ -> RGB path out.
fn capture_co_pixels(
    ext: &Ext,
    id: i32,
    c: &Case,
    dir: &PathBuf,
    ver: u32,
    tag: &str,
    cases: &[(i32, i32, bool)],
) -> Result<usize, String> {
    let mut n = 0usize;
    // the plan's samples: Lab triples chosen at the boundaries the dossier names
    let mut lab: Vec<[f32; 4]> = vec![];
    for l in [0.0f32, f32::from_bits(8.0f32.to_bits() - 1), 8.0, 100.0] {
        lab.push([l, 0.0, 0.0, 0.25]);
    }
    lab.push([50.0, 0.20689655 * 500.0 - 0.0, 0.0, 0.5]);
    lab.push([50.0, -56.0, 65.0, 0.75]);
    lab.push([50.0, 120.0, -120.0, 0.0]);
    lab.push([f32::NAN, 0.0, 0.0, 1.0]);
    lab.push([f32::INFINITY, 0.0, 0.0, 1.0]);
    lab.push([f32::NEG_INFINITY, 0.0, 0.0, 1.0]);
    let input: Vec<f32> = lab.iter().flat_map(|p| p.iter().copied()).collect();
    for &(t, it, force) in cases {
        set_force_lcms2(ext, force)?;
        set_co(ext, id, t, "", it)?;
        let cfg = P434 { pipe_type: DT_DEV_PIXELPIPE_EXPORT, ..P434::default().full(lab.len() as i32, 1) };
        match do_process(ext, id, "colorout", &cfg, &input, false, (lab.len() as i32, 1)) {
            Ok((p, out, _)) => {
                let case = format!("{}{}_t{}i{}", tag, if force { "-lcms" } else { "" }, t, it);
                let mut lanes = vec![];
                for i in 0..lab.len() {
                    let o = i * 4;
                    lanes.push(format!(
                        "{{\"in_lab\": [{}, {}, {}, {}], \"out_rgba\": [{}, {}, {}, {}]}}",
                        fbits(input[o]),
                        fbits(input[o + 1]),
                        fbits(input[o + 2]),
                        fbits(input[o + 3]),
                        fbits(out[o]),
                        fbits(out[o + 1]),
                        fbits(out[o + 2]),
                        fbits(out[o + 3])
                    ));
                }
                let extra = format!("{}, \"lanes\": [\n    {}\n  ]", proc_json(&p), lanes.join(",\n    "));
                let f = Fix {
                    module: "colorout".into(),
                    version: ver,
                    image: "synthetic".into(),
                    case: case.clone(),
                    tap: "process() directly on a LabA buffer".into(),
                    note: c.note.clone(),
                    extra,
                };
                write_fix(dir, &f, &[("in.f32", bytes_of(&input)), ("out.f32", bytes_of(&out))]);
                n += 1;
            }
            Err(e) => {
                let case = format!("{}{}_t{}i{}_rejected", tag, if force { "-lcms" } else { "" }, t, it);
                let f = Fix {
                    module: "colorout".into(),
                    version: ver,
                    image: "synthetic".into(),
                    case: case.clone(),
                    tap: "process() directly on a LabA buffer".into(),
                    note: c.note.clone(),
                    extra: format!(
                        "\"not_captured\": {}, \"type\": {t}, \"intent\": {it}, \"force_lcms2\": {force}",
                        quote(&e)
                    ),
                };
                write_fix(dir, &f, &[]);
                n += 1;
            }
        }
    }
    let _ = set_force_lcms2(ext, false);
    Ok(n)
}

/// colorout's input is D50 LabA, so its descriptor says so: an RGB buffer would
/// take the format-guard copy instead of the conversion.
fn co_lab_cfg(w: i32, h: i32) -> P434 {
    P434 {
        in_cst: 1,
        in_channels: 4,
        pipe_type: DT_DEV_PIXELPIPE_EXPORT,
        ..P434::default().full(w, h)
    }
}

/// Write one synthetic matrix-shaper ICC and register it, returning the filename
/// colorout's params must name and the bytes it produced.
fn write_shaper_icc(
    ext: &Ext,
    dir: &PathBuf,
    name: &str,
    r: i32,
    g: i32,
    b: i32,
    narrow: bool,
) -> Result<(String, Vec<u8>, i32), String> {
    let path = dir.join(format!("{name}.icc"));
    let cp = cs(&path.display().to_string());
    let cd = cs(name);
    let mut size = 0i32;
    let rc = unsafe {
        (ext.icc_shaper)(
            cp.as_ptr() as *const u8,
            cd.as_ptr() as *const u8,
            r,
            g,
            b,
            narrow as i32,
            &mut size,
        )
    };
    if rc != 0 {
        return Err(format!("write_matrix_shaper_icc {name}: {}", last_error(ext)));
    }
    let bytes = fs::read(&path).map_err(|e| format!("{name}: {e}"))?;
    Ok((path.display().to_string(), bytes, size))
}

fn write_clut_icc(ext: &Ext, dir: &PathBuf, name: &str, intent: i32) -> Result<(String, Vec<u8>), String> {
    let path = dir.join(format!("{name}.icc"));
    let cp = cs(&path.display().to_string());
    let cd = cs(name);
    let mut size = 0i32;
    let rc = unsafe { (ext.icc_clut)(cp.as_ptr() as *const u8, cd.as_ptr() as *const u8, intent, 2, &mut size) };
    if rc != 0 {
        return Err(format!("write_clut_icc {name}: {}", last_error(ext)));
    }
    let bytes = fs::read(&path).map_err(|e| format!("{name}: {e}"))?;
    Ok((path.display().to_string(), bytes))
}

/// `channel-sentinels-and-fit`: the eight linearity combinations of the three TRC
/// sentinels, which decide whether the CPU second pass runs at all (it only does
/// when every LUT is nonlinear), plus the fit's invalid-sample branches.
fn capture_co_sentinels(ext: &Ext, id: i32, c: &Case, dir: &PathBuf, ver: u32) -> Result<usize, String> {
    let masks = c.strs("trc_masks");
    let mut rows = vec![];
    let mut n = 0usize;
    // 1 = linear TRC (the source then stores -1 in the LUT's first slot),
    // 2 = nonlinear parametric, 3 = nonlinear sampled table
    let mut files: Vec<(&str, Vec<u8>)> = vec![];
    let mut icc_names: Vec<String> = vec![];
    let mut icc_bytes: Vec<Vec<u8>> = vec![];
    for m in &masks {
        let bits: Vec<u8> = m.chars().map(|ch| ch.to_digit(10).unwrap_or(0) as u8).collect();
        if bits.len() != 3 {
            continue;
        }
        // a mode per lane: 0 linear, 1 parametric nonlinear, 2 sampled nonlinear
        let mut kinds = [0i32; 3];
        for (i, b) in bits.iter().enumerate() {
            kinds[i] = if *b == 0 { 0 } else if *b == 1 { 1 } else { 2 };
        }
        let name = format!("synthetic-mask-{m}");
        let (_p, bytes, _sz) = write_shaper_icc(ext, dir, &name, kinds[0], kinds[1], kinds[2], false)?;
        icc_names.push(name.clone());
        icc_bytes.push(bytes.clone());
        // the piece's own view: which LUTs are nonlinear
        set_co(ext, id, 0, &format!("{}.icc", name), 1)?;
        let cfg = co_lab_cfg(1, 1);
        let commit = do_commit(ext, id, "colorout", &cfg, 0)?;
        let (pj, _) = piece_profile(ext, id, &cfg, 4);
        // the pixel path on a small Lab ramp
        let lab: Vec<f32> = (0..8)
            .flat_map(|i| {
                let l = (i as f32) * 12.5;
                [l, l * 0.3 - 10.0, 20.0 - l * 0.2, 0.4]
            })
            .collect();
        let pcfg = co_lab_cfg(8, 1);
        let (proc, out, _) = do_process(ext, id, "colorout", &pcfg, &lab, false, (8, 1))?;
        let case = format!("{}-mask{m}", c.name);
        let extra = format!(
            "{}, {pj}, {}, \"trc_kinds\": [{}, {}, {}], \
             \"lut_nonlinear\": [{}, {}, {}], \"all_nonlinear_only_runs_second_pass\": true",
            proc_json(&proc),
            commit_json(&commit),
            kinds[0],
            kinds[1],
            kinds[2],
            kinds[0] != 0,
            kinds[1] != 0,
            kinds[2] != 0
        );
        let f = Fix {
            module: "colorout".into(),
            version: ver,
            image: "synthetic".into(),
            case: case.clone(),
            tap: "commit_params + process() on a synthetic matrix-shaper ICC".into(),
            note: c.note.clone(),
            extra,
        };
        write_fix(dir, &f, &[("in.f32", bytes_of(&lab)), ("out.f32", bytes_of(&out)), ("profile.icc", bytes.clone())]);
        rows.push(format!(
            "{{\"mask\": {}, \"icc\": {}, \"bytes\": {}}}",
            quote(m),
            quote(&name),
            bytes.len()
        ));
        n += 1;
    }
    // the fit probe: a shaper that is linear over part of its range leaves the
    // ratio test with no accepted sample, which is the plan's "no accepted ratio"
    let name = "synthetic-fit-partial";
    let (_p, bytes, _sz) = write_shaper_icc(ext, dir, name, 2, 3, 1, false)?;
    set_co(ext, id, 0, &format!("{name}.icc"), 1)?;
    let cfg = co_lab_cfg(4, 1);
    let (pj, _) = piece_profile(ext, id, &cfg, 8);
    let lab: Vec<f32> = (0..4).flat_map(|i| [90.0, (i as f32) * 30.0 - 45.0, 0.0, 0.5]).collect();
    let (proc, out, _) = do_process(ext, id, "colorout", &cfg, &lab, false, (4, 1))?;
    let case = format!("{}-fit-partial", c.name);
    let f = Fix {
        module: "colorout".into(),
        version: ver,
        image: "synthetic".into(),
        case: case.clone(),
        tap: "commit_params fit coefficients on a mixed shaper".into(),
        note: c.note.clone(),
        extra: format!(
            "{}, {pj}, \"fit_note\": \"the fit samples x = 0.7/0.8/0.9/1 and stores [1/x0, y0, g] \
             with x0 = 1 and y0 = LUT[65535]; g is the mean of logf(y/y0)/logf(x/x0) over the \
             first three pairs whose two ratios are positive, or 1 when none qualify\"",
            proc_json(&proc)
        ),
    };
    write_fix(dir, &f, &[("in.f32", bytes_of(&lab)), ("out.f32", bytes_of(&out)), ("profile.icc", bytes)]);
    let extra = table_json(
        "\"detail\": \"is_linear is the OR of the three negative sentinels and the unconditional \
         `|| 1` always takes the matrix-only pass, so the CPU applies tone curves in a second pass \
         only when all three LUTs are nonlinear; a mixed profile therefore skips all of its \
         curves on the CPU while the CL kernel applies each nonlinear channel on its own. The \
         synthetic ICCs are recorded in full so the shaper input bits can be recomputed.\"",
        &rows,
    );
    let f = Fix {
        module: "colorout".into(),
        version: ver,
        image: "synthetic".into(),
        case: format!("{}_summary", c.name),
        tap: "shaper sentinel summary".into(),
        note: c.note.clone(),
        extra,
    };
    write_fix(dir, &f, &[]);
    let _ = (icc_names, icc_bytes, files.len());
    n += 1;
    Ok(n)
}

/// `output-resolution-and-metadata`: which profile and intent each pipe resolves,
/// the two monitor slots, export overrides applied and not, and the modes gated by
/// the FULL pipe. The plan's axes are independent questions, so each is its own
/// sweep from a common base instead of a full cross product.
fn capture_co_metadata(ext: &Ext, id: i32, c: &Case, dir: &PathBuf, ver: u32) -> Result<usize, String> {
    let pipes = c.strs("pipe_kinds");
    let ov_types = c.ints("export_override_types");
    let ov_intents = c.ints("export_override_intents");
    let cache_managed = c
        .get("cache_color_managed")
        .map(|v| v.as_arr().iter().map(|x| matches!(x, J::Bool(true))).collect::<Vec<_>>())
        .unwrap_or_default();
    let sources = c.strs("display_sources");
    let modes = c.ints("profile_modes");
    let mut rows = vec![];
    let mut n = 0usize;

    // the monitor slots are global state, so a helper sets them per probe
    let set_slots = |ext: &Ext, src: &str| {
        let (dt, dn, di) = match src {
            "primary system" => (8i32, "", 1i32),
            "secondary system" => (8, "", 1),
            "registered FILE" => (0, "synthetic-mask-000.icc", 0),
            "sRGB" => (1, "", 0),
            "missing" => (0, "does-not-exist.icc", 0),
            _ => (8, "", 1),
        };
        unsafe {
            (ext.color_profiles)(
                dt,
                cs(dn).as_ptr() as *const u8,
                di,
                8,
                cs("").as_ptr() as *const u8,
                2,
                -999,
                std::ptr::null(),
                -999,
                -999,
            )
        }
    };

    // one probe: the commit, the piece, the export profile info (pre-override
    // params) and the output profile info (what the commit resolved)
    let mut probe = |ext: &Ext,
                     id: i32,
                     axis: &str,
                     label: &str,
                     source: &str,
                     bits: i32,
                     cmv: bool,
                     mode: i32,
                     ot: i32,
                     oi: i32,
                     rows: &mut Vec<String>|
     -> Result<(), String> {
        set_co(ext, id, 1, "", 0)?;
        let cfg = P434 {
            pipe_type: bits,
            icc_type: ot,
            icc_intent: oi,
            buf_w: 1,
            buf_h: 1,
            w: 1,
            h: 1,
            ..P434::default()
        };
        let commit = do_commit(ext, id, "colorout", &cfg, 0)?;
        let (pj, _) = piece_profile(ext, id, &cfg, 4);
        let (export_j, _) = prof_bytes(ext, id, "colorout", &cfg, 1);
        let (out_j, outb) = prof_bytes(ext, id, "colorout", &cfg, 0);
        rows.push(format!(
            "{{\"axis\": {}, \"pipe\": {}, \"display_source\": {}, \"cache_color_managed\": {cmv}, \
             \"mode\": {mode}, \"override_type\": {ot}, \"override_intent\": {oi}, {}, {pj}, \
             \"export_profile_info\": {export_j}, \"output_profile_info\": {out_j}, \
             \"resolved_profile_bytes\": {}}}",
            quote(axis),
            quote(label),
            quote(source),
            commit_json(&commit),
            outb.len()
        ));
        Ok(())
    };

    let base_src = sources.first().cloned().unwrap_or_else(|| "primary system".into());
    set_slots(ext, &base_src);
    let pipe_list: Vec<(String, i32)> = pipes
        .iter()
        .map(|p| {
            let bits = match p.as_str() {
                "EXPORT" => DT_DEV_PIXELPIPE_EXPORT,
                "THUMBNAIL" => DT_DEV_PIXELPIPE_THUMBNAIL,
                "PREVIEW2" => 1 << 4,
                "PREVIEW" => DT_DEV_PIXELPIPE_PREVIEW,
                "FULL" => DT_DEV_PIXELPIPE_FULL,
                other => pipe_bits(other),
            };
            (p.clone(), bits)
        })
        .collect();
    let full_bits = pipe_list
        .iter()
        .find(|(p, _)| p == "FULL")
        .map(|(_, b)| *b)
        .unwrap_or(DT_DEV_PIXELPIPE_FULL);

    // axis 1: the pipe kind
    for (p, bits) in &pipe_list {
        probe(ext, id, "pipe", p, &base_src, *bits, false, 0, -1, -1, &mut rows)?;
        n += 1;
    }
    // axis 2: the display source, on the pipe that reads the primary slot
    for src in &sources {
        set_slots(ext, src);
        probe(ext, id, "display source", "FULL", src, full_bits, false, 0, -1, -1, &mut rows)?;
        n += 1;
    }
    set_slots(ext, &base_src);
    // axis 3: the colour-managed thumbnail flag
    for &cmv in &cache_managed {
        let cn = cs("cache_color_managed");
        unsafe { (ext.conf_set)(cn.as_ptr() as *const u8, std::ptr::null(), if cmv { 1.0 } else { 0.0 }, 3) };
        probe(ext, id, "cache_color_managed", "THUMBNAIL", &base_src, DT_DEV_PIXELPIPE_THUMBNAIL, cmv, 0, -1, -1, &mut rows)?;
        n += 1;
    }
    let cn = cs("cache_color_managed");
    unsafe { (ext.conf_set)(cn.as_ptr() as *const u8, std::ptr::null(), 0.0, 3) };
    // axis 4: the global profile mode, on a FULL pipe and on export
    for &mode in &modes {
        let _ = unsafe {
            (ext.color_profiles)(-999, std::ptr::null(), -999, -999, std::ptr::null(), -999, -999, std::ptr::null(), -999, mode)
        };
        probe(ext, id, "profile mode (FULL)", "FULL", &base_src, full_bits, false, mode, -1, -1, &mut rows)?;
        n += 1;
        probe(ext, id, "profile mode (EXPORT)", "EXPORT", &base_src, DT_DEV_PIXELPIPE_EXPORT, false, mode, -1, -1, &mut rows)?;
        n += 1;
    }
    let _ = unsafe {
        (ext.color_profiles)(-999, std::ptr::null(), -999, -999, std::ptr::null(), -999, -999, std::ptr::null(), -999, 0)
    };
    // axis 5: the export override, type and intent varied independently and then
    // the type again on a pipe that must ignore it
    for &ot in &ov_types {
        probe(ext, id, "override type (EXPORT)", "EXPORT", &base_src, DT_DEV_PIXELPIPE_EXPORT, false, 0, ot, -1, &mut rows)?;
        n += 1;
    }
    for &oi in &ov_intents {
        probe(ext, id, "override intent (EXPORT)", "EXPORT", &base_src, DT_DEV_PIXELPIPE_EXPORT, false, 0, -1, oi, &mut rows)?;
        n += 1;
    }
    for &ot in &ov_types {
        probe(ext, id, "override type (PREVIEW)", "PREVIEW", &base_src, DT_DEV_PIXELPIPE_PREVIEW, false, 0, ot, 1, &mut rows)?;
        n += 1;
    }
    let extra = table_json(
        "\"detail\": \"export replaces type/name when the pipe carries one and replaces the intent \
         only when its unsigned value is below DT_INTENT_LAST; those overrides are written into the \
         supplied params, so the params' intent (which the output profile info publishes) can differ \
         from the display intent the transform used. Thumbnail chooses Adobe RGB when the cache is \
         colour managed and the system display otherwise; PREVIEW2 reads the second monitor slot. \
         Only a FULL pipe admits a non-normal global mode. Each row names the single axis it moved.\"",
        &rows,
    );
    let f = Fix {
        module: "colorout".into(),
        version: ver,
        image: "synthetic".into(),
        case: format!("{}_summary", c.name),
        tap: "commit_params metadata resolution".into(),
        note: c.note.clone(),
        extra,
    };
    write_fix(dir, &f, &[]);
    let _ = unsafe {
        (ext.color_profiles)(-999, std::ptr::null(), -999, -999, std::ptr::null(), -999, -999, std::ptr::null(), -999, 0)
    };
    Ok(n)
}
/// `identity-xyz-and-format-guard`: Lab is a four-lane copy, XYZ is LCMS packed,
/// and a lane count other than four takes the guard's copy-through.
fn capture_co_identity(ext: &Ext, id: i32, c: &Case, dir: &PathBuf, ver: u32) -> Result<usize, String> {
    let profiles = c.strs("profiles");
    let lab_enabled = c.get("lab_enabled").map(|v| v.as_arr().iter().map(|x| matches!(x, J::Bool(true))).collect::<Vec<_>>()).unwrap_or_default();
    let lanes = c.ints("lanes");
    let mut rows = vec![];
    let mut n = 0usize;
    for p in &profiles {
        let t = match p.as_str() {
            "Lab" => 6,
            "XYZ" => 5,
            "sRGB" => 1,
            other => other.parse().unwrap_or(1),
        };
        if p == "Lab" {
            for &le in &lab_enabled {
                let cn = cs("allow_lab_output");
                unsafe { (ext.conf_set)(cn.as_ptr() as *const u8, std::ptr::null(), if le { 1.0 } else { 0.0 }, 3) };
            }
        }
        for &lane in &lanes {
            for &intent in &[0i32, 1] {
                set_co(ext, id, t, "", intent)?;
                let cfg = P434 {
                    in_cst: 1,
                    in_channels: lane,
                    pipe_type: DT_DEV_PIXELPIPE_EXPORT,
                    ..P434::default().full(4, 1)
                };
                let commit = do_commit(ext, id, "colorout", &cfg, 0)?;
                let (pj, _) = piece_profile(ext, id, &cfg, 4);
                let lab: Vec<f32> = (0..4).flat_map(|i| [40.0 + i as f32, 10.0, -5.0, 0.3 + i as f32 * 0.1]).collect();
                match do_process(ext, id, "colorout", &cfg, &lab, false, (4, 1)) {
                    Ok((proc, out, _)) => {
                        let case = format!("{}-t{t}-lane{lane}-i{intent}", c.name);
                        let extra = format!(
                            "{}, {pj}, {}, \"detail\": \"a Lab output is a four-lane copy; \
                             XYZ is LCMS packed into the first three lanes; any other lane count takes \
                             the format guard's copy-through of min(actual, 4) lanes\"",
                            proc_json(&proc),
                            commit_json(&commit)
                        );
                        let f = Fix {
                            module: "colorout".into(),
                            version: ver,
                            image: "synthetic".into(),
                            case: case.clone(),
                            tap: "process() on a LabA buffer".into(),
                            note: c.note.clone(),
                            extra,
                        };
                        write_fix(dir, &f, &[("in.f32", bytes_of(&lab)), ("out.f32", bytes_of(&out))]);
                        rows.push(format!("{{\"profile\": {}, \"lane\": {lane}, \"case\": {}}}", quote(p), quote(&case)));
                        n += 1;
                    }
                    Err(e) => {
                        rows.push(format!(
                            "{{\"profile\": {}, \"lane\": {lane}, \"not_captured\": {}}}",
                            quote(p),
                            quote(&e)
                        ));
                    }
                }
            }
        }
    }
    let extra = table_json("\"detail\": \"Lab identity, the colorspace callback and the XYZ packing are recorded per lane count.\"", &rows);
    let f = Fix {
        module: "colorout".into(),
        version: ver,
        image: "synthetic".into(),
        case: format!("{}_summary", c.name),
        tap: "identity/XYZ/guard probes".into(),
        note: c.note.clone(),
        extra,
    };
    write_fix(dir, &f, &[]);
    Ok(n)
}

/// `lcms-output-icc-and-reject-reasons`: a fixed v4 Lab-PCS CLUT profile is written
/// and pinned, the transform-creation paths it drives are recorded, and each
/// rejection is its own row so the sRGB fallback is never inferred.
fn capture_co_lcms(ext: &Ext, id: i32, c: &Case, dir: &PathBuf, ver: u32) -> Result<usize, String> {
    let intents = c.ints("intent");
    let mut rows = vec![];
    let mut n = 0usize;
    // the pinned profiles: one with a full BToA set, one with perceptual only
    let mut pinned: Vec<(String, Vec<u8>, String)> = vec![];
    for (nm, ic) in [("p434-clut-all", -1i32), ("p434-clut-a0", 0)] {
        match write_clut_icc(ext, dir, nm, ic) {
            Ok((path, bytes)) => pinned.push((path, bytes, nm.to_string())),
            Err(e) => rows.push(format!("{{\"icc_write_failed\": {}}}", quote(&e))),
        }
    }
    // a broken file and a valid matrix shaper, for the other rejection classes
    let broken = dir.join("p434-broken.icc");
    fs::write(&broken, b"not an ICC profile at all").unwrap();
    let mut sha_names = vec![];
    for (nm, r, g, b) in [("p434-shaper-linear", 0, 0, 0), ("p434-shaper-mixed", 0, 1, 2)] {
        if let Ok((p, _bytes, _sz)) = write_shaper_icc(ext, dir, nm, r, g, b, false) {
            sha_names.push((nm.to_string(), p));
        }
    }
    let candidates: Vec<(String, String)> = pinned
        .iter()
        .map(|(p, _, nm)| ("pinned CLUT".to_string(), format!("{p}")))
        .chain(sha_names.iter().map(|(nm, p)| ("matrix shaper".to_string(), p.clone())))
        .chain(std::iter::once(("broken".to_string(), broken.display().to_string())))
        .chain(std::iter::once(("missing".to_string(), dir.join("p434-missing.icc").display().to_string())))
        .collect();
    for (kind, path) in &candidates {
        for &it in &intents {
            for force in [false, true] {
                set_force_lcms2(ext, force)?;
                set_co(ext, id, 0, path, it)?;
                let cfg = P434 { pipe_type: DT_DEV_PIXELPIPE_EXPORT, ..P434::default().full(1, 1) };
                let commit = do_commit(ext, id, "colorout", &cfg, 0)?;
                let (pj, _) = piece_profile(ext, id, &cfg, 4);
                let (outj, outb) = prof_bytes(ext, id, "colorout", &cfg, 0);
                let lab: Vec<f32> = vec![50.0, 20.0, -20.0, 0.5];
                let pcfg = P434 { in_cst: 1, ..P434::default().full(1, 1) };
                let (outcome, out) = match do_process(ext, id, "colorout", &pcfg, &lab, false, (1, 1)) {
                    Ok((p, o, _)) => (proc_json(&p), o),
                    Err(e) => (format!("{{\"not_captured\": {}}}", quote(&e)), vec![]),
                };
                let nm = path.rsplit(['\\', '/']).next().unwrap_or("?").replace(".icc", "");
                let case = format!("{}-{nm}-i{it}{}", c.name, if force { "-lcms" } else { "" });
                let extra = format!(
                    "{outcome}, {pj}, {}, \"effective_profile\": {outj}, \
                     \"profile_kind\": {}, \"intent\": {it}, \"force_lcms2\": {force}",
                    commit_json(&commit),
                    quote(kind)
                );
                let mut files: Vec<(&str, Vec<u8>)> = vec![];
                if !outb.is_empty() {
                    files.push(("effective.icc", outb));
                }
                if !out.is_empty() {
                    files.push(("out.f32", bytes_of(&out)));
                    files.push(("in.f32", bytes_of(&lab)));
                }
                let f = Fix {
                    module: "colorout".into(),
                    version: ver,
                    image: "synthetic".into(),
                    case: case.clone(),
                    tap: "commit_params + process() against a fixed ICC".into(),
                    note: c.note.clone(),
                    extra,
                };
                write_fix(dir, &f, &files);
                rows.push(format!(
                    "{{\"kind\": {}, \"profile\": {}, \"intent\": {it}, \"force_lcms2\": {force}, \
                     \"case\": {}}}",
                    quote(kind),
                    quote(&nm),
                    quote(&case)
                ));
                n += 1;
            }
        }
    }
    let _ = set_force_lcms2(ext, false);
    // the pinned bytes themselves, so a later run can prove the input was the same
    for (_, bytes, nm) in &pinned {
        let h = sha256_bytes(bytes);
        rows.push(format!("{{\"pinned\": {}, \"bytes\": {}, \"sha256\": {}}}", quote(nm), bytes.len(), quote(&h)));
    }
    let extra = table_json(
        "\"detail\": \"an ICC with only input-direction AToB tags does not give a usable output \
         transform; the v4 Lab-PCS profile written here carries output-direction BToA stages and no \
         RGB colorants, so it exercises the LCMS branch rather than the matrix one. Each rejection \
         (missing tags, broken file, non-matrix-shaper, CLUT on a matrix path) is its own row so \
         the sRGB fallback is measured rather than inferred.\"",
        &rows,
    );
    let f = Fix {
        module: "colorout".into(),
        version: ver,
        image: "synthetic".into(),
        case: format!("{}_summary", c.name),
        tap: "LCMS branch summary".into(),
        note: c.note.clone(),
        extra,
    };
    write_fix(dir, &f, &[]);
    Ok(n)
}

/// `proofing-fallback-and-gamut`: the proof profile's serialized bytes before and
/// after the temporary round trip, the transform flags, the effective mode, and
/// the gamut-check cyan path (which is a darktable-side post-pass over negative
/// channels, so it is observable separately from LCMS's own alarm marking).
fn capture_co_proof(ext: &Ext, id: i32, c: &Case, dir: &PathBuf, ver: u32) -> Result<usize, String> {
    let modes = c.ints("mode");
    let forces = c.get("force_lcms2").map(|v| v.as_arr().iter().map(|x| matches!(x, J::Bool(true))).collect::<Vec<_>>()).unwrap_or_default();
    let pipes = c.strs("pipe");
    let proofs = c.strs("proof");
    let outputs = c.strs("output");
    let intents = c.ints("intent");
    let mut rows = vec![];
    let mut n = 0usize;
    for proof in &proofs {
        let (ptype, pname): (i32, String) = match proof.as_str() {
            "fixed synthetic narrow RGB matrix-shaper" => {
                let (p, _b, _s) = write_shaper_icc(ext, dir, "p434-proof-narrow", 1, 1, 1, true)?;
                (0, p)
            }
            "synthetic CLUT device profile" => {
                let (p, _b) = write_clut_icc(ext, dir, "p434-proof-clut", -1)?;
                (0, p)
            }
            "missing profile" => (0, dir.join("p434-no-such-proof.icc").display().to_string()),
            _ => (0, dir.join("p434-serialize-fail.icc").display().to_string()),
        };
        for &mode in &modes {
            for &force in &forces {
                for pipe in &pipes {
                    let bits = if pipe == "EXPORT" { DT_DEV_PIXELPIPE_EXPORT } else { DT_DEV_PIXELPIPE_FULL };
                    for out in &outputs {
                        let (otype, oname): (i32, String) = match out.as_str() {
                            "sRGB" => (1, String::new()),
                            "linear Rec.2020" => (4, String::new()),
                            _ => (0, dir.join("p434-bad-pair.icc").display().to_string()),
                        };
                        // the proof slot is a global, like the display slots
                        let _ = unsafe {
                            (ext.color_profiles)(
                                -999, std::ptr::null(), -999, -999, std::ptr::null(), -999,
                                ptype, cs(&pname).as_ptr() as *const u8, 1, mode,
                            )
                        };
                        set_force_lcms2(ext, force)?;
                        for &it in &intents {
                            set_co(ext, id, otype, &oname, it)?;
                            let cfg = P434 { pipe_type: bits, ..P434::default().full(2, 1) };
                            let commit = do_commit(ext, id, "colorout", &cfg, 0)?;
                            let (pj, _) = piece_profile(ext, id, &cfg, 4);
                            // targets: in gamut, out of gamut, and a negative
                            // channel, so the cyan post-pass is exercised
                            let lab: Vec<f32> = vec![
                                50.0, 0.0, 0.0, 0.5,
                                50.0, 120.0, -120.0, 0.5,
                                5.0, -128.0, 128.0, 0.5,
                            ];
                            let pcfg = P434 { in_cst: 1, pipe_type: bits, ..P434::default().full(3, 1) };
                            let outcome = match do_process(ext, id, "colorout", &pcfg, &lab, false, (3, 1)) {
                                Ok((p, out_px, _)) => {
                                    let cyan = (0..out_px.len() / 4)
                                        .filter(|i| {
                                            let o = i * 4;
                                            out_px[o] == 0.0 && out_px[o + 1] == 1.0 && out_px[o + 2] == 1.0
                                        })
                                        .count();
                                    let case = format!(
                                        "{}-{}-mode{mode}{}-i{it}",
                                        c.name,
                                        out.replace(' ', "_"),
                                        if force { "-lcms" } else { "" }
                                    );
                                    let extra = format!(
                                        "{}, {pj}, {}, \"proof\": {}, \"mode\": {mode}, \
                                         \"cyan_pixels\": {cyan}, \
                                         \"detail\": \"the gamut-check post-pass replaces any pixel with a \
                                         negative RGB lane by [0,1,1,0] after the transform, which is \
                                         separate from LCMS's own alarm marking\"",
                                        proc_json(&p),
                                        commit_json(&commit),
                                        quote(proof)
                                    );
                                    let f = Fix {
                                        module: "colorout".into(),
                                        version: ver,
                                        image: "synthetic".into(),
                                        case: case.clone(),
                                        tap: "process() in proof/gamut mode".into(),
                                        note: c.note.clone(),
                                        extra,
                                    };
                                    write_fix(dir, &f, &[("in.f32", bytes_of(&lab)), ("out.f32", bytes_of(&out_px))]);
                                    rows.push(format!(
                                        "{{\"proof\": {}, \"output\": {}, \"mode\": {mode}, \
                                         \"force_lcms2\": {force}, \"intent\": {it}, \"case\": {}}}",
                                        quote(proof),
                                        quote(out),
                                        quote(&case)
                                    ));
                                    n += 1;
                                }
                                Err(e) => {
                                    rows.push(format!(
                                        "{{\"proof\": {}, \"output\": {}, \"mode\": {mode}, \
                                         \"force_lcms2\": {force}, \"intent\": {it}, \
                                         \"not_captured\": {}}}",
                                        quote(proof),
                                        quote(out),
                                        quote(&e)
                                    ));
                                }
                            };
                            let _ = outcome;
                        }
                    }
                }
            }
        }
    }
    let _ = set_force_lcms2(ext, false);
    let _ = unsafe { (ext.color_profiles)(-999, std::ptr::null(), -999, -999, std::ptr::null(), -999, -999, std::ptr::null(), -999, 0) };
    let extra = table_json(
        "\"detail\": \"the proof profile is serialized and reopened through lcms before use, so an \
         internal parametric profile takes effect; a missing proof falls back to sRGB, and a failed \
         preparation still leaves the mode on the LCMS branch. Proof transform flags are \
         SOFTPROOFING|NOCACHE|BLACKPOINTCOMPENSATION plus GAMUTCHECK in gamut mode.\"",
        &rows,
    );
    let f = Fix {
        module: "colorout".into(),
        version: ver,
        image: "synthetic".into(),
        case: format!("{}_summary", c.name),
        tap: "proof and gamut summary".into(),
        note: c.note.clone(),
        extra,
    };
    write_fix(dir, &f, &[]);
    Ok(n)
}

/// `history-versions-and-fixed-names`: the v2/v3 name mapping, the v4 widening, the
/// v1 rejection, and the fixed-buffer termination the plan asks for.
fn capture_co_history(ext: &Ext, id: i32, c: &Case, dir: &PathBuf, ver: u32) -> Result<usize, String> {
    let versions = c.ints("versions");
    let names = c.strs("v2_v3_names");
    let v4types = c.ints("v4_types");
    let intents = c.ints("intent");
    let current = module_version(ext, "colorout") as i32;
    let mut rows = vec![];
    let mut n = 0usize;
    // the v2/v3 legacy layout: two 100-byte names, two intents, a flag, a
    // 100-byte proof name and a proof intent (316 bytes on s4)
    let v3_blob = |iccname: &str, intent: i32| -> Vec<u8> {
        let mut b = vec![0u8; 316];
        let n = iccname.len().min(99);
        b[..n].copy_from_slice(&iccname.as_bytes()[..n]);
        b[100..100 + 14].copy_from_slice(b"X display prof");
        b[200..204].copy_from_slice(&intent.to_le_bytes());
        b[204..208].copy_from_slice(&2i32.to_le_bytes());
        b[208] = 1;
        b[209..209 + 12].copy_from_slice(b"proof prof 1");
        b[312..316].copy_from_slice(&3i32.to_le_bytes());
        b
    };
    let v4_blob = |typ: i32, fname: &str, intent: i32| -> Vec<u8> {
        let mut b = vec![0u8; 108];
        b[0..4].copy_from_slice(&typ.to_le_bytes());
        let k = fname.len().min(99);
        b[4..4 + k].copy_from_slice(&fname.as_bytes()[..k]);
        b[104..108].copy_from_slice(&intent.to_le_bytes());
        b
    };
    for &v in &versions {
        match v {
            1 => {
                let mut out = vec![0u8; 1024];
                let mut info = [0f32; 8];
                let cm = cs("colorout");
                let blob = vec![0u8; 8];
                let rc = unsafe {
                    (ext.legacy_dev)(
                        cm.as_ptr() as *const u8,
                        blob.as_ptr(),
                        blob.len() as i32,
                        1,
                        2,
                        out.as_mut_ptr(),
                        out.len() as i32,
                        info.as_mut_ptr(),
                    )
                };
                rows.push(format!(
                    "{{\"version\": 1, \"return\": {}, \"new_version\": {}, \"new_size\": {}, \
                     \"current_version\": {current}, \"detail\": {}, \"rc\": {rc}}}",
                    info[0] as i32,
                    info[1] as i32,
                    info[2] as i32,
                    quote("v1 exists only in commented code and rejects"),
                ));
                n += 1;
            }
            2 | 3 => {
                for name in &names {
                    for &it in &intents {
                        let blob = v3_blob(name, it);
                        let mut out = vec![0u8; 1024];
                        let mut info = [0f32; 8];
                        let cm = cs("colorout");
                        let rc = unsafe {
                            (ext.legacy_dev)(
                                cm.as_ptr() as *const u8,
                                blob.as_ptr(),
                                blob.len() as i32,
                                v,
                                2,
                                out.as_mut_ptr(),
                                out.len() as i32,
                                info.as_mut_ptr(),
                            )
                        };
                        if rc < 0 {
                            return Err(format!("colorout legacy: {}", last_error(ext)));
                        }
                        let sz = info[2] as i32;
                        let typ = if sz >= 4 { i32::from_le_bytes([out[0], out[1], out[2], out[3]]) } else { i32::MIN };
                        let fname = read_cstr(&out, 4, 512);
                        let got_intent = if sz >= 520 { i32::from_le_bytes([out[516], out[517], out[518], out[519]]) } else { i32::MIN };
                        rows.push(format!(
                            "{{\"version\": {v}, \"name\": {}, \"intent\": {it}, \"return\": {}, \
                             \"new_version\": {}, \"new_size\": {sz}, \"type\": {typ}, \
                             \"filename\": {}, \"intent_out\": {got_intent}, \
                             \"display_and_proof_fields_dropped\": true}}",
                            quote(name),
                            info[0] as i32,
                            info[1] as i32,
                            quote(&fname)
                        ));
                        n += 1;
                    }
                }
            }
            4 => {
                for &typ in &v4types {
                    for &it in &intents {
                        let blob = v4_blob(typ, "", it);
                        let mut out = vec![0u8; 1024];
                        let mut info = [0f32; 8];
                        let cm = cs("colorout");
                        let rc = unsafe {
                            (ext.legacy_dev)(
                                cm.as_ptr() as *const u8,
                                blob.as_ptr(),
                                blob.len() as i32,
                                4,
                                2,
                                out.as_mut_ptr(),
                                out.len() as i32,
                                info.as_mut_ptr(),
                            )
                        };
                        if rc < 0 {
                            return Err(format!("colorout v4: {}", last_error(ext)));
                        }
                        let sz = info[2] as i32;
                        rows.push(format!(
                            "{{\"version\": 4, \"type_in\": {typ}, \"intent\": {it}, \"return\": {}, \
                             \"new_version\": {}, \"new_size\": {sz}, \"type_out\": {}, \
                             \"filename\": {}}}",
                            info[0] as i32,
                            info[1] as i32,
                            if sz >= 4 { i32::from_le_bytes([out[0], out[1], out[2], out[3]]) } else { i32::MIN },
                            quote(&read_cstr(&out, 4, 512))
                        ));
                        n += 1;
                    }
                }
            }
            other => {
                // a future version: the framework installs the defaults
                let mut out = vec![0u8; 1024];
                let mut info = [0f32; 8];
                let cm = cs("colorout");
                let blob = co_params(1, "", 0);
                let rc = unsafe {
                    (ext.legacy_dev)(
                        cm.as_ptr() as *const u8,
                        blob.as_ptr(),
                        blob.len() as i32,
                        other,
                        1,
                        out.as_mut_ptr(),
                        out.len() as i32,
                        info.as_mut_ptr(),
                    )
                };
                rows.push(format!(
                    "{{\"version\": {other}, \"return\": {}, \"path\": {}, \"copied\": {}, \
                     \"current_version\": {current}, \"rc\": {rc}}}",
                    info[0] as i32,
                    info[5] as i32,
                    info[2] as i32
                ));
                n += 1;
            }
        }
    }
    // the fixed buffer: a name longer than the field must be truncated and
    // terminated rather than overflowing
    for len in [0usize, 99, 511] {
        let mut name: String = (0..len).map(|i| (b'a' + (i % 26) as u8) as char).collect();
        if len == 0 {
            name.clear();
        }
        set_co(ext, id, 0, &name, 0)?;
        let blob = get_params_blob(ext, id, "colorout", 520)?;
        let got = read_cstr(&blob, 4, 512);
        rows.push(format!(
            "{{\"probe\": \"fixed buffer\", \"requested_len\": {len}, \"stored_len\": {}, \
             \"terminated\": {}, \"stored\": {}}}",
            got.len(),
            got.len() < 512 && (len == 0 || got.len() == len.min(511)),
            quote(&format!("{}...", &got[..got.len().min(16)]))
        ));
        n += 1;
    }
    let extra = table_json(
        "\"detail\": \"v2/v3 keep only the output name and intent (the display and proof fields are \
         dropped), mapping sRGB / linear_rec709_rgb / linear_rgb / linear_rec2020_rgb / adobergb \
         to their built-ins and X profile to the system display, with anything else becoming FILE. \
         v4 is widened to v5 with a zeroed destination. v1 rejects. The framework's copy-through \
         requires both the version and the size to match.\"",
        &rows,
    );
    let f = Fix {
        module: "colorout".into(),
        version: ver,
        image: "synthetic".into(),
        case: c.name.clone(),
        tap: "legacy_params over every version, plus the fixed-buffer fields".into(),
        note: c.note.clone(),
        extra,
    };
    write_fix(dir, &f, &[]);
    Ok(n)
}

fn read_cstr(b: &[u8], off: usize, max: usize) -> String {
    let end = (off + max).min(b.len());
    let s = &b[off..end];
    let n = s.iter().position(|c| *c == 0).unwrap_or(s.len());
    String::from_utf8_lossy(&s[..n]).into_owned()
}

/// `lab-inverse-and-shaper-boundaries` and `thread-tiles-and-lane-three`: the same
/// pixel path on several profiles and dimensions, with the tiled captures taken as
/// the same rectangles the module's own ROI negotiation produces, so the pointwise
/// paths can be compared lane by lane.
fn capture_co_threads(ext: &Ext, id: i32, c: &Case, dir: &PathBuf, ver: u32) -> Result<usize, String> {
    let dims: Vec<(i32, i32)> = {
        let d = c.pairs("dimensions");
        if d.is_empty() { vec![(5, 3), (257, 193)] } else { d.iter().map(|(a, b)| (*a as i32, *b as i32)).collect() }
    };
    let profiles: Vec<i32> = {
        let p = c.get("profiles");
        match p {
            Some(v) => v.as_arr().iter().map(|x| match x.as_str().as_str() {
                "sRGB" => 1,
                "linear Rec.709" | "linear Rec.709 " => 3,
                "linear Rec.2020" => 4,
                "XYZ" => 5,
                "Lab" => 6,
                "Display P3" => 26,
                "PQ P3" => 24,
                "HLG Rec.2020" => 23,
                other => other.parse().unwrap_or(1),
            }).collect(),
            None => vec![1, 4, 26],
        }
    };
    let branches = c.strs("branch");
    let tiles = c.strs("tiles");
    let mut rows = vec![];
    let mut n = 0usize;
    for &t in &profiles {
        for &(w, h) in &dims {
            for force in [false, true] {
                {
                    set_force_lcms2(ext, force)?;
                    for &it in &[0i32, 1] {
                        set_co(ext, id, t, "", it)?;
                        let cfg = co_lab_cfg(w, h);
                        // the input is a LabA ramp with a distinct lane-3 canary
                        let mut lab = Vec::with_capacity((w * h * 4) as usize);
                        for y in 0..h {
                            for x in 0..w {
                                let l = (x as f32) / (w.max(1) as f32) * 100.0;
                                lab.push(l);
                                lab.push((y as f32) / (h.max(1) as f32) * 200.0 - 100.0);
                                lab.push(((x + y) % 17) as f32 * 7.0 - 56.0);
                                lab.push(0.125 * ((x + 3 * y) % 8) as f32);
                            }
                        }
                        match do_process(ext, id, "colorout", &cfg, &lab, false, (w, h)) {
                            Ok((p, out, _)) => {
                                let case = format!("{}-t{t}i{it}{}-{w}x{h}", c.name, if force { "-lcms" } else { "" });
                                // lane 3 of the matrix path is written as zero; the
                                // LCMS path keeps its canary, so the census matters
                                let lane3: Vec<f32> = out.iter().skip(3).step_by(4).copied().collect();
                                let lo = lane3.iter().fold(f32::INFINITY, |a, b| if *b < a { *b } else { a });
                                let hi = lane3.iter().fold(f32::NEG_INFINITY, |a, b| if *b > a { *b } else { a });
                                // P4-45: the piece's own inverse and fit triple, so the
                                // extrapolation path has an oracle beside the pixels it produced.
                                let (pj, _) = piece_profile(ext, id, &cfg, 4);
                                let extra = format!(
                                    "{}, {}, {pj}, \"lane3\": {{\"distinct\": {}, \
                                     \"min\": {}, \"max\": {}, \"census\": {}}}",
                                    proc_json(&p),
                                    commit_json(&do_commit(ext, id, "colorout", &cfg, 0)?),
                                    lane3.iter().filter(|v| v.to_bits() != lane3[0].to_bits()).count(),
                                    fbits(lo),
                                    fbits(hi),
                                    classify(&lane3)
                                );
                                let f = Fix {
                                    module: "colorout".into(),
                                    version: ver,
                                    image: "synthetic".into(),
                                    case: case.clone(),
                                    tap: "process() on a full LabA frame, lane 3 recorded".into(),
                                    note: c.note.clone(),
                                    extra,
                                };
                                write_fix(dir, &f, &[("in.f32", bytes_of(&lab)), ("out.f32", bytes_of(&out))]);
                                rows.push(format!(
                                    "{{\"type\": {t}, \"intent\": {it}, \"force_lcms2\": {force}, \
                                     \"dims\": [{w}, {h}], \"case\": {}}}",
                                    quote(&case)
                                ));
                                n += 1;
                            }
                            Err(e) => {
                                rows.push(format!(
                                    "{{\"type\": {t}, \"intent\": {it}, \"force_lcms2\": {force}, \
                                     \"dims\": [{w}, {h}], \"not_captured\": {}}}",
                                    quote(&e)
                                ));
                            }
                        }
                    }
                }
            }
        }
    }
    let _ = set_force_lcms2(ext, false);
    let extra = table_json(
        "\"detail\": \"the pointwise paths partition disjoint pixels across threads, so a serial and \
         a threaded run must agree bit for bit; the LCMS transform is shared across cache-line \
         chunks, which is why its fourth lane is a canary rather than a computed value. The matrix \
         path writes zero in lane 3 for finite input on the CPU, and the CL kernel keeps the input \
         lane. Tiles are the module's own rectangles, compared against the full-frame capture above.\"",
        &rows,
    );
    let f = Fix {
        module: "colorout".into(),
        version: ver,
        image: "synthetic".into(),
        case: format!("{}_summary", c.name),
        tap: "thread/tile/lane-3 summary".into(),
        note: c.note.clone(),
        extra,
    };
    write_fix(dir, &f, &[]);
    Ok(n)
}

/// `tiling-and-opencl` (flip): the same tile rectangle from the full frame and from
/// the module's own negotiated ROI, with the CL half run in its own process when the
/// device is available.
fn capture_flip_tiles(ext: &Ext, id: i32, c: &Case, dir: &PathBuf, ver: u32, backend: &str) -> Result<usize, String> {
    let orients = c.ints("orientation_values");
    let dims: Vec<(i32, i32)> = c.pairs("dimensions").iter().map(|(a, b)| (*a as i32, *b as i32)).collect();
    let tiles: Vec<(i32, i32)> = c.pairs("tile_origins").iter().map(|(a, b)| (*a as i32, *b as i32)).collect();
    let is_cl = backend == "opencl";
    let mut rows = vec![];
    let mut n = 0usize;
    for &o in &orients {
        set_flip(ext, id, o)?;
        for &(w, h) in &dims {
            let swapped = o & 4 != 0;
            let (ow, oh) = if swapped { (h, w) } else { (w, h) };
            // the full frame, so a tile has an oracle to agree with
            let px = coded_rgba(w as usize, h as usize, (0, 0));
            let full_cfg = P434 {
                use_opencl: is_cl as i32,
                ri_set: 1,
                ri_x: 0,
                ri_y: 0,
                ri_w: w,
                ri_h: h,
                ri_scale: 1.0,
                ..P434::default().full(ow, oh)
            };
            let (pf, full, _) = do_process(ext, id, "flip", &full_cfg, &px, false, (ow, oh))?;
            let case = format!(
                "{}-o{o}y_{w}x{h}_full{}",
                c.name,
                if is_cl { "__opencl" } else { "" }
            );
            let extra = format!("{}, \"backend\": {}", proc_json(&pf), quote(backend));
            let f = Fix {
                module: "flip".into(),
                version: ver,
                image: "synthetic".into(),
                case: case.clone(),
                tap: format!("process{}() on the whole frame", if is_cl { "_cl" } else { "" }),
                note: c.note.clone(),
                extra,
            };
            write_fix(dir, &f, &[("in.f32", bytes_of(&px)), ("out.f32", bytes_of(&full))]);
            n += 1;
            for &(tx, ty) in &tiles {
                // the plan's tile origins are for its larger frame; a tile that
                // does not fit the current one is skipped rather than clamped into
                // a different rectangle
                if tx < 0 || ty < 0 || tx >= w || ty >= h {
                    rows.push(format!(
                        "{{\"orientation\": {o}, \"full\": [{w}, {h}], \"tile_origin\": [{tx}, {ty}], \
                         \"skipped\": \"the tile origin is outside this frame\"}}"
                    ));
                    continue;
                }
                let tw = 9i32.min(w - tx).max(1);
                let th = 7i32.min(h - ty).max(1);
                // the module's own negotiation for this tile: the input it needs and
                // the output rectangle it produces
                let req = P434 {
                    w: if swapped { th } else { tw },
                    h: if swapped { tw } else { th },
                    x: if swapped { ty } else { tx },
                    y: if swapped { tx } else { ty },
                    buf_w: w,
                    buf_h: h,
                    scale: 1.0,
                    ..P434::default()
                };
                let der = do_roi(ext, id, "flip", &req, 2)?;
                let iw = der.derived_w.max(1);
                let ih = der.derived_h.max(1);
                // the tile from the full frame, as the oracle
                let cropped: Vec<f32> = {
                    let mut v = Vec::new();
                    for y in 0..th {
                        for x in 0..tw {
                            let so = (((ty + y) * w) + tx + x) as usize * 4;
                            v.extend_from_slice(&full[so..so + 4]);
                        }
                    }
                    v
                };
                let tcfg = P434 {
                    use_opencl: is_cl as i32,
                    ri_set: 1,
                    ri_x: der.derived_x,
                    ri_y: der.derived_y,
                    ri_w: iw,
                    ri_h: ih,
                    ri_scale: 1.0,
                    ..P434::default().frame(iw, ih)
                };
                let tile_px: Vec<f32> = {
                    // the tile's input must carry the *same* values the full frame
                    // had at those coordinates (the pattern encodes absolute
                    // position), so it is cropped from px rather than re-coded
                    let mut v = Vec::with_capacity((iw * ih * 4) as usize);
                    for y in 0..ih {
                        for x in 0..iw {
                            let gx = der.derived_x + x;
                            let gy = der.derived_y + y;
                            if gx >= 0 && gy >= 0 && gx < w && gy < h {
                                let so = ((gy * w + gx) as usize) * 4;
                                v.extend_from_slice(&px[so..so + 4]);
                            } else {
                                v.extend_from_slice(&[f32::NAN; 4]);
                            }
                        }
                    }
                    v
                };
                let (pt, out, _) = do_process(ext, id, "flip", &tcfg, &tile_px, false, (tw, th))?;
                let case = format!(
                    "{}-o{o}y_{w}x{h}_t{tx}_{ty}{}",
                    c.name,
                    if is_cl { "__opencl" } else { "" }
                );
                // compare the tile against the same rectangle of the full frame
                let mut mx = 0f32;
                let mut same = cropped.len() == out.len();
                for (a, b) in cropped.chunks(4).zip(out.chunks(4)) {
                    for k in 0..4 {
                        let d = (b[k] - a[k]).abs();
                        if d > mx {
                            mx = d;
                        }
                        if a[k].to_bits() != b[k].to_bits() {
                            same = false;
                        }
                    }
                }
                let extra = format!(
                    "{}, \"roi\": {}, \"backend\": {}, \"vs_full_frame\": {{\"bitwise_equal\": \
                     {same}, \"max_abs\": {}}}",
                    proc_json(&pt),
                    roi_json(&der),
                    quote(backend),
                    fbits(mx)
                );
                let f = Fix {
                    module: "flip".into(),
                    version: ver,
                    image: "synthetic".into(),
                    case: case.clone(),
                    tap: format!("process{}() on the ROI its own modify_roi_in reported", if is_cl { "_cl" } else { "" }),
                    note: c.note.clone(),
                    extra,
                };
                write_fix(
                    dir,
                    &f,
                    &[
                        ("in.f32", bytes_of(&tile_px)),
                        ("out.f32", bytes_of(&out)),
                        ("oracle_full_crop.f32", bytes_of(&cropped)),
                    ],
                );
                rows.push(format!(
                    "{{\"orientation\": {o}, \"full\": [{w}, {h}], \"tile\": [{tx}, {ty}, {tw}, {th}], \
                     \"bitwise_equal\": {same}, \"case\": {}}}",
                    quote(&case)
                ));
                n += 1;
            }
        }
    }
    let extra = table_json(
        "\"detail\": \"flip is declared TILING_FULL_ROI, and these captures show why: process() reflects \
         within the ROI it is handed (roi_in->width/height), not within the frame. A tile whose \
         derived roi_in happens to equal the frame extent (every non-reflecting orientation, and the \
         full-frame tile of every orientation) matches the same rectangle of the full-frame output \
         bit for bit; a reflected tile whose derived extent is smaller reflects around its own edge \
         instead, so it differs by a permutation. That is a property of the source and the reason \
         the pipeline must hand this module the whole frame; the residual is recorded per tile \
         rather than asserted away. The CL half reads and writes a complete float4 per mapped \
         pixel and guards both the padded work items and the destination bounds.\"",
        &rows,
    );
    let f = Fix {
        module: "flip".into(),
        version: ver,
        image: "synthetic".into(),
        case: format!("{}-summary{}", c.name, if is_cl { "__opencl" } else { "" }),
        tap: "tile vs full-frame summary".into(),
        note: c.note.clone(),
        extra,
    };
    write_fix(dir, &f, &[]);
    Ok(n)
}

/// `roi-copy-mask-and-device` (crop): the three copy paths of dt_iop_copy_image_roi
/// - contiguous, row crop, per-pixel zero fill - on four floats per pixel and on
/// one mask lane, with canaries so a zero-filled or untouched sample is visible.
fn capture_crop_copy(ext: &Ext, id: i32, c: &Case, dir: &PathBuf, ver: u32) -> Result<usize, String> {
    let modes = c.strs("copy_modes");
    let mut rows = vec![];
    let mut n = 0usize;
    for mode in &modes {
        // each mode is a pair of rectangles chosen to hit one branch of the copy
        let (ri, ro): ((i32, i32, i32, i32), (i32, i32, i32, i32)) = match mode.as_str() {
            "equal extents with origins differing" => ((11, 7, 6, 4), (3, 2, 6, 4)),
            "valid contained row crop with nonnegative offset" => ((0, 0, 12, 9), (2, 1, 7, 5)),
            "padded per-pixel fallback with unavailable right or bottom samples" => ((0, 0, 5, 4), (2, 2, 8, 6)),
            _ => ((0, 0, 8, 6), (1, 1, 5, 4)),
        };
        // a crop box that yields this output rectangle from this input one
        let cx = ro.0 as f32 / ri.2 as f32;
        let cy = ro.1 as f32 / ri.3 as f32;
        let cw = (ro.0 + ro.2) as f32 / ri.2 as f32;
        let chh = (ro.1 + ro.3) as f32 / ri.3 as f32;
        set_crop(ext, id, cx, cy, cw, chh, -1, -1)?;
        // The copy branches are selected by the two rectangles the module is handed,
        // not by anything commit derives, so both are stated: the request is the
        // output rectangle and ri_* states the input buffer that accompanies it.
        // (crop's modify_roi_out can only produce an output narrower than its box,
        // so an equal-extent pair is reachable only by stating it.)
        let base = P434 {
            w: ro.2,
            h: ro.3,
            x: ro.0,
            y: ro.1,
            buf_w: ri.2,
            buf_h: ri.3,
            ri_set: 1,
            ri_x: ri.0,
            ri_y: ri.1,
            ri_w: ri.2,
            ri_h: ri.3,
            ri_scale: 1.0,
            ..P434::default()
        };
        let derived = do_roi(ext, id, "crop", &P434 { buf_w: ri.2, buf_h: ri.3, w: ri.2, h: ri.3, ..P434::default() }, 1).ok();
        let (ow, oh) = (ro.2.max(1), ro.3.max(1));
        let cfg = base;
        // the input buffer holds the input rectangle, coded with its own origin; the
        // call then writes the output rectangle
        let px = coded_rgba(ri.2 as usize, ri.3 as usize, (ri.0, ri.1));
        // a float copy runs the same path as the pixels; the four-float version is
        // what process() does, so it is the one captured as out.f32
        let (p, out, _) = do_process(ext, id, "crop", &cfg, &px, false, (ow, oh))?;
        // and the one-lane mask through distort_mask
        let mask_in = coded_mask(ri.2 as usize, ri.3 as usize);
        let mcfg = base;
        let (_, mask_out) = do_mask(ext, id, "crop", &mcfg, &mask_in, (ow, oh))?;
        let case = format!("{}-{}", c.name, safe_stem(mode));
        let planned = match &derived {
            Some(d) => format!("[{}, {}, {}, {}]", d.out_x, d.out_y, d.out_w, d.out_h),
            None => "null".to_string(),
        };
        let extra = format!(
            "{}, \"copy_mode\": {}, \"input_rect\": [{}, {}, {}, {}], \
             \"output_rect\": [{}, {}, {}, {}], \
             \"commit_derived_output\": {planned}, \
             \"detail\": \"equal extents copy contiguously from local (0,0) regardless of global \
             origins; unequal extents use dx/dy = out - in and copy rows when the extent tests pass \
             (those tests do not also require dx,dy >= 0); otherwise the per-pixel path fills \
             unavailable pixels with zero. The OpenCL path is a local origin-to-origin image copy \
             and has no padding kernel. commit_derived_output is what crop's own modify_roi_out \
             produces from this box, which is narrower than the box itself; the copy rectangles \
             above are the pair this probe states.\"",
            proc_json(&p),
            quote(mode),
            ri.0,
            ri.1,
            ri.2,
            ri.3,
            ro.0,
            ro.1,
            ro.2,
            ro.3
        );
        let f = Fix {
            module: "crop".into(),
            version: ver,
            image: "synthetic".into(),
            case: case.clone(),
            tap: "process() (four floats) and distort_mask() (one lane)".into(),
            note: c.note.clone(),
            extra,
        };
        write_fix(
            dir,
            &f,
            &[
                ("in.f32", bytes_of(&px)),
                ("out.f32", bytes_of(&out)),
                ("mask_in.f32", bytes_of(&mask_in)),
                ("mask_out.f32", bytes_of(&mask_out)),
            ],
        );
        rows.push(format!("{{\"copy_mode\": {}, \"case\": {}}}", quote(mode), quote(&case)));
        n += 1;
    }
    let extra = table_json("\"detail\": \"the three branches are separated by which inputs they change, so the census of zeros in out.f32 is itself the discriminator.\"", &rows);
    let f = Fix {
        module: "crop".into(),
        version: ver,
        image: "synthetic".into(),
        case: format!("{}_summary", c.name),
        tap: "copy summary".into(),
        note: c.note.clone(),
        extra,
    };
    write_fix(dir, &f, &[]);
    Ok(n)
}

/// `roi-and-point-transform-sequence` (crop): the ROI offset a tile needs and the
/// two point maps driven off it, with the export remainder and the fractional
/// scale visible in both.
fn capture_crop_sequence(ext: &Ext, id: i32, c: &Case, dir: &PathBuf, ver: u32) -> Result<usize, String> {
    let rects: Vec<[f32; 4]> = c
        .get("rectangles")
        .map(|v| {
            v.as_arr()
                .iter()
                .map(|r| {
                    let a = r.as_arr();
                    let mut o = [0.0f32; 4];
                    for (i, x) in a.iter().enumerate().take(4) {
                        o[i] = x.as_f64() as f32;
                    }
                    o
                })
                .collect()
        })
        .unwrap_or_default();
    let ratios: Vec<(i32, i32)> = c.pairs("ratios_n_d").iter().map(|(a, b)| (*a as i32, *b as i32)).collect();
    let scales = c.floats("scales");
    let origins: Vec<(i32, i32)> = c.pairs("origins").iter().map(|(a, b)| (*a as i32, *b as i32)).collect();
    let counts = c.ints("point_counts");
    let pipes = c.strs("pipe_kinds");
    let mut rows = vec![];
    let mut n = 0usize;
    let (bw, bh) = (641i32, 479i32);
    for r in &rects {
        for &(rn, rd) in &ratios {
            for &s in &scales {
                for &(ox, oy) in &origins {
                    for p in &pipes {
                        let bits = match p.as_str() {
                            "EXPORT" => DT_DEV_PIXELPIPE_EXPORT,
                            "THUMBNAIL" => DT_DEV_PIXELPIPE_THUMBNAIL,
                            _ => DT_DEV_PIXELPIPE_PREVIEW,
                        };
                        set_crop(ext, id, r[0], r[1], r[2], r[3], rn, rd)?;
                        let ow = ((bw as f32 * s) as i32).max(4);
                        let oh = ((bh as f32 * s) as i32).max(4);
                        let cfg = P434 {
                            pipe_type: bits,
                            buf_w: bw,
                            buf_h: bh,
                            w: ow,
                            h: oh,
                            x: ox,
                            y: oy,
                            scale: s,
                            iscale: s,
                            ..P434::default()
                        };
                        let roi = do_roi(ext, id, "crop", &cfg, 0)?;
                        // the point maps use the actual integer roi_out origin
                        let mut per_count = vec![];
                        for &count in &counts {
                            if count < 0 || count > 4096 {
                                continue;
                            }
                            let mut pts: Vec<f32> = Vec::with_capacity(count as usize * 2);
                            for i in 0..count {
                                // a ramp across the rectangle plus the plan's probe
                                // values, so a fractional scale moves them visibly
                                let t = i as f32 / count.max(1) as f32;
                                pts.push(t * ow as f32);
                                pts.push(t * oh as f32);
                            }
                            let mut fwd = pts.clone();
                            let fr = do_points(ext, id, "crop", &cfg, &mut fwd, 0)?;
                            let mut back = pts.clone();
                            let br = do_points(ext, id, "crop", &cfg, &mut back, 1)?;
                            per_count.push(format!(
                                "{{\"count\": {count}, \"fwd_return\": {fr}, \"back_return\": {br}, \
                                 \"fwd_first\": {}, \"back_first\": {}}}",
                                bit_pairs(&fwd, 4),
                                bit_pairs(&back, 4)
                            ));
                        }
                        rows.push(format!(
                            "{{\"rect\": [{}, {}, {}, {}], \"ratio\": [{rn}, {rd}], \"scale\": {}, \
                             \"origin\": [{ox}, {oy}], \"pipe\": {}, \"roi\": {}, \
                             \"points\": [{}]}}",
                            num(r[0]),
                            num(r[1]),
                            num(r[2]),
                            num(r[3]),
                            fbits(s),
                            quote(p),
                            roi_json(&roi),
                            per_count.join(", ")
                        ));
                        n += 1;
                    }
                }
            }
        }
    }
    // the float specials, one call each, so a NaN is not folded into a batch
    set_crop(ext, id, 0.13, 0.27, 0.81, 0.92, 0, 0)?;
    let cfg = P434 { buf_w: bw, buf_h: bh, w: bw, h: bh, ..P434::default() };
    let mut spec = vec![];
    for (label, x, y) in [
        ("NaN x", f32::NAN, 1.0f32),
        ("NaN y", 1.0f32, f32::NAN),
        ("+Inf", f32::INFINITY, 1.0),
        ("-Inf", f32::NEG_INFINITY, 1.0),
        ("-0", -0.0, -0.0),
    ] {
        let mut p = vec![x, y];
        let fr = do_points(ext, id, "crop", &cfg, &mut p, 0)?;
        let mut b = vec![x, y];
        let br = do_points(ext, id, "crop", &cfg, &mut b, 1)?;
        spec.push(format!(
            "{{\"probe\": {}, \"fwd_return\": {fr}, \"back_return\": {br}, \"forward\": {}, \
             \"backward\": {}}}",
            quote(label),
            bit_pairs(&p, 1),
            bit_pairs(&b, 1)
        ));
    }
    let extra = table_json(
        &format!(
            "\"specials\": [{}], \"detail\": \"the ROI input origin and the point-map offset are \
             different quantities: the first comes from modify_roi_in's clamp onto the scaled \
             buffer, the second from the integer roi_out origin the alignment may have shifted. \
             Both bypass when the offsets are nonpositive, and both parallelize above 100 points.\"",
            spec.join(", ")
        ),
        &rows,
    );
    let f = Fix {
        module: "crop".into(),
        version: ver,
        image: "synthetic".into(),
        case: c.name.clone(),
        tap: "ROI negotiation + distort_transform/backtransform".into(),
        note: c.note.clone(),
        extra,
    };
    write_fix(dir, &f, &[]);
    Ok(n + spec.len())
}

/// `tile-boundaries-and-malformed-state`: the same crop box through the tiled
/// rectangles and the full frame, and the state the module reaches for values the
/// plan calls invalid-domain (recorded as the module's own outcome, not as a raster).
fn capture_crop_tiles(ext: &Ext, id: i32, c: &Case, dir: &PathBuf, ver: u32) -> Result<usize, String> {
    let tiles = c.strs("tiles");
    let values = c.strs("values");
    let mut rows = vec![];
    let mut n = 0usize;
    let (w, h) = (129i32, 65i32);
    for tile in &tiles {
        let bits = if tile.contains("export") { DT_DEV_PIXELPIPE_EXPORT } else { DT_DEV_PIXELPIPE_PREVIEW };
        set_crop(ext, id, 0.05, 0.04, 0.72, 0.61, 0, 0)?;
        let cfg = P434 { pipe_type: bits, buf_w: w, buf_h: h, w, h, ..P434::default() };
        let full = do_roi(ext, id, "crop", &cfg, 1)?;
        // "split at odd origins" asks for a tile that straddles the crop origin
        let (tx, ty, tw, th) = match tile.as_str() {
            "full" => (full.out_x, full.out_y, full.out_w, full.out_h),
            "split at odd origins" => (
                full.out_x + 1,
                full.out_y + 1,
                (full.out_w - 2).max(4),
                (full.out_h - 2).max(4),
            ),
            _ => (full.out_x, full.out_y, (full.out_w & !1).max(4), (full.out_h & !1).max(4)),
        };
        let tcfg = P434 {
            pipe_type: bits,
            buf_w: w,
            buf_h: h,
            w: tw,
            h: th,
            x: tx,
            y: ty,
            ..P434::default()
        };
        let der = do_roi(ext, id, "crop", &tcfg, 2)?;
        let iw = der.derived_w.max(1);
        let ih = der.derived_h.max(1);
        let px = coded_rgba(iw as usize, ih as usize, (der.derived_x, der.derived_y));
        let pcfg = P434 {
            ri_set: 1,
            ri_x: der.derived_x,
            ri_y: der.derived_y,
            ri_w: iw,
            ri_h: ih,
            ri_scale: 1.0,
            ..P434::default().frame(iw, ih)
        };
        let (p, out, _) = do_process(ext, id, "crop", &pcfg, &px, false, (tw, th))?;
        let case = format!("{}-{}", c.name, tile.replace(' ', "_"));
        let extra = format!(
            "{}, \"full_roi\": {}, \"tile_roi\": {}, \"input_rect\": [{}, {}, {}, {}], \
             \"tile\": {}",
            proc_json(&p),
            roi_json(&full),
            roi_json(&der),
            der.derived_x,
            der.derived_y,
            iw,
            ih,
            quote(tile)
        );
        let f = Fix {
            module: "crop".into(),
            version: ver,
            image: "synthetic".into(),
            case: case.clone(),
            tap: "process() on the tile's own negotiated rectangle".into(),
            note: c.note.clone(),
            extra,
        };
        write_fix(dir, &f, &[("in.f32", bytes_of(&px)), ("out.f32", bytes_of(&out))]);
        rows.push(format!("{{\"tile\": {}, \"case\": {}}}", quote(tile), quote(&case)));
        n += 1;
    }
    // the malformed values are validation-only: the module's commit clamps its
    // box, so what matters is what it produced, not a raster
    for v in &values {
        let x = match v.as_str() {
            "NaN" => f32::NAN,
            "+Inf" => f32::INFINITY,
            "-Inf" => f32::NEG_INFINITY,
            "-0" => -0.0,
            "INT_MAX" => 2.1474836e9,
            "INT_MIN" => -2.1474836e9,
            other => other.parse().unwrap_or(0.0),
        };
        set_crop(ext, id, x, 0.0, 0.5, 0.5, -1, -1)?;
        let cfg = P434 { buf_w: w, buf_h: h, w, h, ..P434::default() };
        match do_commit(ext, id, "crop", &cfg, 28) {
            Ok(commit) => {
                // a NaN extent makes the ROI's float->int cast nonportable, so the
                // callback is only asked when the box stayed ordered
                let roi = do_roi(ext, id, "crop", &cfg, 1);
                rows.push(format!(
                    "{{\"value\": {}, \"piece\": {}, \"roi\": {}}}",
                    quote(v),
                    crop_piece(&commit.bytes),
                    match &roi {
                        Ok(r) => roi_json(r),
                        Err(e) => format!("{{\"callback\": {}}}", quote(e)),
                    }
                ));
                n += 1;
            }
            Err(e) => {
                rows.push(format!("{{\"value\": {}, \"commit_rejected\": {}}}", quote(v), quote(&e)));
                n += 1;
            }
        }
    }
    let extra = table_json(
        "\"detail\": \"INT_MIN passed to integer abs and a nonrepresentable float cast have no \
         portable result, so those probes are recorded at the commit/validation boundary rather \
         than as oracle rasters; the tile captures compare a tiled output with the same full-frame \
         rectangle, which crop's plain copy makes exact by construction.\"",
        &rows,
    );
    let f = Fix {
        module: "crop".into(),
        version: ver,
        image: "synthetic".into(),
        case: format!("{}_summary", c.name),
        tap: "tile and malformed-state summary".into(),
        note: c.note.clone(),
        extra,
    };
    write_fix(dir, &f, &[]);
    Ok(n)
}

/// `tap-generation-and-edge-replication`: the plan's tap arrays are the oracle the
/// harness cannot read directly (they are scratch inside the resampler), so the
/// capture is the output of each kernel on patterns designed to expose them:
/// constant, isolated impulses, a signed checkerboard and ramps, at every
/// interpolator and scale.
fn capture_fs_taps(ext: &Ext, id: i32, c: &Case, dir: &PathBuf, ver: u32) -> Result<usize, String> {
    let interps = c.strs("interpolators");
    let scales = c.floats("scales");
    let patterns = c.strs("patterns");
    let orig = conf_get_float(ext, "plugins/lighttable/export/pixel_interpolator");
    let mut rows = vec![];
    let mut n = 0usize;
    let (iw, ih) = (37i32, 23i32);
    for it in &interps {
        conf_set_str(ext, "plugins/lighttable/export/pixel_interpolator", it)?;
        let resolved = interp_resolved(ext);
        for &s in &scales {
            for pat in &patterns {
                set_fs(ext, id, 0)?;
                let ow = ((iw as f32 * s) as i32).max(4);
                let oh = ((ih as f32 * s) as i32).max(4);
                let cfg = P434 {
                    pipe_type: DT_DEV_PIXELPIPE_EXPORT,
                    buf_w: iw,
                    buf_h: ih,
                    w: ow,
                    h: oh,
                    scale: s,
                    iscale: s,
                    ..P434::default()
                };
                let fill = |w: i32, h: i32, _x: i32, _y: i32| -> Vec<f32> {
                    let mut px = vec![0f32; (w * h * 4) as usize];
                    let put = |px: &mut Vec<f32>, x: i32, y: i32, ch: usize, v: f32| {
                        if x >= 0 && y >= 0 && x < w && y < h {
                            px[((y * w + x) * 4) as usize + ch] = v;
                        }
                    };
                    match pat.as_str() {
                        "constant RGBA" => {
                            for v in px.chunks_exact_mut(4) {
                                v[0] = 0.25;
                                v[1] = 0.5;
                                v[2] = 0.75;
                                v[3] = 1.0;
                            }
                        }
                        "isolated impulses in each lane at center and every edge" => {
                            for (x, y) in [
                                (0, 0),
                                (w - 1, 0),
                                (0, h - 1),
                                (w - 1, h - 1),
                                (w / 2, h / 2),
                                (w / 2, 0),
                                (0, h / 2),
                            ] {
                                for ch in 0..4 {
                                    put(&mut px, x, y, ch, 1.0);
                                }
                            }
                        }
                        "signed HDR checkerboard" => {
                            for y in 0..h {
                                for x in 0..w {
                                    let v = if (x + y) % 2 == 0 { 4.0 } else { -0.5 };
                                    for ch in 0..3 {
                                        put(&mut px, x, y, ch, v * (1.0 - ch as f32 * 0.25));
                                    }
                                    put(&mut px, x, y, 3, 0.5);
                                }
                            }
                        }
                        _ => {
                            for y in 0..h {
                                for x in 0..w {
                                    put(&mut px, x, y, 0, x as f32 / w as f32);
                                    put(&mut px, x, y, 1, y as f32 / h as f32);
                                    put(&mut px, x, y, 2, 0.125);
                                    put(&mut px, x, y, 3, 0.875);
                                }
                            }
                        }
                    }
                    px
                };
                match run_resample(ext, id, "finalscale", &cfg, &fill) {
                    Ok((proc, input, out, mask)) => {
                        let case = format!(
                            "{}-{}-{}-{}s{}",
                            c.name,
                            it,
                            pat.split_whitespace().next().unwrap_or("pat").replace(' ', "_"),
                            scale_tag(s),
                            ow
                        );
                        let extra = format!(
                            "{}, \"interpolator\": {}, \"resolved\": {resolved}, \"pattern\": {}, \
                             \"scale\": {}",
                            proc_json(&proc),
                            quote(it),
                            quote(pat),
                            fbits(s)
                        );
                        let f = Fix {
                            module: "finalscale".into(),
                            version: ver,
                            image: "synthetic".into(),
                            case: case.clone(),
                            tap: "process() on the module's own negotiated ROI".into(),
                            note: c.note.clone(),
                            extra,
                        };
                        write_fix(dir, &f, &[("in.f32", bytes_of(&input)), ("out.f32", bytes_of(&out)), ("mask_out.f32", bytes_of(&mask))]);
                        rows.push(format!("{{\"pattern\": {}, \"case\": {}}}", quote(pat), quote(&case)));
                        n += 1;
                    }
                    Err(e) => rows.push(format!(
                        "{{\"interpolator\": {}, \"pattern\": {}, \"scale\": {}, \"not_captured\": {}}}",
                        quote(it),
                        quote(pat),
                        fbits(s),
                        quote(&e)
                    )),
                }
            }
        }
    }
    let _ = conf_set_str(ext, "plugins/lighttable/export/pixel_interpolator", &orig.0);
    let extra = table_json(
        "\"detail\": \"a constant field proves weight normalization and the replicated index \
         multiplicity; an isolated impulse gives the exact tap shape at the centre and at every \
         edge; the signed checkerboard exposes negative taps and lane-3 ringing that a clamped \
         resampler would hide. ceil_fast at a positive integral quotient is exercised by the scales \
         whose inverse is exact.\"",
        &rows,
    );
    let f = Fix {
        module: "finalscale".into(),
        version: ver,
        image: "synthetic".into(),
        case: format!("{}_summary", c.name),
        tap: "tap generation summary".into(),
        note: c.note.clone(),
        extra,
    };
    write_fix(dir, &f, &[]);
    Ok(n)
}

/// `lab-inverse-and-shaper-boundaries` / `colorout-boundary-and-display-twin`:
/// per-profile Lab samples at the inverse's own breakpoints, recorded with the
/// gamma module's quantizer applied to the same pixels so the end-to-end byte
/// comparison the plan asks for has both halves in one fixture.
fn capture_co_lab(ext: &Ext, id: i32, c: &Case, dir: &PathBuf, ver: u32) -> Result<usize, String> {
    let profiles: Vec<i32> = c
        .get("profiles")
        .map(|v| {
            v.as_arr()
                .iter()
                .map(|x| match x.as_str().as_str() {
                    "sRGB" => 1,
                    "linear Rec.709" => 3,
                    "linear Rec.2020" => 4,
                    "PQ P3" => 24,
                    "HLG Rec.2020" => 23,
                    "Display P3" => 26,
                    other => other.parse().unwrap_or(1),
                })
                .collect()
        })
        .unwrap_or_else(|| vec![1, 4]);
    // the Lab samples: the dossier's own breakpoints
    let mut lab: Vec<[f32; 4]> = vec![];
    for l in [0.0f32, 8.0, 100.0] {
        lab.push([l, 0.0, 0.0, 0.25]);
        lab.push([f32::from_bits(l.to_bits() - 1), 0.0, 0.0, 0.25]);
        lab.push([f32::from_bits(l.to_bits() + 1), 0.0, 0.0, 0.25]);
    }
    // the f crossing 0.20689655172413796: a = (f - fy)*500 with fy from L
    let fy = (50.0f32 + 16.0) / 116.0;
    let fbrk = 0.20689655172413796f32;
    for a in [
        (fbrk - fy) * 500.0,
        f32::from_bits(((fbrk - fy) * 500.0).to_bits() - 1),
        f32::from_bits(((fbrk - fy) * 500.0).to_bits() + 1),
    ] {
        lab.push([50.0, a, 0.0, 0.5]);
    }
    // an x at exactly 1 (the last LUT bin) and its neighbours, via L = 100
    for l in [100.0f32, f32::from_bits(100.0f32.to_bits() - 1), 101.0] {
        lab.push([l, 0.0, 0.0, 0.75]);
    }
    lab.push([120.0, 0.0, 0.0, 0.0]);
    lab.push([50.0, f32::NAN, 0.0, 1.0]);
    lab.push([50.0, f32::INFINITY, 0.0, 1.0]);
    lab.push([50.0, 0.0, f32::NEG_INFINITY, 1.0]);
    let input: Vec<f32> = lab.iter().flat_map(|p| p.iter().copied()).collect();
    let mut rows = vec![];
    let mut n = 0usize;
    for &t in &profiles {
        for force in [false, true] {
            set_force_lcms2(ext, force)?;
            for &it in &[0i32, 1] {
                set_co(ext, id, t, "", it)?;
                let cfg = P434 { in_cst: 1, ..co_lab_cfg(lab.len() as i32, 1) };
                match do_process(ext, id, "colorout", &cfg, &input, false, (lab.len() as i32, 1)) {
                    Ok((p, out, _)) => {
                        // the same pixels through gamma's quantizer, as the twin
                        // comparison needs the encoded bytes from one source
                        let gbytes = match gamma_run(ext, id, &out, 0, lab.len() as i32, 1) {
                            Ok((b, _)) => b,
                            Err(e) => {
                                rows.push(format!(
                                    "{{\"type\": {t}, \"intent\": {it}, \"gamma_twin_failed\": {}}}",
                                    quote(&e)
                                ));
                                vec![]
                            }
                        };
                        let case = format!("{}-t{t}i{it}{}", c.name, if force { "-lcms" } else { "" });
                        let (pj, _) = piece_profile(ext, id, &cfg, 8);
                        let extra = format!(
                            "{}, {pj}, \"gamma_bytes_bgr\": {}, \
                             \"detail\": \"the Lab inverse uses fy=(L+16)/116, fx=a/500+fy, \
                             fz=-b/200+fy and the 0.20689655172413796 cube-root branch; the LUT \
                             lookup clamps both ends and the lower tap index to 65534, so x=1 \
                             reaches LUT[65535] through f=1. The gamma bytes beside them are the \
                             normal BGR conversion of this module's own output, which is the \
                             end-to-end comparison the plan asks for.\"",
                            proc_json(&p),
                            format!(
                                "[{}]",
                                gbytes
                                    .chunks(4)
                                    .map(|b| format!("[{}, {}, {}, {}]", b[0], b[1], b[2], b[3]))
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            )
                        );
                        let f = Fix {
                            module: "colorout".into(),
                            version: ver,
                            image: "synthetic".into(),
                            case: case.clone(),
                            tap: "process() on the inverse's breakpoints, plus gamma's bytes".into(),
                            note: c.note.clone(),
                            extra,
                        };
                        write_fix(dir, &f, &[("in.f32", bytes_of(&input)), ("out.f32", bytes_of(&out))]);
                        rows.push(format!("{{\"type\": {t}, \"intent\": {it}, \"case\": {}}}", quote(&case)));
                        n += 1;
                    }
                    Err(e) => rows.push(format!(
                        "{{\"type\": {t}, \"intent\": {it}, \"not_captured\": {}}}",
                        quote(&e)
                    )),
                }
            }
        }
    }
    let _ = set_force_lcms2(ext, false);
    let extra = table_json("\"detail\": \"samples are chosen so the f32 boundary values are reachable by construction rather than by inverting a matrix.\"", &rows);
    let f = Fix {
        module: "colorout".into(),
        version: ver,
        image: "synthetic".into(),
        case: format!("{}_summary", c.name),
        tap: "Lab inverse summary".into(),
        note: c.note.clone(),
        extra,
    };
    write_fix(dir, &f, &[]);
    Ok(n)
}

/// `mask-resample` and `tile-seams-threading-and-devices`: the one-channel
/// resampler with its clamp, and the same output from the module's own tile
/// rectangles. A device capture is only attempted when the runtime has one; the
/// reason is recorded otherwise.
fn capture_fs_mask(ext: &Ext, id: i32, c: &Case, dir: &PathBuf, ver: u32, backend: &str) -> Result<usize, String> {
    let interps = c.strs("interpolators");
    let scales = c.floats("scales");
    let pipes = {
        let p = c.strs("pipe_kinds");
        if p.is_empty() {
            // `tile-seams-threading-and-devices` names dimensions, scales and
            // origins but no pipe; the export pipe is the one whose wrapper zeroes
            // the origins and whose readback falls back to the host, so both halves
            // of the plan's seam question are answered on it.
            vec!["EXPORT".to_string()]
        } else {
            p
        }
    };
    let origins: Vec<(i32, i32)> = c.pairs("origins").iter().map(|(a, b)| (*a as i32, *b as i32)).collect();
    let patterns = {
        let p = c.strs("patterns");
        if p.is_empty() {
            // `tile-seams-threading-and-devices` names dimensions, scales and
            // interpolators but no mask shape; the four the plan documents for the
            // mask are what exposes a seam (a pulse, a ramp, a hard edge, specials),
            // so that case runs them against the same tiling geometry.
            vec![
                "single-lane pulse".to_string(),
                "signed ramp".to_string(),
                "0/1 hard edge".to_string(),
                "NaN/Inf diagnostics".to_string(),
            ]
        } else {
            p
        }
    };
    let backends = c.strs("backends");
    let orig = conf_get_float(ext, "plugins/lighttable/export/pixel_interpolator");
    let mut rows = vec![];
    let mut n = 0usize;
    // `tile-seams-threading-and-devices` names full frame dimensions; the
    // single-shape `mask-resample` case does not, so a small frame is used there.
    let dims: Vec<(i32, i32)> = {
        let d = c.pairs("dimensions");
        if d.is_empty() { vec![(41, 29)] } else { d.iter().map(|(a, b)| (*a as i32, *b as i32)).collect() }
    };
    let cl = opencl_state(ext);
    // On the OpenCL pass this process has the runtime started, so the case's device
    // half is a real measurement: the same rectangle through the module's own
    // process_cl, with its delta against the CPU fixture recorded beside it.
    let is_cl = backend == "opencl";
    // The CPU captures are the oracle and belong to the plain pass; the OpenCL pass
    // only adds the device halves, so it does not re-run them.
    for it in &interps {
        if is_cl {
            break;
        }
        conf_set_str(ext, "plugins/lighttable/export/pixel_interpolator", it)?;
        let resolved = interp_resolved(ext);
        for &(iw, ih) in &dims {
        for &s in &scales {
            for p in &pipes {
                let bits = if p.starts_with("EXPORT") { DT_DEV_PIXELPIPE_EXPORT } else { DT_DEV_PIXELPIPE_FULL };
                for &(ox, oy) in origins.iter().chain(std::iter::once(&(0, 0))) {
                    for pat in &patterns {
                        set_fs(ext, id, 0)?;
                        let ow = ((iw as f32 * s) as i32).max(4);
                        let oh = ((ih as f32 * s) as i32).max(4);
                        let cfg = P434 {
                            pipe_type: bits,
                            buf_w: iw,
                            buf_h: ih,
                            w: ow,
                            h: oh,
                            x: ox,
                            y: oy,
                            scale: s,
                            iscale: s,
                            ..P434::default()
                        };
                        let der = do_roi(ext, id, "finalscale", &cfg, 2)?;
                        let dw = der.derived_w.max(1);
                        let dh = der.derived_h.max(1);
                        let mask_in: Vec<f32> = match pat.as_str() {
                            "single-lane pulse" => {
                                let mut v = vec![0f32; (dw * dh) as usize];
                                let c = ((dh / 2) * dw + dw / 2) as usize;
                                v[c] = 1.0;
                                v
                            }
                            "signed ramp" => (0..dw * dh).map(|i| -0.5 + i as f32 / 64.0).collect(),
                            "0/1 hard edge" => (0..dw * dh).map(|i| if i % dw < dw / 2 { 0.0 } else { 1.0 }).collect(),
                            _ => {
                                let mut v = (0..dw * dh).map(|i| (i % 7) as f32 / 6.0).collect::<Vec<_>>();
                                if v.len() > 3 {
                                    v[1] = f32::NAN;
                                    v[2] = f32::INFINITY;
                                }
                                v
                            }
                        };
                        let mcfg = P434 {
                            w: ow,
                            h: oh,
                            x: der.out_x,
                            y: der.out_y,
                            scale: s,
                            ri_set: 1,
                            ri_x: der.derived_x,
                            ri_y: der.derived_y,
                            ri_w: dw,
                            ri_h: dh,
                            ri_scale: der.derived_scale,
                            ..P434::default()
                        };
                        match do_mask(ext, id, "finalscale", &mcfg, &mask_in, (ow, oh)) {
                            Ok((roi, mask_out)) => {
                                let case = format!(
                                    "{}-{}-{}s{}-o{ox}_{oy}",
                                    c.name,
                                    it,
                                    pat.split_whitespace().next().unwrap_or("pat"),
                                    scale_tag(s)
                                );
                                let extra = format!(
                                    "\"roi_in\": {{\"x\": {}, \"y\": {}, \"w\": {}, \"h\": {}, \
                                     \"scale\": {}}}, \"roi_out\": {{\"x\": {}, \"y\": {}, \"w\": {}, \
                                     \"h\": {}, \"scale\": {}}}, \"interpolator\": {}, \
                                     \"resolved\": {resolved}, \"pattern\": {}, \"scale\": {}, \
                                     \"pipe\": {}, \"backend\": \"CPU\", \
                                     \"detail\": \"a filtered mask is clamped after resampling, while \
                                     an exact unity copy preserves the copied float bits including \
                                     out-of-range and special values; export keeps the plain \
                                     output-origin phase.\"",
                                    roi.in_x,
                                    roi.in_y,
                                    roi.in_w,
                                    roi.in_h,
                                    fbits(roi.in_scale),
                                    roi.out_x,
                                    roi.out_y,
                                    roi.out_w,
                                    roi.out_h,
                                    fbits(roi.out_scale),
                                    quote(it),
                                    quote(pat),
                                    fbits(s),
                                    quote(p)
                                );
                                let f = Fix {
                                    module: "finalscale".into(),
                                    version: ver,
                                    image: "synthetic".into(),
                                    case: case.clone(),
                                    tap: "distort_mask() (one channel)".into(),
                                    note: c.note.clone(),
                                    extra,
                                };
                                write_fix(dir, &f, &[("mask_in.f32", bytes_of(&mask_in)), ("mask_out.f32", bytes_of(&mask_out))]);
                                rows.push(format!("{{\"pattern\": {}, \"case\": {}}}", quote(pat), quote(&case)));
                                n += 1;
                            }
                            Err(e) => rows.push(format!(
                                "{{\"interpolator\": {}, \"pattern\": {}, \"scale\": {}, \"not_captured\": {}}}",
                                quote(it),
                                quote(pat),
                                fbits(s),
                                quote(&e)
                            )),
                        }
                    }
                }
            }
        }
        }
    }
    let _ = conf_set_str(ext, "plugins/lighttable/export/pixel_interpolator", &orig.0);
    // `tile-seams-threading-and-devices` also asks for the same output rectangle
    // from halo-expanded windows at the planned overlaps, which is the seam
    // measurement itself: a tile whose input carries more of the frame must agree
    // with the full-frame oracle, and the residual is recorded rather than
    // tolerated.
    let overlaps = c.ints("overlap");
    let mut seam_rows = vec![];
    if !overlaps.is_empty() && !is_cl {
        for &(fw, fh) in &dims {
            for &s in &scales {
                for it in &interps {
                    conf_set_str(ext, "plugins/lighttable/export/pixel_interpolator", it)?;
                    let ow = ((fw as f32 * s) as i32).max(4);
                    let oh = ((fh as f32 * s) as i32).max(4);
                    set_fs(ext, id, 0)?;
                    let cfg = P434 {
                        pipe_type: DT_DEV_PIXELPIPE_EXPORT,
                        buf_w: fw,
                        buf_h: fh,
                        w: ow,
                        h: oh,
                        scale: s,
                        iscale: s,
                        ..P434::default()
                    };
                    let fill = |w: i32, h: i32, _x: i32, _y: i32| coded_rgba(w as usize, h as usize, (0, 0));
                    let (_proc, _fin, full, _m) = match run_resample(ext, id, "finalscale", &cfg, &fill) {
                        Ok(v) => v,
                        Err(e) => {
                            seam_rows.push(format!("{{\"not_captured\": {}}}", quote(&e)));
                            continue;
                        }
                    };
                    let roi = _proc.roi;
                    for &ov in &overlaps {
                        let tx = (ow / 3).max(0);
                        let ty = (oh / 3).max(0);
                        let tw = (ow / 3).max(4);
                        let th = (oh / 3).max(4);
                        // the window in *input* space, expanded by the overlap
                        let ix = ((tx as f32) / s) as i32 - ov;
                        let iy = ((ty as f32) / s) as i32 - ov;
                        let iw = ((tw as f32) / s) as i32 + 2 * ov;
                        let ih = ((th as f32) / s) as i32 + 2 * ov;
                        if ix < 0 || iy < 0 || ix + iw > fw || iy + ih > fh || iw <= 0 || ih <= 0 {
                            seam_rows.push(format!(
                                "{{\"dims\": [{fw}, {fh}], \"scale\": {}, \"interpolator\": {}, \
                                 \"overlap\": {ov}, \"not_captured\": \"the expanded window leaves the frame\"}}",
                                fbits(s),
                                quote(it)
                            ));
                            continue;
                        }
                        let win: Vec<f32> = {
                            let base = coded_rgba(fw as usize, fh as usize, (0, 0));
                            let mut v = Vec::with_capacity((iw * ih * 4) as usize);
                            for y in 0..ih {
                                for x in 0..iw {
                                    let so = (((iy + y) * fw) + ix + x) as usize * 4;
                                    v.extend_from_slice(&base[so..so + 4]);
                                }
                            }
                            v
                        };
                        let tcfg = P434 {
                            pipe_type: DT_DEV_PIXELPIPE_EXPORT,
                            buf_w: iw,
                            buf_h: ih,
                            w: tw,
                            h: th,
                            x: tx,
                            y: ty,
                            scale: s,
                            iscale: s,
                            ri_set: 1,
                            ri_x: 0,
                            ri_y: 0,
                            ri_w: iw,
                            ri_h: ih,
                            ri_scale: s,
                            ..P434::default()
                        };
                        let (tres, tout, _) = match do_process(ext, id, "finalscale", &tcfg, &win, false, (tw, th)) {
                            Ok(v) => v,
                            Err(e) => {
                                seam_rows.push(format!(
                                    "{{\"dims\": [{fw}, {fh}], \"scale\": {}, \"interpolator\": {}, \
                                     \"overlap\": {ov}, \"not_captured\": {}}}",
                                    fbits(s),
                                    quote(it),
                                    quote(&e)
                                ));
                                continue;
                            }
                        };
                        // the oracle: the same rectangle out of the full frame
                        let mut mx = 0f32;
                        let mut mean = 0f64;
                        let mut cnt = 0u64;
                        let mut same = true;
                        for j in 0..tout.len() / 4 {
                            let oy2 = j as i32 / (tres.roi.out_w.max(1));
                            let ox2 = j as i32 % (tres.roi.out_w.max(1));
                            let fx = tres.roi.out_x + ox2 - roi.out_x;
                            let fy = tres.roi.out_y + oy2 - roi.out_y;
                            if fx < 0 || fy < 0 || fx >= roi.out_w || fy >= roi.out_h {
                                continue;
                            }
                            let so = ((fy * roi.out_w + fx) as usize) * 4;
                            for k in 0..4 {
                                let d = (tout[j * 4 + k] - full[so + k]).abs();
                                if d > mx {
                                    mx = d;
                                }
                                mean += d as f64;
                                cnt += 1;
                                if tout[j * 4 + k].to_bits() != full[so + k].to_bits() {
                                    same = false;
                                }
                            }
                        }
                        seam_rows.push(format!(
                            "{{\"dims\": [{fw}, {fh}], \"scale\": {}, \"interpolator\": {}, \
                             \"window_input\": {{\"x\": {ix}, \"y\": {iy}, \"w\": {iw}, \"h\": {ih}}}, \
                             \"overlap\": {ov}, \"tile_out_wh\": [{tw}, {th}], \"samples\": {cnt}, \
                             \"bitwise_equal\": {same}, \"max_abs\": {}, \"mean_abs\": {}}}",
                            fbits(s),
                            quote(it),
                            fbits(mx),
                            fbits((mean / cnt.max(1) as f64) as f32)
                        ));
                        n += 1;
                    }
                }
            }
        }
    }
    let mut dev_rows = vec![];
    let (dw0, dh0) = (dims[0].0, dims[0].1);
    // On the OpenCL pass the runtime is up, so the module's own process_cl runs the
    // same rectangle and its delta against a CPU run of the same geometry is recorded.
    // The CPU captures stay the oracle; this is a separate measurement because the CL
    // vertical reduction is a power-of-two local reduction.
    if is_cl {
        for it in &interps {
            conf_set_str(ext, "plugins/lighttable/export/pixel_interpolator", it)?;
            for &s in &scales {
                for &(ox, oy) in &[(0i32, 0i32), (17, 13)] {
                    let ow = ((dw0 as f32 * s) as i32).max(4);
                    let oh = ((dh0 as f32 * s) as i32).max(4);
                    set_fs(ext, id, 0)?;
                    let cfg = P434 {
                        pipe_type: DT_DEV_PIXELPIPE_EXPORT,
                        buf_w: dw0,
                        buf_h: dh0,
                        w: ow,
                        h: oh,
                        x: ox,
                        y: oy,
                        scale: s,
                        iscale: s,
                        ri_set: 1,
                        ri_x: 0,
                        ri_y: 0,
                        ri_w: dw0,
                        ri_h: dh0,
                        ri_scale: s,
                        use_opencl: 1,
                        ..P434::default()
                    };
                    let fill = |w: i32, h: i32, _x: i32, _y: i32| coded_rgba(w as usize, h as usize, (0, 0));
                    let input = fill(dw0, dh0, 0, 0);
                    // the CPU reference for the same geometry, taken in this process
                    // so the delta is a like-for-like measurement of the device's
                    // reduction order rather than a comparison across runs
                    let cpu_cfg = P434 { use_opencl: 0, ..cfg };
                    let cpu_ref = do_process(ext, id, "finalscale", &cpu_cfg, &input, false, (ow, oh))
                        .map(|(_, o, _)| o);
                    match do_process(ext, id, "finalscale", &cfg, &input, false, (ow, oh)) {
                        Ok((p, out, _)) => {
                            let delta = match &cpu_ref {
                                Ok(a) if a.len() == out.len() => {
                                    let mut mx = 0f32;
                                    let mut sum = 0f64;
                                    let mut cnt = 0u64;
                                    let mut same = true;
                                    for (x, y) in a.iter().zip(out.iter()) {
                                        if x.is_finite() && y.is_finite() {
                                            let d = (y - x).abs();
                                            if d > mx {
                                                mx = d;
                                            }
                                            sum += d as f64;
                                            cnt += 1;
                                        }
                                        if x.to_bits() != y.to_bits() {
                                            same = false;
                                        }
                                    }
                                    format!(
                                        "\"delta_vs_cpu\": {{\"finite_samples\": {cnt}, \
                                         \"max_abs\": {}, \"mean_abs\": {}, \"bit_identical\": {same}}}",
                                        fbits(mx),
                                        fbits((sum / cnt.max(1) as f64) as f32)
                                    )
                                }
                                Ok(_) => "\"delta_vs_cpu\": {\"unavailable\": \"extent mismatch\"}".to_string(),
                                Err(e) => format!("\"delta_vs_cpu\": {{\"unavailable\": {}}}", quote(e)),
                            };
                            dev_rows.push(format!(
                                "{{\"interpolator\": {}, \"scale\": {}, \"origin\": [{ox}, {oy}], \
                                 \"out_wh\": [{ow}, {oh}], {}, {delta}, \"device\": {}}}",
                                quote(it),
                                fbits(s),
                                proc_json(&p),
                                quote(&opencl_device(ext, p.device))
                            ));
                            let case = format!(
                                "tile-seams-threading-and-devices-{}-{}s{}-o{ox}_{oy}__opencl",
                                it,
                                "coded",
                                scale_tag(s)
                            );
                            let f = Fix {
                                module: "finalscale".into(),
                                version: ver,
                                image: "synthetic".into(),
                                case: case.clone(),
                                tap: "process_cl() on the CPU-captured rectangle".into(),
                                note: c.note.clone(),
                                extra: format!(
                                    "{}, \"interpolator\": {}, \"scale\": {}, \"backend\": \"OpenCL\"",
                                    proc_json(&p),
                                    quote(it),
                                    fbits(s)
                                ),
                            };
                            write_fix(dir, &f, &[("in.f32", bytes_of(&input)), ("out.f32", bytes_of(&out))]);
                            n += 1;
                        }
                        Err(e) => dev_rows.push(format!(
                            "{{\"interpolator\": {}, \"scale\": {}, \"origin\": [{ox}, {oy}], \
                             \"cl_rejected\": {}}}",
                            quote(it),
                            fbits(s),
                            quote(&e)
                        )),
                    }
                }
            }
        }
        let _ = conf_set_str(ext, "plugins/lighttable/export/pixel_interpolator", &orig.0);
    }
    if !is_cl {
        // The CPU pass records what the device half would need; the module's own
        // upscale rejection is a CPU-side decision (finalscale.c:88-101, 145-153),
        // so it is measurable here without a device.
        for b in &backends {
            if !b.contains("OpenCL") {
                continue;
            }
            set_fs(ext, id, 0)?;
            let cfg = P434 {
                pipe_type: DT_DEV_PIXELPIPE_EXPORT,
                use_opencl: 1,
                buf_w: dw0,
                buf_h: dh0,
                w: 4 * dw0,
                h: 4 * dh0,
                scale: 4.0,
                iscale: 4.0,
                ..P434::default()
            };
            let up = do_process(ext, id, "finalscale", &cfg, &coded_rgba(dw0 as usize, dh0 as usize, (0, 0)), false, (4 * dw0, 4 * dh0));
            dev_rows.push(format!(
                "{{\"backend\": {}, \"runtime_in_this_process\": {{\"inited\": {}, \"enabled\": {}, \
                 \"devices\": {}}}, \"upscale_rejected\": {}, \"reason\": {}}}",
                quote(b),
                cl.0,
                cl.1,
                cl.2,
                up.is_err(),
                quote(&match &up {
                    Ok(_) => "the upscale was not rejected".to_string(),
                    Err(e) => e.clone(),
                })
            ));
        }
    }
    let extra = table_json(
        &format!(
            "\"device_cases\": [{}], \"seam_cases\": [{}], \"detail\": \"the CPU captures are the \
             oracle; a device capture is a separate measurement because the CL vertical reduction is \
             a power-of-two local reduction with a different summation order, and the export wrapper \
             falls back to a host readback when the tap count does not fit a work group. A seam run \
             compares a window's output rectangle with the same rectangle of the full-frame capture, \
             so any residual is measured rather than assumed away.\"",
            dev_rows.join(", "),
            seam_rows.join(", ")
        ),
        &rows,
    );
    let f = Fix {
        module: "finalscale".into(),
        version: ver,
        image: "synthetic".into(),
        case: format!("{}_summary{}", c.name, if is_cl { "__opencl" } else { "" }),
        tap: "mask/device summary".into(),
        note: c.note.clone(),
        extra,
    };
    write_fix(dir, &f, &[]);
    Ok(n)
}

fn opencl_state(ext: &Ext) -> (bool, bool, i32, i32) {
    let mut s = [0f32; 4];
    if unsafe { (ext.cl_state)(s.as_mut_ptr(), 4) } != 0 {
        return (false, false, 0, -1);
    }
    (s[0] > 0.5, s[1] > 0.5, s[2] as i32, s[3] as i32)
}

fn opencl_device(ext: &Ext, devid: i32) -> String {
    let mut b = [0u8; 512];
    let n = unsafe { (ext.cl_dev)(devid, b.as_mut_ptr(), 512) };
    let n = n.max(0) as usize;
    String::from_utf8_lossy(&b[..n]).into_owned()
}

/// `allocation-and-special-values` and any remaining finalscale scale sweep: the
/// scales the plan names, on a padded buffer, recording the census rather than
/// asserting any tolerance.
fn capture_fs_specials(ext: &Ext, id: i32, c: &Case, dir: &PathBuf, ver: u32) -> Result<usize, String> {
    let scales = c.floats("scales");
    let values = c.strs("values");
    let faults = c.strs("faults");
    let orig = conf_get_float(ext, "plugins/lighttable/export/pixel_interpolator");
    let _ = conf_set_str(ext, "plugins/lighttable/export/pixel_interpolator", "lanczos3");
    let mut rows = vec![];
    let mut n = 0usize;
    let (iw, ih) = (33i32, 21i32);
    for &s in &scales {
        for v in &values {
            for fault in &faults {
                // An allocation failure inside the plan builder cannot be injected
                // without replacing darktable's allocator, so only the no-fault
                // geometry is a capture; the fault variants are recorded as
                // not-captured with that reason rather than mislabelled rows.
                if fault != "none" {
                    rows.push(format!(
                        "{{\"value\": {}, \"scale\": {}, \"fault\": {}, \"not_captured\": {}}}",
                        quote(v),
                        fbits(s),
                        quote(fault),
                        quote("plan-allocation failure: darktable's allocator would have to be replaced to inject it, so no raster is claimed for this row")
                    ));
                    continue;
                }
                set_fs(ext, id, 0)?;
                let ow = ((iw as f32 * s) as i32).max(4);
                let oh = ((ih as f32 * s) as i32).max(4);
                let cfg = P434 {
                    pipe_type: DT_DEV_PIXELPIPE_EXPORT,
                    buf_w: iw,
                    buf_h: ih,
                    w: ow,
                    h: oh,
                    scale: s,
                    iscale: s,
                    ..P434::default()
                };
                let names = named_value(v);
                let fill = |w: i32, h: i32, _x: i32, _y: i32| -> Vec<f32> {
                    let val = names.first().copied().unwrap_or(0.0);
                    let mut px = coded_rgba(w as usize, h as usize, (0, 0));
                    // one lane at the probe value, the rest coded, so the special is
                    // visible against a known field
                    for p in px.chunks_exact_mut(4) {
                        p[0] = val;
                    }
                    px
                };
                match run_resample(ext, id, "finalscale", &cfg, &fill) {
                    Ok((proc, input, out, mask)) => {
                        let case = format!(
                            "{}-{}-{}s{}-{}",
                            c.name,
                            v.replace(' ', "_"),
                            scale_tag(s),
                            ow,
                            fault.replace(' ', "_")
                        );
                        let extra = format!(
                            "{}, \"value\": {}, \"fault\": {}, \"interpolator\": \"lanczos3\", \
                             \"resolved\": {}, \"fault_note\": {}",
                            proc_json(&proc),
                            quote(v),
                            quote(fault),
                            interp_resolved(ext),
                            quote(if fault == "none" {
                                "no fault: this is the oracle for the value at this scale"
                            } else {
                                "a plan-allocation failure cannot be injected without replacing the \
                                 allocator, so this row records the same geometry without the fault \
                                 and the fault itself is reported as not captured"
                            })
                        );
                        let f = Fix {
                            module: "finalscale".into(),
                            version: ver,
                            image: "synthetic".into(),
                            case: case.clone(),
                            tap: "process() on a padded buffer".into(),
                            note: c.note.clone(),
                            extra,
                        };
                        write_fix(dir, &f, &[("in.f32", bytes_of(&input)), ("out.f32", bytes_of(&out)), ("mask_out.f32", bytes_of(&mask))]);
                        rows.push(format!("{{\"value\": {}, \"fault\": {}, \"case\": {}}}", quote(v), quote(fault), quote(&case)));
                        n += 1;
                    }
                    Err(e) => rows.push(format!(
                        "{{\"value\": {}, \"scale\": {}, \"fault\": {}, \"not_captured\": {}}}",
                        quote(v),
                        fbits(s),
                        quote(fault),
                        quote(&e)
                    )),
                }
            }
        }
    }
    let _ = conf_set_str(ext, "plugins/lighttable/export/pixel_interpolator", &orig.0);
    let extra = table_json("\"detail\": \"the census of each output class is the measurement; a special value is never folded into a finite tolerance.\"", &rows);
    let f = Fix {
        module: "finalscale".into(),
        version: ver,
        image: "synthetic".into(),
        case: format!("{}_summary", c.name),
        tap: "special-value summary".into(),
        note: c.note.clone(),
        extra,
    };
    write_fix(dir, &f, &[]);
    Ok(n)
}

// ---------------- driver ----------------
fn modules_from(args: &[String], only_case: &Option<String>) -> Vec<String> {
    let skip: Vec<&str> = vec![only_case.as_deref().unwrap_or(""), "cpu", "opencl"];
    let picked: Vec<String> = args
        .iter()
        .skip(1)
        .filter(|a| !a.starts_with("--") && !skip.contains(&a.as_str()))
        .cloned()
        .collect();
    if picked.is_empty() {
        MODULES.iter().map(|s| s.to_string()).collect()
    } else {
        picked
    }
}

fn init_lib(tool: &PathBuf, ext: &Ext, opencl: bool) {
    let d = cs(r"C:\Dev\LUMINEXIS\spikes\s4_dt_build\install\share\darktable");
    let c = cs(&tool.join("dtcfg").display().to_string());
    let k = cs(&tool.join("dtcache").display().to_string());
    let rc = unsafe {
        (ext.init_ex)(d.as_ptr() as *const u8, c.as_ptr() as *const u8, k.as_ptr() as *const u8, opencl as i32)
    };
    assert_eq!(rc, 0, "dtb_init_ex: {}", last_error(ext));
}

/// The reference images, hashed before and after every run. The Z 6 II NEF is the
/// corpus original (never written); the Leica DNG is copied to the work directory
/// as the synthetic host, as P4-15 and P4-22 did.
fn check_originals(work: &PathBuf) -> (String, String) {
    let z = fs::read(Z62).unwrap_or_default();
    let hz = if z.is_empty() { String::new() } else { sha256_bytes(&z) };
    if !hz.is_empty() && !hz.starts_with(Z62_SHA256) {
        panic!("the Z 6 II fixture is not the P4-15 input: {hz}");
    }
    let l = fs::read(LEICA).unwrap_or_default();
    let hl = if l.is_empty() { String::new() } else { sha256_bytes(&l) };
    let host = work.join("p434_host.dng");
    if !l.is_empty() {
        let _ = fs::remove_file(format!("{}.xmp", host.display()));
        fs::write(&host, &l).unwrap();
    }
    (hz, hl)
}

fn drive(modules: &[String], only_case: Option<String>, backend: &str, tool: &PathBuf, work: &PathBuf) {
    let exe = std::env::current_exe().unwrap();
    let opencl = backend == "opencl";
    let mut report = String::new();
    let mut status = String::new();
    let deadline_s = if opencl { 900 } else { 600 };
    let _ = writeln!(
        report,
        "mode {}  every case in its own process, {}s deadline each",
        backend, deadline_s
    );
    for m in modules {
        let plan = load_plan(m);
        let dir = dir_of(m);
        let mut ok = 0usize;
        let mut captured_bytes = 0u64;
        for c in &plan {
            if let Some(n) = &only_case {
                if &c.name != n {
                    continue;
                }
            }
            // the plan asks for an OpenCL half through the `backends` parameter of
            // the tiling case (a plain array, not a `$backends` directive), so this
            // is the test for "does this case have a device half"
            let wants_backends = c
                .get("backends")
                .map(|v| v.as_arr().iter().any(|x| x.as_str().contains("OpenCL")))
                .unwrap_or(false);
            // flip's tiling case names its backends through `$backends`-style params;
            // the finalscale cases name them through the same plain array
            if opencl && !wants_backends {
                continue;
            }
            // this case's own files only, so "captured" means written by this run
            let own = |n: &str| -> bool {
                let Some(rest) = n.strip_prefix(c.name.as_str()) else { return false };
                if !(rest.starts_with('.') || rest.starts_with('_') || rest.starts_with('-')) {
                    return false;
                }
                if opencl { n.contains("__opencl") } else { !n.contains("__opencl") }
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
                .stdout(std::process::Stdio::from(
                    fs::File::create(work.join(format!("p434_{m}_{}.log", c.name))).unwrap(),
                ))
                .stderr(std::process::Stdio::from(
                    fs::File::create(work.join(format!("p434_{m}_{}.err", c.name))).unwrap(),
                ))
                .spawn();
            let mut child = match child {
                Ok(c) => c,
                Err(e) => {
                    let _ = writeln!(report, "notcaptured {m}/{}: spawn {e}", c.name);
                    continue;
                }
            };
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(deadline_s);
            let outcome = loop {
                match child.try_wait() {
                    Ok(Some(st)) => break Some(st),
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
            let wrote: Vec<String> = fs::read_dir(&dir)
                .map(|rd| {
                    rd.filter_map(|e| e.ok())
                        .map(|e| e.file_name().to_string_lossy().to_string())
                        .filter(|n| {
                            let own_case = n
                                .strip_prefix(c.name.as_str())
                                .map(|r| r.starts_with('.') || r.starts_with('_') || r.starts_with('-'))
                                .unwrap_or(false);
                            own_case && n.ends_with(".json") && n.contains("__opencl") == opencl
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
            if !status.lines().any(|l| l == &line) {
                status.push_str(&line);
                status.push('\n');
            }
            if !wrote.is_empty() {
                ok += 1;
                for n in &wrote {
                    if let Ok(md) = fs::metadata(dir.join(n)) {
                        captured_bytes += md.len();
                    }
                }
            } else {
                let why = if outcome.as_ref().map(|s| s.code() == Some(0)).unwrap_or(false) {
                    let log = fs::read_to_string(work.join(format!("p434_{m}_{}.log", c.name)))
                        .unwrap_or_default();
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
        let _ = writeln!(
            report,
            "counts {m} planned {} captured {ok} files {captured_bytes} B",
            plan.len()
        );
    }
    fs::write(work.join("p434_isolated_status.txt"), &status).unwrap();
    fs::write(work.join(format!("p434_{backend}_{}.txt", modules.join("_"))), &report).unwrap();
    print!("{report}");
    let _ = tool;
}

/// End the process with `code`, flushing first. darktable's exit path (and, for an
/// OpenCL capture, the graphics library's) can take a long time to tear down, so a
/// completed run must not be left to the runtime's own atexit handling. Callers
/// that printed a report have already written it to its file.
fn finish(code: i32) -> ! {
    use std::io::Write;
    std::io::stdout().flush().ok();
    std::io::stderr().flush().ok();
    std::process::exit(code)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mode = args.first().cloned().unwrap_or_else(|| "capture".into());
    let only_case = args.iter().position(|a| a == "--case").map(|i| args[i + 1].clone());
    let backend = args
        .iter()
        .position(|a| a == "--backend")
        .map(|i| args[i + 1].clone())
        .unwrap_or_else(|| "cpu".into());
    let modules = modules_from(&args, &only_case);
    let root = PathBuf::from(ROOT);
    let tool = root.join("tools/module_oracle");
    let work = tool.join("work");
    fs::create_dir_all(&work).unwrap();

    // `clean` and `parsecheck` touch no darktable state, so they never load the
    // bridge: the library installs process-wide handlers whose teardown is what
    // makes an exit drag.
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
        finish(0);
    }

    if mode == "parsecheck" {
        // the internal parser against a file, so a document that standard tooling
        // accepts but this reader mishandles is diagnosable in isolation
        let Some(path) = only_case.clone() else {
            eprintln!("parsecheck needs a path after --case");
            std::process::exit(2);
        };
        let txt = match fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("[p434] {path}: {e}");
                std::process::exit(2);
            }
        };
        eprintln!("[p434] {path}: {} bytes", txt.len());
        let t0 = std::time::Instant::now();
        let j = parse_json(&txt);
        eprintln!("[p434] parsed in {:?}", t0.elapsed());
        if let J::Obj(kv) = &j {
            for (k, v) in kv {
                // the shape of each top-level field, never its debug rendering: a
                // `{:?}` of a probe array would build a string larger than memory
                let n = match v {
                    J::Arr(a) => format!("array of {} values", a.len()),
                    J::Obj(o) => format!("object with {} keys", o.len()),
                    J::Str(s) => format!("string of {} bytes", s.len()),
                    J::Num(x) => format!("number {x}"),
                    J::Bool(b) => format!("bool {b}"),
                    J::Null => "null".into(),
                };
                eprintln!("[p434]   {k}: {n}");
            }
        }
        finish(0);
    }

    // the DLL's dependencies come first on PATH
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

    if mode == "fields" {
        init_lib(&tool, &ext, false);
        let mut buf = vec![0u8; 65536];
        for m in &modules {
            let cm = cs(m);
            let rc = unsafe { (ext.fields)(cm.as_ptr() as *const u8, buf.as_mut_ptr(), buf.len()) };
            println!("== {m} ({} bytes, v{}) ==", module_params_size(&ext, m), module_version(&ext, m));
            if rc < 0 {
                println!("  {}", last_error(&ext));
                continue;
            }
            print!("{}", String::from_utf8_lossy(&buf));
        }
        finish(0);
    }

    if mode == "interpolator" {
        init_lib(&tool, &ext, false);
        println!("{}", interp_resolved(&ext));
        finish(0);
    }

    // capture and opencl are drivers: one child process per case
    if mode == "capture" || mode == "opencl" {
        let (hz0, hl0) = check_originals(&work);
        println!("hash before nikon_z6_2 {hz0}");
        println!("hash before leica_m10 {hl0}");
        drive(&modules, only_case, if mode == "opencl" { "opencl" } else { "cpu" }, &tool, &work);
        let (hz1, hl1) = check_originals(&work);
        println!("hash after  nikon_z6_2 {hz1}");
        println!("hash after  leica_m10 {hl1}");
        println!(
            "originals unchanged: {}",
            hz0 == hz1 && hl0 == hl1
        );
        if hz0 != hz1 || hl0 != hl1 {
            panic!("an original RAW changed");
        }
        return;
    }

    // every remaining mode is a single-case capture or a re-capture pass
    init_lib(&tool, &ext, backend == "opencl");

    if mode == "validate" {
        let mut report = String::new();
        let mut problems = 0usize;
        for m in &modules {
            let dir = dir_of(m);
            let plan = load_plan(m);
            let ver = module_version(&ext, m);
            let psize = module_params_size(&ext, m);
            let mut files: Vec<PathBuf> = fs::read_dir(&dir)
                .map(|d| d.filter_map(|e| e.ok()).map(|e| e.path()).collect())
                .unwrap_or_default();
            files.sort();
            let mut checked = 0usize;
            let mut bad = 0usize;
            for f in files.iter().filter(|p| p.to_string_lossy().ends_with(".json")) {
                let stem = f.file_stem().unwrap().to_string_lossy().to_string();
                if std::env::var_os("P434_TRACE").is_some() {
                    eprintln!("[p434] validate {m}/{stem}");
                }
                let txt = fs::read_to_string(f).unwrap_or_default();
                let j = match std::panic::catch_unwind(|| parse_json(&txt)) {
                    Ok(j) => j,
                    Err(_) => {
                        let _ = writeln!(report, "invalid {m}/{stem}: JSON does not parse");
                        bad += 1;
                        continue;
                    }
                };
                if std::env::var_os("P434_TRACE").is_some() {
                    eprintln!("[p434] parsed {m}/{stem}");
                }
                checked += 1;
                // a duplicate key inside one object is legal JSON but a standard
                // parser keeps only the last one, which would silently hide a field,
                // so each object's key set is checked on its own
                for dup in duplicate_keys(&txt) {
                    let _ = writeln!(
                        report,
                        "invalid {m}/{stem}: duplicate key {dup:?} in one object (a standard parser keeps only the last)"
                    );
                    bad += 1;
                }
                // the header
                match j.get("module_version").map(|v| v.as_i64() as u32) {
                    Some(v) if v == ver => {}
                    other => {
                        let _ = writeln!(report, "invalid {m}/{stem}: module_version {other:?} != {ver}");
                        bad += 1;
                    }
                }
                if j.get("case").map(|v| v.as_str()).as_deref() != Some(stem.as_str()) {
                    // not a problem: the stem is sanitised for the filesystem while
                    // `case` keeps the plan's own spelling
                }
                // every buffer must match the geometry its own descriptor records
                for (sfx, key) in [("in.f32", "roi_in"), ("out.f32", "roi_out")] {
                    let p = dir.join(format!("{stem}.{sfx}"));
                    if !p.exists() {
                        continue;
                    }
                    let Some(roi) = j.get(key).or_else(|| j.get("process").and_then(|x| x.get(key)))
                    else {
                        continue;
                    };
                    let w = roi.get("w").map(|v| v.as_f64()).unwrap_or(0.0);
                    let h = roi.get("h").map(|v| v.as_f64()).unwrap_or(0.0);
                    // a placeholder roi (the bridge writes -12345 for an absent
                    // rectangle) is not a geometry claim, and a nonpositive or
                    // absurd extent cannot be a buffer size
                    if !(w.is_finite() && h.is_finite()) || w <= 0.0 || h <= 0.0 || w > 65536.0 || h > 65536.0
                    {
                        continue;
                    }
                    let (w, h) = (w as u64, h as u64);
                    let ch = if sfx == "out.f32" {
                        j.get("process")
                            .and_then(|x| x.get("out_channels"))
                            .map(|v| v.as_f64() as u64)
                            .unwrap_or(4)
                    } else {
                        j.get("process")
                            .and_then(|x| x.get("supplied_input_wh"))
                            .map(|_| 4)
                            .unwrap_or(4)
                    };
                    let want = w.saturating_mul(h).saturating_mul(ch.max(1)).saturating_mul(4);
                    if want > 1 << 31 {
                        // a descriptor that claims an implausible buffer is itself the
                        // problem, and must not be turned into an allocation
                        let _ = writeln!(
                            report,
                            "invalid {m}/{stem}.{sfx}: descriptor claims {w}x{h}x{ch} = {want} B"
                        );
                        bad += 1;
                        continue;
                    }
                    match fs::metadata(&p) {
                        Ok(md) if md.len() == want => {}
                        Ok(md) => {
                            let _ = writeln!(
                                report,
                                "invalid {m}/{stem}.{sfx}: {} bytes, its roi says {want}",
                                md.len()
                            );
                            bad += 1;
                        }
                        Err(_) => {
                            let _ = writeln!(report, "invalid {m}/{stem}.{sfx}: missing");
                            bad += 1;
                        }
                    }
                }
                // the committed piece, where the fixture carries one, must be the
                // module's own piece size
                if let Some(h) = j.get("commit_data_hex") {
                    let n = h.as_str().len() / 2;
                    if m == "gamma" || m == "colorout" {
                        // no piece data / a piece with pointer members: only the
                        // fact that the field exists is checked
                    } else if n != psize && n != 0 {
                        let _ = writeln!(
                            report,
                            "invalid {m}/{stem}: piece is {n} bytes, the module's params are {psize}"
                        );
                        bad += 1;
                    }
                }
            }
            // every planned case must have at least one fixture
            for c in &plan {
                let mut any = false;
                if let Ok(rd) = fs::read_dir(&dir) {
                    for e in rd.filter_map(|e| e.ok()) {
                        let n = e.file_name().to_string_lossy().to_string();
                        if n.starts_with(&c.name) && n.ends_with(".json") {
                            any = true;
                            break;
                        }
                    }
                }
                let nf = fs::read_dir(&dir)
                    .map(|rd| {
                        rd.filter_map(|e| e.ok())
                            .filter(|e| {
                                let n = e.file_name().to_string_lossy().to_string();
                                n.starts_with(&c.name) && n.ends_with(".json")
                            })
                            .count()
                    })
                    .unwrap_or(0);
                if !any {
                    let _ = writeln!(report, "missing {m}/{}: no fixture", c.name);
                    bad += 1;
                } else {
                    let _ = writeln!(report, "case {m}/{}: {nf} json fixtures", c.name);
                }
            }
            let _ = writeln!(report, "validate {m}: {checked} json checked, {bad} problems, module v{ver}, params {psize} B");
            problems += bad;
        }
        let _ = writeln!(report, "validate total: {problems} problems");
        fs::write(work.join(format!("p434_validate_{}.txt", modules.join("_"))), &report).unwrap();
        print!("{report}");
        if problems > 0 {
            std::process::exit(1);
        }
        return;
    }

    if mode == "det" || mode == "verify" {
        let (hz0, hl0) = check_originals(&work);
        let exe = std::env::current_exe().unwrap();
        let mut lines = String::new();
        let mut failed = 0usize;
        for m in &modules {
            let plan = load_plan(m);
            let cases: Vec<&Case> = if mode == "verify" {
                plan.iter().collect()
            } else {
                plan.iter().take(5).collect()
            };
            let mut tried = 0usize;
            for c in cases {
                if let Some(n) = &only_case {
                    if &c.name != n {
                        continue;
                    }
                }
                let mut runs: Vec<BTreeMap<String, Vec<u8>>> = vec![];
                for round in ["a", "b"] {
                    let scratch = work.join(format!("p434det_{round}")).join(m);
                    let _ = fs::remove_dir_all(&scratch);
                    fs::create_dir_all(&scratch).unwrap();
                    let st = std::process::Command::new(&exe)
                        .args(["one", m, "--case", &c.name])
                        .env("P434_OUT", work.join(format!("p434det_{round}")))
                        .stdout(std::process::Stdio::null())
                        .stderr(std::process::Stdio::null())
                        .status();
                    if !st.map(|s| s.success()).unwrap_or(false) {
                        break;
                    }
                    let files: BTreeMap<String, Vec<u8>> = fs::read_dir(&scratch)
                        .map(|rd| {
                            rd.filter_map(|e| e.ok())
                                .map(|e| {
                                    (
                                        e.file_name().to_string_lossy().to_string(),
                                        fs::read(e.path()).unwrap_or_default(),
                                    )
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    runs.push(files);
                }
                if runs.len() != 2 || runs[0].is_empty() {
                    lines.push_str(&format!("determinism {m} {}: no cold captures\n", c.name));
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
                let stored: Vec<String> = runs[0]
                    .keys()
                    .filter(|n| stored_dir.join(n.as_str()).exists())
                    .cloned()
                    .collect();
                let on_disk = stored
                    .iter()
                    .filter(|n| fs::read(stored_dir.join(n)).map(|d| d == runs[0][*n]).unwrap_or(false))
                    .count();
                lines.push_str(&format!(
                    "determinism {m} {}: two cold captures {} ({} files){}\n",
                    c.name,
                    if same {
                        "byte-identical".to_string()
                    } else {
                        format!("DIFFER in {}", differ.join(", "))
                    },
                    runs[0].len(),
                    if stored.is_empty() {
                        ", no stored fixture to compare".to_string()
                    } else {
                        format!(", {on_disk}/{} also equal the stored fixture", stored.len())
                    }
                ));
                if !same {
                    failed += 1;
                }
                if mode == "verify" && on_disk != stored.len() {
                    failed += 1;
                }
                tried += 1;
                let _ = fs::remove_dir_all(work.join("p434det_a"));
                let _ = fs::remove_dir_all(work.join("p434det_b"));
            }
            lines.push_str(&format!("determinism {m}: {tried} cases run twice\n"));
        }
        let (hz1, hl1) = check_originals(&work);
        lines.push_str(&format!(
            "originals unchanged: {}\nhash nikon_z6_2 before {hz0} after {hz1}\nhash leica_m10 before {hl0} after {hl1}\n",
            hz0 == hz1 && hl0 == hl1
        ));
        lines.push_str(&format!("{mode} total: {failed} FAILED\n"));
        fs::write(work.join(format!("p434_{mode}_{}.txt", modules.join("_"))), &lines).unwrap();
        print!("{lines}");
        if failed > 0 {
            std::process::exit(1);
        }
        return;
    }

    if mode != "one" {
        eprintln!("unknown mode {mode}");
        std::process::exit(2);
    }

    // `one`: the single-case process the driver spawns
    let m = modules.first().cloned().unwrap_or_else(|| "flip".into());
    let Some(case_name) = only_case else {
        eprintln!("one needs --case");
        std::process::exit(2);
    };
    let plan = load_plan(&m);
    let Some(c) = plan.iter().find(|x| x.name == case_name) else {
        println!("notcaptured {m}/{case_name}: no such plan case");
        return;
    };
    let dir = dir_of(&m);
    fs::create_dir_all(&dir).unwrap();
    let (hz0, hl0) = check_originals(&work);
    let host = work.join("p434_host.dng");
    // every module here is mid-pipe in an RGB or Lab pipe, so the other modules
    // are disabled and the develop is loaded on the synthetic host (flip's AUTO
    // commit and crop's repair read the image state the case sets explicitly)
    let cs_host = cs(&host.display().to_string());
    let id = unsafe { (ext.load)(cs_host.as_ptr() as *const u8) };
    if id <= 0 {
        println!("notcaptured {m}/{case_name}: load {}", last_error(&ext));
        return;
    }
    let cm = cs(&m);
    if unsafe { (ext.add)(id, cm.as_ptr() as *const u8) } != 0 {
        println!("notcaptured {m}/{case_name}: add {}", last_error(&ext));
        return;
    }
    // the gamma case that measures the display twin needs colorout's conversion
    // in the same develop, since it compares that module's output to gamma's bytes
    if m == "gamma" && case_name == "colorout-boundary-and-display-twin" {
        let cc = cs("colorout");
        if unsafe { (ext.add)(id, cc.as_ptr() as *const u8) } != 0 {
            println!("notcaptured {m}/{case_name}: add colorout {}", last_error(&ext));
            return;
        }
    }
    disable_siblings(&ext, id);
    let ver = module_version(&ext, &m);
    let res = capture_case(&ext, id, &m, c, &dir, ver, &backend);
    let (hz1, hl1) = check_originals(&work);
    if hz0 != hz1 || hl0 != hl1 {
        panic!("an original RAW changed");
    }
    match res {
        Ok(nf) => println!("{m} {case_name}: {nf} fixtures"),
        Err(e) => println!("notcaptured {m}/{case_name}: {e}"),
    }
    // An OpenCL capture leaves the device and the graphics library live; letting
    // the Rust runtime tear down statics afterwards trips an access violation
    // inside that library on exit (measured, 0xC0000005 in its loader), which would
    // turn a completed capture into a failed one. Exiting here keeps the process
    // outcome tied to the work it did.
    println!("{m} {case_name}: done");
    std::io::Write::flush(&mut std::io::stdout()).ok();
    std::process::exit(0);
}

/// These five sit at different pipe positions; a live sibling would change the
/// buffer their dossiers specify, so every other pixel-manipulating module is off.
fn disable_siblings(ext: &Ext, id: i32) {
    for s in [
        "exposure", "colorbalancergb", "sigmoid", "filmicrgb", "agx", "basecurve", "colorequal",
        "rgbcurve", "sharpen", "toneequal", "channelmixerrgb", "demosaic", "highlights",
        "rawprepare", "temperature", "colorin",
    ] {
        let cm = cs(s);
        unsafe { (ext.enable)(id, cm.as_ptr() as *const u8, 0) };
    }
}
