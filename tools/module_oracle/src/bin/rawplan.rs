//! P4-15: RAW-side oracle capture for rawprepare, temperature, highlights,
//! demosaic (RCD) and colorin.
//!
//! usage: rawplan <image|synthetic|reload|det|verify> [module ...] [--case NAME]
//!
//! Both paths run darktable's own CPU code; the bridge is built with
//! --disable-opencl, so every fixture says "CPU only".
//!
//! **Image path.** darktable's mosaic clip&zoom cannot scale 1-channel RAW data:
//! a Fit-512 `pre:rawprepare` tap comes back all-zero (work/p415_probe.txt). So
//! every RAW-side tap is taken at native scale, i.e. the module really runs on the
//! full decoded frame:
//!
//!   decoded mipmap -> pre:rawprepare -> pre:temperature -> pre:highlights
//!                  -> pre:demosaic  -> pre:colorin    -> working Rec.2020
//!
//! The arithmetic is therefore never resampled or cropped for the capture; only
//! the bytes written to disk are a bounded centre window of that full-frame
//! result (`window` in the JSON, plus `full_frame_wh`). Neighbourhood modules get
//! their input window widened by `in_margin` pixels so a port has the context its
//! own border pass needs; `valid_interior` says how far inside the output window
//! the comparison is meaningful.
//!
//! **Synthetic path.** `dtb_process_direct_ex` presents a caller buffer with the
//! pipe's own descriptor (channels, datatype, CFA table, levels, WB, ROI), so
//! mosaic buffers reach `process()` exactly as in the real pipe.
#[path = "../sha.rs"]
mod sha;
use dt_bridge::Bridge;
use sha::sha256_bytes;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;

const ROOT: &str = r"C:\Dev\LUMINEXIS";
const CORPUS: &str = r"C:\Dev\LUMINEXIS\tools\decode_matrix\work\files";
/// stored window (native pixels) and the margin neighbourhood modules need
const WIN_W: i64 = 640;
const WIN_H: i64 = 480;
const IN_MARGIN: i64 = 16;
/// the downstream colour boundaries are stored at half the window size
const DOWN_DIV: i64 = 2;

const MODULES: [&str; 5] = ["rawprepare", "temperature", "highlights", "demosaic", "colorin"];

/// `plan det` cases per module, as P4-04 used.
const DET_PER_MODULE: usize = 5;

fn dir_of(m: &str) -> PathBuf {
    PathBuf::from(ROOT).join("ports/fixtures").join(m)
}

fn plan_file(m: &str) -> String {
    if m == "demosaic" { "demosaic-rcd".into() } else { m.into() }
}

/// how far inside the output window a port's own border pass can be expected to
/// agree, and whether the module needs the whole frame at all
fn module_border(m: &str) -> (i64, bool) {
    match m {
        "demosaic" => (10, false),
        "highlights" => (4, true),
        _ => (0, false),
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
    fn sweep(&self) -> Vec<J> {
        match self {
            J::Arr(a) if a.iter().all(|x| !matches!(x, J::Arr(_) | J::Obj(_))) => a.clone(),
            other => vec![other.clone()],
        }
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
                            b'b' => s.push('\u{8}'),
                            b'f' => s.push('\u{c}'),
                            b'u' => {
                                let h = std::str::from_utf8(&self.b[self.i + 1..self.i + 5]).unwrap();
                                let cp = u32::from_str_radix(h, 16).unwrap();
                                self.i += 4;
                                s.push(char::from_u32(cp).unwrap_or('?'));
                            }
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
                // the fixture JSON writes packed CFA/matrix words as bare hex
                // ("filters": 0x16161616), so the reader has to take them
                if self.b[self.i] == b'0'
                    && self.i + 1 < self.b.len()
                    && matches!(self.b[self.i + 1], b'x' | b'X')
                {
                    self.i += 2;
                    let hs = self.i;
                    while self.i < self.b.len() && self.b[self.i].is_ascii_hexdigit() {
                        self.i += 1;
                    }
                    let h = std::str::from_utf8(&self.b[hs..self.i]).unwrap_or("0");
                    return J::Num(u64::from_str_radix(h, 16).unwrap_or(0) as f64);
                }
                while self.i < self.b.len()
                    && matches!(self.b[self.i], b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9')
                {
                    self.i += 1;
                }
                let t = std::str::from_utf8(&self.b[start..self.i]).unwrap_or("");
                match t.parse() {
                    Ok(n) => J::Num(n),
                    // a bare word the fixtures use for a name; keep it a string
                    Err(_) => {
                        if t.is_empty() {
                            self.i += 1; // never spin on an unexpected byte
                        }
                        J::Str(t.to_string())
                    }
                }
            }
        }
    }
}

fn parse_json(s: &str) -> J {
    let mut p = P { b: s.as_bytes(), i: 0 };
    p.value()
}

// ---------------- bridge ----------------
#[repr(C)]
#[derive(Clone, Copy, Debug)]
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

#[repr(C)]
#[derive(Clone, Copy, Debug)]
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
            in_channels: 1,
            in_datatype: 0,
            filters: 0,
            xtrans: [0; 36],
            processed_maximum: [1.0; 4],
            temperature_coeffs: [1.0, 1.0, 1.0, 1.0],
            temperature_enabled: 0,
            raw_black_level: 0,
            raw_white_point: 65535,
            salt_slot: -1,
            in_cst: 0,
            pipe: 0,
            derive_roi: 0,
        }
    }
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryW(name: *const u16) -> *mut std::ffi::c_void;
    fn GetProcAddress(m: *mut std::ffi::c_void, n: *const u8) -> *mut std::ffi::c_void;
}

struct Ext {
    render_raw: unsafe extern "C" fn(i32, i32, i32, *const u8, *mut u8, usize, *mut Desc, *mut i32, *mut i32, *mut usize) -> i32,
    raw_mip: unsafe extern "C" fn(i32, *mut u8, usize, *mut Desc, *mut i32, *mut i32, *mut usize) -> i32,
    process_ex: unsafe extern "C" fn(i32, *const u8, *const u8, *const DirectIn, *mut u8, usize, *mut Desc, *mut Desc, *mut i32) -> i32,
    commit_ex: unsafe extern "C" fn(i32, *const u8, *mut u8, i32, *mut f32, *const DirectIn) -> i32,
    info: unsafe extern "C" fn(*const u8, *mut f32) -> i32,
    add: unsafe extern "C" fn(i32, *const u8) -> i32,
    bias: unsafe extern "C" fn(i32, f32, f32) -> i32,
    last: unsafe extern "C" fn() -> *const u8,
    set_param_str: unsafe extern "C" fn(i32, *const u8, *const u8, *const u8) -> i32,
    image_info: unsafe extern "C" fn(i32, *mut f32, i32) -> i32,
    reload: unsafe extern "C" fn(i32, *const u8, *mut u8, i32, *mut f64, i32, *mut f32) -> i32,
    lab_to_working: unsafe extern "C" fn(i32, *const f32, *mut f32, i32, i32, i32) -> i32,
    set_gainmaps: unsafe extern "C" fn(i32, i32, i32, i32, i32, i32, f64, f64, f64, f64, *const f32, i32) -> i32,
    set_filters: unsafe extern "C" fn(i32, u32, *const u8) -> i32,
    set_wb: unsafe extern "C" fn(i32, f64, f64, f64, f64) -> i32,
    set_camera: unsafe extern "C" fn(i32, *const u8, *const u8) -> i32,
    set_cam_matrix: unsafe extern "C" fn(i32, *const f32, i32, *const f32, i32) -> i32,
    set_iso: unsafe extern "C" fn(i32, f32) -> i32,
    chroma: unsafe extern "C" fn(i32, *mut f64, i32) -> i32,
    set_late: unsafe extern "C" fn(i32, i32, *const f64, *const f64) -> i32,
    write_icc: unsafe extern "C" fn(*const u8, *const u8, *mut i32, *mut i32) -> i32,
    profile_available: unsafe extern "C" fn(*const u8) -> i32,
}

fn load_ext(m: *mut std::ffi::c_void) -> Ext {
    let sym = |n: &str| unsafe {
        let c = std::ffi::CString::new(n).unwrap();
        let p = GetProcAddress(m, c.as_ptr() as *const u8);
        assert!(!p.is_null(), "missing export {n}");
        p
    };
    unsafe {
        Ext {
            render_raw: std::mem::transmute(sym("dtb_render_raw")),
            raw_mip: std::mem::transmute(sym("dtb_raw_mipmap")),
            process_ex: std::mem::transmute(sym("dtb_process_direct_ex")),
            commit_ex: std::mem::transmute(sym("dtb_commit_dump_ex")),
            info: std::mem::transmute(sym("dtb_module_info")),
            add: std::mem::transmute(sym("dtb_add_module")),
            bias: std::mem::transmute(sym("dtb_set_exif_bias")),
            last: std::mem::transmute(sym("dtb_last_error")),
            set_param_str: std::mem::transmute(sym("dtb_set_param_str")),
            image_info: std::mem::transmute(sym("dtb_image_raw_info")),
            reload: std::mem::transmute(sym("dtb_reload_defaults")),
            lab_to_working: std::mem::transmute(sym("dtb_lab_to_working")),
            set_gainmaps: std::mem::transmute(sym("dtb_set_gainmaps")),
            set_filters: std::mem::transmute(sym("dtb_set_filters")),
            set_wb: std::mem::transmute(sym("dtb_set_wb")),
            set_camera: std::mem::transmute(sym("dtb_set_camera")),
            set_cam_matrix: std::mem::transmute(sym("dtb_set_cam_matrix")),
            set_iso: std::mem::transmute(sym("dtb_set_iso")),
            chroma: std::mem::transmute(sym("dtb_chroma")),
            set_late: std::mem::transmute(sym("dtb_set_late")),
            write_icc: std::mem::transmute(sym("dtb_write_matrixless_icc")),
            profile_available: std::mem::transmute(sym("dtb_profile_available")),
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
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// The plan's positive gain-map set: the case's own, or — for the two cases that
/// say "from the positive gain-map case" / "use the positive map" — the exact spec
/// `gainmap-boundary` declares. Never an invented map.
fn gainmap_spec(c: &Case) -> Option<J> {
    if let Some(s) = c.get("synthetic_gainmaps") {
        return Some(s.clone());
    }
    if c.get("mutations").is_none() && c.name != "fractional-crop-phase-and-map-id" {
        return None;
    }
    load_plan("rawprepare")
        .iter()
        .find(|p| p.name == "gainmap-boundary")
        .and_then(|p| p.get("synthetic_gainmaps").cloned())
}

/// The bridge's rejected-gain-map variant codes: one altered field per image,
/// starting from the positive set (dtbridge.c dtb_set_gainmaps).
fn gainmap_variant_code(name: &str) -> Option<i32> {
    Some(match name {
        "missing fourth map" => 1,
        "wrong pitch" => 2,
        "wrong right edge" => 3,
        "different spacing" => 4,
        "1x1 grid" => 5,
        "duplicate phase" => 6,
        _ => return None,
    })
}

fn slug(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'a'..='z' | 'A'..='Z' | '0'..='9' => c,
            '.' => 'p',
            '-' => 'm',
            _ => '_',
        })
        .collect()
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
    fn camera(&self) -> Option<String> {
        self.get("camera").map(|v| v.as_str())
    }
}

fn load_plan(m: &str) -> Vec<Case> {
    let p = PathBuf::from(ROOT).join(format!("docs/ports/{}-fixtures.json", plan_file(m)));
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

// ---------------- corpus ----------------
struct Img {
    name: String,
    path: PathBuf,
}

fn corpus_images() -> Vec<Img> {
    // the manifest lives with the corpus stubs; the readable copies live in CORPUS
    let man = fs::read_to_string(r"C:\Dev\LUMINEXIS_data\corpus\nikon\manifest.json")
        .or_else(|_| fs::read_to_string(format!(r"{CORPUS}\manifest.json")))
        .unwrap_or_default();
    let mut out = vec![];
    if let Ok(j) = std::panic::catch_unwind(|| parse_json(&man)) {
        for e in j.as_arr() {
            let file = e.get("file").unwrap().as_str();
            let camera = e.get("camera").unwrap().as_str();
            let name = match camera.as_str() {
                "Nikon Z 6_2" => "nikon_z6_2".to_string(),
                c => c.to_lowercase().replace([' ', '-', '/', '.'], "_"),
            };
            out.push(Img { name, path: PathBuf::from(CORPUS).join(&file) });
        }
    }
    for (name, file) in [("leica_m10", "leica_m10.dng"), ("canon_r6", "canon_r6.cr3")] {
        out.push(Img { name: name.into(), path: PathBuf::from(CORPUS).join(file) });
    }
    out
}

/// The corpus image key for each camera label the plans use, so a multi-image
/// case can relabel itself into the single-image form the capture path takes.
const IMAGE_TO_CAMERA: [(&str, &str); 10] = [
    ("nikon_d750", "Nikon D750"),
    ("nikon_d780", "Nikon D780"),
    ("nikon_d850", "Nikon D850"),
    ("nikon_z_5", "Nikon Z 5"),
    ("nikon_z6_2", "Nikon Z 6II"),
    ("nikon_z_f", "Nikon Z f"),
    ("nikon_z_8", "Nikon Z 8 HE"),
    ("nikon_z_9", "Nikon Z 9"),
    ("leica_m10", "Leica M10 DNG"),
    ("canon_r6", "Canon CR3"),
];

/// Every corpus image a plan case may name. "Nikon corpus files" is the plan's
/// way of saying "each verified corpus NEF", so it expands rather than failing.
fn camera_images(cam: &str) -> Option<Vec<&'static str>> {
    if cam == "Nikon corpus files" || cam == "Nikon corpus" {
        return Some(vec![
            "nikon_d750", "nikon_d780", "nikon_d850", "nikon_z_5", "nikon_z6_2", "nikon_z_f",
        ]);
    }
    camera_to_image(cam).map(|one| vec![one])
}

fn camera_to_image(cam: &str) -> Option<&'static str> {
    Some(match cam {
        "Nikon D750" => "nikon_d750",
        "Nikon D780" => "nikon_d780",
        "Nikon D850" => "nikon_d850",
        "Nikon Z 5" => "nikon_z_5",
        "Nikon Z 6II" => "nikon_z6_2",
        "Nikon Z f" => "nikon_z_f",
        // the raw-side plans spell these two without the Nikon spacing
        "Nikon Z 8 HE" | "Nikon Z8 HE" | "Nikon Z 8" | "Nikon Z8" => "nikon_z_8",
        "Nikon Z 9" | "Nikon Z9" => "nikon_z_9",
        "Leica M10 DNG" | "Leica DNG" => "leica_m10",
        "Canon CR3" | "Canon R6 CR3" => "canon_r6",
        _ => return None,
    })
}

// ---------------- params ----------------
/// Introspection fields an image case may set, per module. Everything else in the
/// plan is a capture directive (camera, taps, sweeps, recipes).
fn scalar_fields(m: &str) -> &'static [&'static str] {
    match m {
        "rawprepare" => &["left", "top", "right", "bottom", "raw_white_point", "flat_field"],
        "temperature" => &["red", "green", "blue", "various", "preset"],
        "highlights" => &[
            "mode", "clip", "strength", "noise_level", "iterations", "scales", "candidating",
            "combine", "recovery", "solid_color",
        ],
        "demosaic" => &[
            "demosaicing_method", "green_eq", "median_thrs", "color_smoothing", "lmmse_refine",
            "dual_thrs", "cs_radius", "cs_thrs", "cs_boost", "cs_iter", "cs_center", "cs_enabled",
        ],
        "colorin" => &["type", "type_work", "intent", "normalize", "blue_mapping"],
        _ => &[],
    }
}

/// Turn a case's plan params into introspection (field, value) pairs.
fn case_fields(m: &str, c: &Case) -> Result<Vec<(String, f64)>, String> {
    let allow = scalar_fields(m);
    let mut out = vec![];
    for (k, v) in &c.params {
        if k.starts_with('$') {
            continue;
        }
        // crop and the level fields belong to rawprepare's *input* descriptor; the
        // synthetic path applies them there, never to the module under test
        if matches!(k.as_str(), "crop" | "raw_black_level_separate" | "raw_black_level_separate_min" | "raw_black_level_separate_max" | "raw_white_point" | "raw_white_point_min" | "raw_white_point_max") {
            continue;
        }
        // string-valued directives (preset names, profile choices) are handled by
        // case_state(), never cast to a number
        if !matches!(v, J::Num(_) | J::Bool(_)) {
            continue;
        }
        if allow.contains(&k.as_str()) {
            out.push((k.clone(), v.as_f64()));
        }
    }
    Ok(out)
}

/// Fields an image case sets on the module under test. Crop and level directives
/// belong to rawprepare only (it is the module that owns them in the pipe).
fn image_fields(m: &str, c: &Case) -> Result<Vec<(String, f64)>, String> {
    let mut out = case_fields(m, c)?;
    let owns_crop = m == "rawprepare";
    for (k, v) in &c.params {
        if k.starts_with('$') {
            continue;
        }
        if owns_crop {
            match (k.as_str(), v) {
                ("crop", J::Arr(a)) if a.len() == 4 => {
                    for (n, x) in ["left", "top", "right", "bottom"].iter().zip(a) {
                        out.push((n.to_string(), x.as_f64()));
                    }
                }
                ("crop", _) => {}
                ("raw_black_level_separate", J::Arr(a)) if a.len() == 4 => {
                    for (i, x) in a.iter().enumerate() {
                        out.push((format!("raw_black_level_separate[{i}]"), x.as_f64()));
                    }
                }
                ("raw_black_level_separate_min", J::Arr(a)) if a.len() == 4 => {
                    for (i, x) in a.iter().enumerate() {
                        out.push((format!("raw_black_level_separate[{i}]"), x.as_f64()));
                    }
                }
                ("raw_white_point", J::Num(n)) => out.push(("raw_white_point".into(), *n)),
                ("raw_white_point_min", J::Num(n)) => out.push(("raw_white_point".into(), *n)),
                _ => {}
            }
        }
    }
    // level fields in a demosaic/temperature case are still the input descriptor's,
    // so the image path records them without touching those modules
    Ok(out)
}

fn apply_fields(br: &Bridge, id: i32, m: &str, set: &[(String, f64)]) -> Result<(), String> {    for (k, v) in set {
        br.set_param(id, m, k, *v).map_err(|e| format!("{m}.{k}: {e}"))?;
    }
    Ok(())
}

fn readback(br: &Bridge, id: i32, m: &str, set: &[(String, f64)]) -> (String, Vec<String>) {
    let mut s = String::from("{");
    let mut bad = vec![];
    for (i, (k, v)) in set.iter().enumerate() {
        if i > 0 {
            s.push_str(", ");
        }
        match br.get_param(id, m, k) {
            Ok(g) => {
                let _ = write!(s, "\"{k}\": {}", g as f32);
                if (g as f32 - *v as f32).abs() > 1e-6 * (v.abs() as f32).max(1.0) {
                    bad.push(format!("{m}.{k} requested {v} committed {g}"));
                }
            }
            Err(e) => bad.push(format!("{m}.{k}: {e}")),
        }
    }
    s.push('}');
    (s, bad)
}

// ---------------- descriptors ----------------
fn desc_json(d: &Desc) -> String {
    let mut s = String::new();
    let _ = write!(
        s,
        "\"channels\": {}, \"width\": {}, \"height\": {}, \"datatype\": \"{}\", \"colorspace\": \"{}\", \"filters\": {:#010x}, \
         \"processed_maximum\": [{}, {}, {}, {}], \"temperature_coeffs\": [{}, {}, {}, {}], \
         \"temperature_enabled\": {}, \"raw_black_level\": {}, \"raw_white_point\": {}, \
         \"gain_maps\": {}, \"xtrans\": [",
        d.channels,
        d.width,
        d.height,
        if d.datatype == 1 { "uint16" } else { "float" },
        match d.cst {
            0 => "RAW",
            1 => "Lab",
            2 => "RGB",
            _ => "?",
        },
        d.filters,
        fbits(d.processed_maximum[0]),
        fbits(d.processed_maximum[1]),
        fbits(d.processed_maximum[2]),
        fbits(d.processed_maximum[3]),
        fbits(d.temperature_coeffs[0]),
        fbits(d.temperature_coeffs[1]),
        fbits(d.temperature_coeffs[2]),
        fbits(d.temperature_coeffs[3]),
        d.temperature_enabled,
        d.raw_black_level,
        d.raw_white_point,
        d.gain_maps
    );
    for (i, v) in d.xtrans.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        let _ = write!(s, "{v}");
    }
    s.push(']');
    s
}

fn cfa_json(d: &Desc) -> String {
    let names = ["R", "G", "B", "G"];
    if d.filters == 9 {
        let mut rows = vec![];
        for j in 0..6 {
            let mut r = String::new();
            for i in 0..6 {
                r.push_str(names[d.xtrans[j * 6 + i] as usize % 4]);
            }
            rows.push(r);
        }
        format!(
            "\"cfa\": \"X-Trans 6x6\", \"cfa_phase\": \"shifted 6x6 table published by rawprepare\", \"xtrans_rows\": [{}]",
            rows.iter().map(|r| quote(r)).collect::<Vec<_>>().join(", ")
        )
    } else if d.filters != 0 {
        let pat: Vec<&str> = (0..4).map(|k| names[((d.filters >> (k * 2)) & 3) as usize]).collect();
        format!("\"cfa\": \"Bayer\", \"cfa_phase\": \"{}\"", pat.concat())
    } else {
        "\"cfa\": \"none (filterless)\", \"cfa_phase\": \"none\"".into()
    }
}

fn bayer_filters(pat: &str) -> Option<u32> {
    let code = |c: char| match c {
        'R' => 0u32,
        'B' => 2,
        'G' => 1,
        _ => 3,
    };
    if pat.len() != 4 {
        return None;
    }
    let v: Vec<u32> = pat.chars().map(code).collect();
    let mut f = 0u32;
    for (i, c) in v.iter().enumerate() {
        let g = if *c == 1 { if i == 1 { 1 } else { 3 } } else { *c };
        f |= g << (i * 2);
    }
    Some(f)
}

fn xtrans_table() -> [u8; 36] {
    let rows = ["GGRGGB", "GGBGGR", "BRGRBG", "GGBGGR", "GGRGGB", "RBGBRG"];
    let mut t = [0u8; 36];
    for (j, r) in rows.iter().enumerate() {
        for (i, c) in r.chars().enumerate() {
            t[j * 6 + i] = match c {
                'R' => 0,
                'B' => 2,
                _ => 1,
            };
        }
    }
    t
}

fn cfa_name(name: &str) -> Option<(u32, [u8; 36])> {
    if name.starts_with("X-Trans") || name == "X-Trans 6x6" {
        return Some((9, xtrans_table()));
    }
    bayer_filters(name).map(|f| (f, [0u8; 36]))
}

fn cfa_colour(filters: u32, xt: &[u8; 36], x: i64, y: i64) -> usize {
    if filters == 9 {
        xt[((y.rem_euclid(6)) * 6 + x.rem_euclid(6)) as usize] as usize
    } else {
        ((filters >> ((((y & 1) * 2 + (x & 1)) * 2) as u32)) & 3) as usize
    }
}

fn cfa_site(filters: u32, x: i64, y: i64) -> usize {
    if filters == 9 {
        ((y.rem_euclid(6)) * 6 + x.rem_euclid(6)) as usize
    } else {
        ((y & 1) * 2 + (x & 1)) as usize
    }
}

// ---------------- buffer windows ----------------
/// bytes per pixel of a pipe buffer with this descriptor
fn bpp(d: &Desc) -> usize {
    d.channels.max(1) as usize * if d.datatype == 1 { 2 } else { 4 }
}

/// Copy a window out of a full-frame pipe buffer. `x0`/`y0` may be negative when
/// the caller asked for margin beyond the frame; the missing part is zero-filled.
fn window_of(buf: &[u8], d: &Desc, x0: i64, y0: i64, w: i64, h: i64) -> Vec<u8> {
    let bp = bpp(d);
    let fw = d.width as i64;
    let fh = d.height as i64;
    let row = w as usize * bp;
    let mut out = vec![0u8; row * h as usize];
    for j in 0..h {
        let sy = y0 + j;
        if sy < 0 || sy >= fh {
            continue;
        }
        for i in 0..w {
            let sx = x0 + i;
            if sx < 0 || sx >= fw {
                continue;
            }
            let s = ((sy * fw + sx) as usize) * bp;
            let t = (j as usize) * row + (i as usize) * bp;
            out[t..t + bp].copy_from_slice(&buf[s..s + bp]);
        }
    }
    out
}

fn crop_note(x0: i64, y0: i64, w: i64, h: i64, d: &Desc) -> String {
    format!(
        "\"window\": {{\"x\": {x0}, \"y\": {y0}, \"w\": {w}, \"h\": {h}}}, \"full_frame_wh\": [{}, {}]",
        d.width, d.height
    )
}

// ---------------- fixture writer ----------------
struct Fix {
    module: String,
    version: u32,
    image: String,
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
    for (suffix, data) in files {
        fs::write(dir.join(format!("{}.{}", f.case, suffix)), data).unwrap();
    }
    let json = format!(
        "{{\"module\": \"{}\", \"module_version\": {}, \"image\": \"{}\", \"case\": \"{}\", \
         \"fit\": 0, \"scale\": 1, \"backend\": \"CPU only (OpenCL disabled via --disable-opencl)\", \
         \"tap\": {}, \"note\": {}, {}, \"commit_data\": {}, \"commit_data_hex\": \"{}\", \
         \"params\": {}}}\n",
        f.module, f.version, f.image, f.case, quote(&f.tap), quote(&f.note), f.extra, f.commit, f.hex, f.params
    );
    fs::write(dir.join(format!("{}.json", f.case)), json).unwrap();
}

fn commit_dump(e: &Ext, id: i32, m: &str, cfg: &DirectIn) -> Option<(String, String, [f32; 8])> {
    let nbytes = data_bytes(m);
    let mut buf = vec![0u8; nbytes];
    let mut x = [0f32; 8];
    let cm = std::ffi::CString::new(m).unwrap();
    let rc = unsafe { (e.commit_ex)(id, cm.as_ptr() as *const u8, buf.as_mut_ptr(), buf.len() as i32, x.as_mut_ptr(), cfg) };
    if rc != 0 {
        return None;
    }
    let mut hex = String::new();
    let mut note = String::new();
    for (off, len) in hex_ranges(m) {
        let end = (off + len).min(buf.len());
        if off >= buf.len() {
            continue;
        }
        if !hex.is_empty() {
            hex.push('|');
        }
        hex.push_str(&buf[off..end].iter().map(|b| format!("{b:02x}")).collect::<String>());
        if m == "colorin" {
            note = "| separators divide the written regions: byte 0 (clear_input) then 786480..787748 (cmatrix/nmatrix/lmatrix, unbounded_coeffs, blue_mapping/nonlinearlut/type/type_work, both 512-byte filenames). The five lcms2 pointers at 8..48 and the three 65536-float LUTs between them are excluded: the pointers are heap addresses, so they differ between runs.".into();
        }
    }
    Some((hex, format!("{{\"bytes\": {nbytes}, \"hex_ranges\": \"{}{note}\"}}", hex_ranges(m).iter().map(|(o, l)| format!("{o}+{l}")).collect::<Vec<_>>().join(",")), x))
}

/// The part of `piece->data` that is worth hex-dumping, as (offset, length) pairs.
///
/// The bridge zeroes the buffer before commit_params (see zero_piece_data), so
/// every member commit_params does not write is deterministically zero rather
/// than leftover allocator state. Only genuinely varying pointers stay excluded:
///   * rawprepare's `gainmaps[4]` (rawprepare.c:81) point at the committed maps;
///   * colorin's five cmsHPROFILE/cmsHTRANSFORM pointers at 8..48
///     (colorin.c:100-104) are lcms2 handles.
/// The three 65536-float LUTs in colorin are skipped only for size (786432 B);
/// they are reproduced bit-for-bit by `out.f32` anyway.
fn hex_ranges(m: &str) -> Vec<(usize, usize)> {
    match m {
        // clear_input, then the whole tail after the LUTs: cmatrix/nmatrix/lmatrix,
        // unbounded_coeffs, blue_mapping/nonlinearlut/type/type_work, filenames
        "colorin" => vec![(0, 4), (786_480, 1_268)],
        // left/top/right/bottom, sub[4], div[4], raw black/white, apply_gainmaps
        "rawprepare" => vec![(0, 56)],
        // the four coeffs and the preset; nothing follows them
        "temperature" => vec![(0, 20)],
        // the params-shaped struct in full, including its two padding runs
        "demosaic" => vec![(0, 152)],
        _ => vec![(0, data_bytes(m))],
    }
}

/// A generous read size for the module's `piece->data`, in bytes: the x64 struct
/// sizes read off the source (rawprepare.c:65-82 is 88, temperature.c:101 is 20,
/// highlights.c:104-122 is 48, demosaic.c:245-260 is 152, colorin.c:97-116 is
/// 787748). Reading more would only copy whatever follows the allocation.
fn data_bytes(m: &str) -> usize {
    match m {
        "rawprepare" => 88,
        "temperature" => 20,
        "highlights" => 48,
        "demosaic" => 152,
        "colorin" => 787_748,
        _ => 128,
    }
}

// ---------------- tuning of the module under test, per case ----------------
/// Case-level tweaks that are not plain introspection fields.
fn case_state(br: &Bridge, ext: &Ext, id: i32, m: &str, c: &Case) -> Result<(), String> {
    match m {
        "temperature" => {
            if let Some(p) = c.get("preset") {
                let v = match p.as_str().as_str() {
                    "as-shot" => 0.0,
                    "spot" => 1.0,
                    "user" => 2.0,
                    "D65" => 3.0,
                    "D65-late" => 4.0,
                    other => return Err(format!("preset {other:?} needs picker/GUI state")),
                };
                br.set_param(id, "temperature", "preset", v).map_err(|e| e.to_string())?;
            }
            if let Some(J::Arr(a)) = c.get("coefficients") {
                for (k, v) in ["red", "green", "blue", "various"].iter().zip(a) {
                    br.set_param(id, "temperature", k, v.as_f64()).map_err(|e| e.to_string())?;
                }
            }
        }
        "rawprepare" => {
            if let Some(J::Arr(a)) = c.get("raw_black_level_separate") {
                for (i, v) in a.iter().enumerate() {
                    br.set_param(id, "rawprepare", &format!("raw_black_level_separate[{i}]"), v.as_f64())
                        .map_err(|e| e.to_string())?;
                }
            }
            if let Some(v) = c.get("raw_white_point") {
                br.set_param(id, "rawprepare", "raw_white_point", v.as_f64()).map_err(|e| e.to_string())?;
            }
            if let Some(v) = c.get("flat_field") {
                // the value list is a sweep; a single int is the concrete state
                if let J::Num(n) = v {
                    br.set_param(id, "rawprepare", "flat_field", *n).map_err(|e| e.to_string())?;
                }
            }
        }
        "colorin" => {
            let mut typed = false;
            if let Some(v) = c.get("type") {
                br.set_param(id, "colorin", "type", v.as_f64()).map_err(|e| e.to_string())?;
                typed = true;
            }
            if let Some(v) = c.get("type_work") {
                br.set_param(id, "colorin", "type_work", v.as_f64()).map_err(|e| e.to_string())?;
            }
            if let Some(v) = c.get("blue_mapping") {
                if let J::Bool(b) = v {
                    br.set_param(id, "colorin", "blue_mapping", *b as i32 as f64).map_err(|e| e.to_string())?;
                }
            }
            if let Some(v) = c.get("normalize") {
                if let J::Num(n) = v {
                    br.set_param(id, "colorin", "normalize", *n).map_err(|e| e.to_string())?;
                }
            }
            if let Some(v) = c.get("intent") {
                if let J::Num(n) = v {
                    br.set_param(id, "colorin", "intent", *n).map_err(|e| e.to_string())?;
                }
            }
            // profile selection by name
            if let Some(p) = c.get("input_profile").map(|v| v.as_str()) {
                let t = match p.as_str() {
                    "camera matrix" => Some(12.0),
                    "embedded matrix" => Some(10.0),
                    "standard matrix" => Some(11.0),
                    "synthetic valid matrix" | "synthetic valid linear matrix" => {
                        // the plan supplies the matrix itself: install it as the image's
                        // standard color matrix and select the STANDARD_MATRIX path
                        if let Some(J::Arr(rows)) = c.get("matrix") {
                            let mut a = [0f32; 12];
                            for (r, row) in rows.iter().enumerate() {
                                for (k, v) in row.as_arr().iter().enumerate() {
                                    if r < 4 && k < 3 {
                                        a[r * 3 + k] = v.as_f64() as f32;
                                    }
                                }
                            }
                            unsafe { (ext.set_cam_matrix)(id, a.as_ptr(), 12, std::ptr::null(), 0) };
                        }
                        Some(11.0)
                    }
                    "Lab" => Some(6.0),
                    "matrix profile" => Some(1.0),
                    _ => None,
                };
                if let Some(t) = t {
                    if !typed {
                        br.set_param(id, "colorin", "type", t).map_err(|e| e.to_string())?;
                    }
                } else {
                    return Err(format!("input profile {p:?} is not selectable by enum"));
                }
            }
            if let Some(p) = c.get("work_profile").map(|v| v.as_str()) {
                let t = match p.as_str() {
                    "linear Rec.2020" => 4.0,
                    other => return Err(format!("work profile {other:?} is not selectable")),
                };
                br.set_param(id, "colorin", "type_work", t).map_err(|e| e.to_string())?;
            }
            if let Some(f) = c.get("filename").map(|v| v.as_str()) {
                let field = std::ffi::CString::new("filename").unwrap();
                let val = std::ffi::CString::new(f).unwrap();
                let mm = std::ffi::CString::new("colorin").unwrap();
                let rc = unsafe { (ext.set_param_str)(id, mm.as_ptr() as *const u8, field.as_ptr() as *const u8, val.as_ptr() as *const u8) };
                if rc != 0 {
                    return Err(format!("cannot set colorin.filename: {}", last_error(ext)));
                }
                br.set_param(id, "colorin", "type", 0.0).map_err(|e| e.to_string())?;
            }
            if c.get("asset").is_some() {
                // the generated matrixless ICC, selected by filename
                if unsafe { (ext.profile_available)(std::ffi::CString::new("p407d-matrixless-rgb.icc").unwrap().as_ptr() as *const u8) } != 0 {
                    return Err("the generated ICC is not registered in this process (it lives in the config dir, which darktable scans at startup)".into());
                }
                let field = std::ffi::CString::new("filename").unwrap();
                let val = std::ffi::CString::new("p407d-matrixless-rgb.icc").unwrap();
                let mm = std::ffi::CString::new("colorin").unwrap();
                unsafe { (ext.set_param_str)(id, mm.as_ptr() as *const u8, field.as_ptr() as *const u8, val.as_ptr() as *const u8) };
                br.set_param(id, "colorin", "type", 0.0).map_err(|e| e.to_string())?;
            }
        }
        _ => {}
    }
    Ok(())
}

/// A case the plan marks "capture taps only if decoded" / `"taps": []` has its
/// *status* as the oracle: the corpus decoder rejects the file, and that is the
/// finding. Record the decoder's own message rather than inventing pixels.
fn is_status_only(c: &Case) -> bool {
    match c.get("taps") {
        Some(J::Arr(a)) => a.is_empty(),
        _ => false,
    }
}

// ---------------- validate ----------------
/// Check the stored fixtures against themselves and against their plans: every
/// recorded buffer length must match the descriptor's own geometry, and every
/// parameter the plan requested must read back as the value it committed. A field
/// that does not read back equal is reported as clamped or commit-derived — it is
/// what the report needs — never silently accepted.
fn validate_fixtures(m: &str) -> (usize, usize, Vec<String>) {
    let dir = dir_of(m);
    let plan = load_plan(m);
    let version = match m {
        "rawprepare" => 2,
        "temperature" => 4,
        "highlights" => 4,
        "demosaic" => 6,
        _ => 7,
    };
    let mut checked = 0usize;
    let mut bad = 0usize;
    let mut notes: Vec<String> = vec![];
    let mut files: Vec<PathBuf> = match fs::read_dir(&dir) {
        Ok(d) => d.filter_map(|e| e.ok()).map(|e| e.path()).collect(),
        Err(e) => return (0, 1, vec![format!("{}: {e}", dir.display())]),
    };
    files.sort();
    for jp in files.iter().filter(|p| p.to_string_lossy().ends_with(".json")) {
        let txt = match fs::read_to_string(jp) {
            Ok(t) => t,
            Err(e) => {
                notes.push(format!("{}: {e}", jp.file_name().unwrap().to_string_lossy()));
                bad += 1;
                continue;
            }
        };
        let j = match std::panic::catch_unwind(|| parse_json(&txt)) {
            Ok(j) => j,
            Err(_) => {
                notes.push(format!("{}: JSON does not parse", jp.file_name().unwrap().to_string_lossy()));
                bad += 1;
                continue;
            }
        };
        let stem = jp.file_stem().unwrap().to_string_lossy().to_string();
        checked += 1;

        // A reload_defaults probe is not a pixel fixture: it records the module's
        // own WB-selection output (default params + chroma) and has no buffers.
        if j.get("probe").map(|v| v.as_str()) == Some("reload_defaults".to_string()) {
            let mut ok = true;
            for k in ["default_enabled", "hide_enable_button", "params_hex", "chroma"] {
                if j.get(k).is_none() {
                    notes.push(format!("{stem}: probe has no {k}"));
                    bad += 1;
                    ok = false;
                }
            }
            if let Some(J::Str(h)) = j.get("params_hex") {
                if h.len() < 8 || !h.chars().all(|c| c.is_ascii_hexdigit()) {
                    notes.push(format!("{stem}: params_hex is not hex"));
                    bad += 1;
                }
            }
            if ok && j.get("chroma").is_some() {
                // the chroma block must carry all 13 entries the bridge fills
                let ch = j.get("chroma").unwrap();
                let mut n = 0;
                for k in ["wb_coeffs", "D65coeffs", "as_shot"] {
                    if let Some(a) = ch.get(k) {
                        n += a.as_arr().len();
                    }
                }
                if ch.get("late_correction").is_none() || n != 12 {
                    notes.push(format!("{stem}: chroma is incomplete ({n} coeffs)"));
                    bad += 1;
                }
            }
            continue;
        }

        // A decode_status probe records the decoder's own outcome and the input's
        // hash; it deliberately carries no buffers, so there is nothing to size-check.
        if j.get("probe").map(|v| v.as_str()) == Some("decode_status".to_string()) {
            if let Some(J::Num(v)) = j.get("module_version") {
                if *v as u32 != version {
                    notes.push(format!("{stem}: module_version {} != {version}", *v as u32));
                    bad += 1;
                }
            } else {
                notes.push(format!("{stem}: no module_version"));
                bad += 1;
            }
            match j.get("image_sha256").map(|v| v.as_str()) {
                Some(h) if h.len() == 64 && h.chars().all(|c| c.is_ascii_hexdigit()) => {}
                _ => {
                    notes.push(format!("{stem}: no usable image_sha256"));
                    bad += 1;
                }
            }
            let decode = j.get("decode").map(|v| v.as_str()).unwrap_or_default();
            if decode != "decoded" && decode != "decode failed" && decode != "load failed" {
                notes.push(format!("{stem}: decode state {decode:?} is not one of the three outcomes"));
                bad += 1;
            }
            if j.get("decode_detail").is_none() {
                notes.push(format!("{stem}: no decode_detail"));
                bad += 1;
            }
            continue;
        }

        // the module identity and version, as the dossier pins it
        if let Some(J::Num(v)) = j.get("module_version") {
            if *v as u32 != version {
                notes.push(format!("{stem}: module_version {} != {version}", *v as u32));
                bad += 1;
            }
        } else {
            notes.push(format!("{stem}: no module_version"));
            bad += 1;
        }

        // Param read-back is the check the task asks for. Buffer sizes are only
        // checkable where the JSON records a geometry: image fixtures record
        // `window`/`in_margin`, synthetic ones do not, so there the check is that
        // both buffers exist and are non-empty and equal in length to each other
        // where the descriptors say they share a pixel count.
        let inp = j.get("input");
        let outp = j.get("output");
        let synth = stem.starts_with("synthetic__");
        let size_of = |d: &J, w: i64, h: i64| -> Option<u64> {
            let ch = d.get("channels").map(|v| v.as_i64())?;
            let u16bit = d.get("datatype").map(|v| v.as_str() == "uint16").unwrap_or(false);
            Some((w * h * ch * if u16bit { 2 } else { 4 }) as u64)
        };
        let buf = |which: &str| -> Vec<PathBuf> {
            files
                .iter()
                .filter(|p| {
                    let n = p.file_name().unwrap().to_string_lossy().to_string();
                    n.starts_with(&format!("{stem}.")) && n.contains(&format!(".{which}."))
                })
                .cloned()
                .collect()
        };
        if synth {
            for which in ["in", "out"] {
                let c = buf(which);
                if c.is_empty() {
                    notes.push(format!("{stem}: no {which} buffer"));
                    bad += 1;
                } else if let Ok(md) = fs::metadata(&c[0]) {
                    if md.len() == 0 {
                        notes.push(format!("{stem}: empty {which} buffer"));
                        bad += 1;
                    }
                }
            }
        } else if let Some(w) = j.get("window") {
            let (gw, gh) = (
                w.get("w").map(|v| v.as_i64()).unwrap_or(0),
                w.get("h").map(|v| v.as_i64()).unwrap_or(0),
            );
            let margin = j.get("in_margin").map(|v| v.as_i64()).unwrap_or(0);
            for (which, d, (bw, bh)) in [
                ("in", inp, (gw + 2 * margin, gh + 2 * margin)),
                ("out", outp, (gw, gh)),
            ] {
                let Some(d) = d else {
                    notes.push(format!("{stem}: no {which} descriptor"));
                    bad += 1;
                    continue;
                };
                let Some(want_bytes) = size_of(d, bw, bh) else {
                    notes.push(format!("{stem}: {which} descriptor has no channels"));
                    bad += 1;
                    continue;
                };
                for p in buf(which) {
                    match fs::metadata(&p) {
                        Ok(md) if md.len() == want_bytes => {}
                        Ok(md) => {
                            notes.push(format!(
                                "{}: {} bytes, window+descriptor say {want_bytes}",
                                p.file_name().unwrap().to_string_lossy(),
                                md.len()
                            ));
                            bad += 1;
                        }
                        Err(_) => {
                            notes.push(format!("{}: unreadable", p.file_name().unwrap().to_string_lossy()));
                            bad += 1;
                        }
                    }
                }
            }
        } else {
            notes.push(format!("{stem}: no window"));
            bad += 1;
        }

        // params read back: the plan's own request must be what the fixture kept.
        // Fields the case sweeps are excluded — each variant deliberately holds a
        // different value, and its own tag says which.
        let case = stem
            .split_once("__")
            .map(|(_, c)| c.to_string())
            .unwrap_or_else(|| stem.clone());
        let Some(pc) = plan
            .iter()
            .find(|p| case == p.name || case.starts_with(&format!("{}_", p.name)))
        else {
            notes.push(format!("{stem}: no plan case matches"));
            bad += 1;
            continue;
        };
        let Some(pj) = j.get("params") else {
            notes.push(format!("{stem}: no params"));
            bad += 1;
            continue;
        };
        let swept = swept_fields(m, pc);
        let mut requested: Vec<(String, f64)> = case_fields(m, pc).unwrap_or_default();
        requested.retain(|(k, _)| !swept.contains(k));
        for (k, v) in &requested {
            match pj.get(k) {
                Some(J::Num(g)) => {
                    let same = ((*g as f32) - (*v as f32)).abs() <= 1e-6 * (v.abs() as f32).max(1.0);
                    if !same {
                        notes.push(format!(
                            "clamped {stem}: {k} requested {v} committed {g} (bits {:#010x})",
                            (*g as f32).to_bits()
                        ));
                    }
                }
                Some(J::Null) => notes.push(format!("clamped {stem}: {k} is not an introspection field of {m}")),
                None => notes.push(format!("clamped {stem}: params has no {k}")),
                Some(_) => {}
            }
        }
    }
    (checked, bad, notes)
}

/// Introspection fields a case's sweeps vary, so validate can skip them: each
/// variant holds its own value on purpose (see SWEEPS in capture_synthetic).
fn swept_fields(m: &str, c: &Case) -> Vec<String> {
    // plan key -> introspection field, exactly as capture_synthetic maps them
    const MAP: [(&str, &str); 24] = [
        ("flat_field_values", "flat_field"),
        ("mode", "mode"),
        ("mode_values", "mode"),
        ("combine", "combine"),
        ("candidating", "candidating"),
        ("recovery", "recovery"),
        ("strength", "strength"),
        ("noise_level", "noise_level"),
        ("iterations", "iterations"),
        ("scales", "scales"),
        ("solid_color", "solid_color"),
        ("demosaicing_method", "demosaicing_method"),
        ("green_eq", "green_eq"),
        ("color_smoothing", "color_smoothing"),
        ("cs_enabled", "cs_enabled"),
        ("preset_values", "preset"),
        ("normalize", "normalize"),
        ("blue_mapping", "blue_mapping"),
        ("red", "red"),
        ("green", "green"),
        ("blue", "blue"),
        ("various", "various"),
        ("transpose", "$transpose"),
        ("late_correction", "$late"),
    ];
    let mut out = vec![];
    for (key, field) in MAP {
        // an array is a sweep; a bare scalar is the case's own setting
        if let Some(v) = c.get(key) {
            if matches!(v, J::Arr(_)) && scalar_fields(m).contains(&field) {
                out.push(field.to_string());
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

// ===================================================================================
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mode = args.first().cloned().unwrap_or_else(|| "image".into());
    let only_case = args.iter().position(|a| a == "--case").map(|i| args[i + 1].clone());
    let only: Vec<String> = args
        .iter()
        .skip(1)
        .filter(|a| !a.starts_with("--") && Some(a.as_str()) != only_case.as_deref())
        .map(|a| if a == "demosaic-rcd" { "demosaic".to_string() } else { a.clone() })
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

    // P4-15: `clean` empties the fixture dirs so a capture run cannot leave a
    // stale variant behind. Everything here is regenerable oracle output and
    // git-ignored; nothing outside ports/fixtures/{rawprepare,...} is touched.
    if mode == "clean" {
        for mm in &modules {
            let d = dir_of(mm);
            let mut n = 0;
            if let Ok(rd) = fs::read_dir(&d) {
                for e in rd.filter_map(|e| e.ok()) {
                    if fs::remove_file(e.path()).is_ok() {
                        n += 1;
                    }
                }
            }
            println!("clean {mm}: {n} files removed from {}", d.display());
        }
        return;
    }

    // P4-15: validate is pure file inspection — every stored fixture's bytes must
    // match the descriptor it records, and the params it commits must be the ones
    // the plan asked for. No bridge, no image, so it cannot change anything.
    if mode == "validate" {
        let mut report = String::new();
        let mut total_bad = 0usize;
        for mm in &modules {
            let (checked, bad, notes) = validate_fixtures(mm);
            total_bad += bad;
            let _ = writeln!(report, "validate {mm}: {checked} json files checked, {bad} problems");
            for n in notes {
                let _ = writeln!(report, "validate {mm}: {n}");
            }
        }
        let _ = writeln!(report, "validate total: {total_bad} problems");
        fs::write(work.join(format!("p415_validate_{}.txt", modules.join("_"))), &report).unwrap();
        print!("{report}");
        if total_bad > 0 {
            std::process::exit(1);
        }
        return;
    }
    dt_bridge::prepend_dll_path(&[
        r"C:\Dev\LUMINEXIS\spikes\s4_dt_build\install\bin",
        r"C:\msys64\ucrt64\bin",
    ]);
    let dll = tool.join("bin/dtbridge.dll");
    let mut br = Bridge::open(&dll).unwrap();
    br.init(
        r"C:\Dev\LUMINEXIS\spikes\s4_dt_build\install\share\darktable",
        &tool.join("dtcfg").display().to_string(),
        &tool.join("dtcache").display().to_string(),
    )
    .unwrap();
    let m = unsafe {
        let w: Vec<u16> = dll.to_string_lossy().encode_utf16().chain(Some(0)).collect();
        LoadLibraryW(w.as_ptr())
    };
    assert!(!m.is_null(), "LoadLibraryW dtbridge");
    let ext = load_ext(m);

    let mut modver: BTreeMap<String, u32> = BTreeMap::new();
    let mut modsize: BTreeMap<String, usize> = BTreeMap::new();
    for mm in MODULES {
        let mut info = [0f32; 2];
        let cm = std::ffi::CString::new(mm).unwrap();
        assert_eq!(unsafe { (ext.info)(cm.as_ptr() as *const u8, info.as_mut_ptr()) }, 0);
        modver.insert(mm.into(), info[0] as u32);
        modsize.insert(mm.into(), info[1] as usize);
        println!("{mm}: introspection v{} {} bytes", info[0], info[1]);
    }

    // the colorin plan's matrixless ICC, written into the config profile dir
    let icc_dir = tool.join("dtcfg/color/in");
    fs::create_dir_all(&icc_dir).unwrap();
    let (mut shaper, mut iccsize) = (0, 0);
    {
        let p = std::ffi::CString::new(icc_dir.join("p407d-matrixless-rgb.icc").display().to_string()).unwrap();
        let d = std::ffi::CString::new("LUMINEXIS P4-15 matrixless RGB").unwrap();
        let rc = unsafe {
            (ext.write_icc)(p.as_ptr() as *const u8, d.as_ptr() as *const u8, &mut shaper, &mut iccsize)
        };
        let nm = std::ffi::CString::new("p407d-matrixless-rgb.icc").unwrap();
        println!(
            "matrixless ICC rc={rc} bytes={iccsize} cmsIsMatrixShaper={shaper} resolvable_now={}",
            unsafe { (ext.profile_available)(nm.as_ptr() as *const u8) } == 0
        );
    }

    let images = corpus_images();
    let hashes_before = hash_originals(&images);
    let mut captured: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for mm in &modules {
        captured.insert(mm.clone(), vec![]);
        counts.insert(mm.clone(), 0);
    }
    let mut notcaptured: Vec<String> = vec![];
    let mut failed: Vec<String> = vec![];
    let mut det: Vec<String> = vec![];
    let mut buf = vec![0u8; 1_600_000_000];

    for mm in &modules {
        let plan = load_plan(mm);
        let dir = root.join("ports/fixtures").join(mm);
        fs::create_dir_all(&dir).unwrap();
        for c in &plan {
            if let Some(n) = &only_case {
                if &c.name != n {
                    continue;
                }
            }
            let want_image = mode == "image" || mode == "verify";
            let want_synth = mode == "synthetic" || mode == "verify" || mode == "reload";
            let is_image_case = c.camera().is_some();
            // det has its own loop below, so it never writes into ports/fixtures
            if mode == "det" {
                continue;
            }
            if is_image_case && !want_image {
                continue;
            }
            if !is_image_case && !want_synth {
                continue;
            }
            let res = if is_image_case && is_status_only(c) {
                // "capture taps only if decoded": the decode outcome is the oracle
                capture_status(&br, &ext, mm, c, &images, &work, &dir, &modver, &mut buf)
            } else if is_image_case {
                // a case may name a whole corpus ("Nikon corpus files"); it expands
                // to one capture per verified image, never to a fabricated one
                let cam = c.camera().unwrap();
                match camera_images(&cam) {
                    Some(list) => {
                        let mut ok: Option<usize> = None;
                        let mut errs: Vec<String> = vec![];
                        for one in list {
                            let per = if one == camera_to_image(&cam).unwrap_or("") {
                                c.clone()
                            } else {
                                let mut cc = c.clone();
                                let label = IMAGE_TO_CAMERA
                                    .iter()
                                    .find(|(k, _)| *k == one)
                                    .map(|(_, v)| v.to_string())
                                    .unwrap_or_else(|| one.to_string());
                                for p in cc.params.iter_mut() {
                                    if p.0 == "camera" {
                                        p.1 = J::Str(label.clone());
                                    }
                                }
                                cc
                            };
                            let r = capture_image(
                                &br, &ext, mm, &per, &images, &work, &dir, &mut buf, &modver,
                                mode == "verify", &mut det,
                            );
                            match r {
                                Ok(Some(())) => ok = Some(ok.unwrap_or(0) + 1),
                                Ok(None) => {}
                                Err(e) => errs.push(format!("{one}: {e}")),
                            }
                        }
                        match ok {
                            Some(n) => Ok(Some(n)),
                            None if errs.is_empty() => Ok(None),
                            None => Err(errs.join("; ")),
                        }
                    }
                    None => Err(format!("unknown camera label {cam:?}")),
                }
            } else {
                capture_synthetic(&br, &ext, mm, c, &work, &dir, &modver, mode == "verify", &mut det, &mut notcaptured)
            };
            match res {
                Ok(Some(n)) if n > 0 => {
                    captured.get_mut(mm).unwrap().push(c.name.clone());
                    *counts.entry(mm.clone()).or_insert(0) += n;
                }
                Ok(Some(_)) => { /* verify mode */ }
                Ok(None) => {}
                Err(e) => notcaptured.push(format!("{mm}/{}: {e}", c.name)),
            }
        }
    }

    if mode == "reload" {
        reload_probes(&br, &ext, &images, &work, &mut notcaptured, &mut failed, only_case.as_deref());
    }

    // P4-15: 5 cases per module, each captured twice from a cold module state and
    // compared byte-for-byte. Both capture paths run, so a mosaic tap and a
    // synthetic process() are each covered. Files go to scratch dirs, not to
    // ports/fixtures, so the stored fixtures are never touched by a det run.
    if mode == "det" {
        for mm in &modules {
            let plan = load_plan(mm);
            let mut done = 0usize;
            for c in &plan {
                if done == DET_PER_MODULE {
                    break;
                }
                if let Some(n) = &only_case {
                    if &c.name != n {
                        continue;
                    }
                }
                let mut runs: Vec<PathBuf> = vec![];
                for round in ["a", "b"] {
                    let scratch = work.join(format!("p415det_{round}")).join(mm);
                    let _ = fs::remove_dir_all(&scratch);
                    fs::create_dir_all(&scratch).unwrap();
                    let mut ignored_det = vec![];
                    let mut ignored_skip = vec![];
                    let r = if c.camera().is_some() {
                        capture_image(&br, &ext, mm, c, &images, &work, &scratch, &mut buf, &modver, false, &mut ignored_det)
                            .map(|v| v.map(|_| 1usize))
                    } else {
                        capture_synthetic(&br, &ext, mm, c, &work, &scratch, &modver, false, &mut ignored_det, &mut ignored_skip)
                    };
                    match r {
                        Ok(Some(_)) => runs.push(scratch),
                        // a case this harness cannot drive is not a determinism
                        // failure; it is reported once, by the capture run
                        Ok(None) => break,
                        Err(_) => break,
                    }
                }
                if runs.len() != 2 {
                    continue;
                }
                let files_a: BTreeMap<String, Vec<u8>> = fs::read_dir(&runs[0])
                    .unwrap()
                    .filter_map(|e| e.ok())
                    .map(|e| (e.file_name().to_string_lossy().to_string(), fs::read(e.path()).unwrap()))
                    .collect();
                let files_b: BTreeMap<String, Vec<u8>> = fs::read_dir(&runs[1])
                    .unwrap()
                    .filter_map(|e| e.ok())
                    .map(|e| (e.file_name().to_string_lossy().to_string(), fs::read(e.path()).unwrap()))
                    .collect();
                let same_files = files_a == files_b && !files_a.is_empty();
                // name the files that differ, so a real non-determinism is
                // distinguishable from a timestamp or pointer in the JSON header
                let mut differ: Vec<String> = vec![];
                for (n, a) in &files_a {
                    match files_b.get(n) {
                        Some(b) if a == b => {}
                        Some(_) => differ.push(n.clone()),
                        None => differ.push(format!("{n} (absent in repeat)")),
                    }
                }
                for n in files_b.keys() {
                    if !files_a.contains_key(n) {
                        differ.push(format!("{n} (absent in first)"));
                    }
                }
                let on_disk: Vec<String> = files_a
                    .iter()
                    .filter(|(n, b)| fs::read(dir_of(mm).join(n.as_str())).map(|d| &d == *b).unwrap_or(false))
                    .map(|(n, _)| n.clone())
                    .collect();
                let stored = files_a.keys().filter(|n| dir_of(mm).join(n.as_str()).exists()).count();
                det.push(format!(
                    "det {mm} {}: two cold captures {} ({} files){}",
                    files_a.keys().find(|n| n.ends_with(".json")).map(|n| n.trim_end_matches(".json").to_string()).unwrap_or_default(),
                    if same_files { "byte-identical".to_string() } else { format!("DIFFER in {}", differ.join(", ")) },
                    files_a.len(),
                    if stored > 0 {
                        format!(", {}/{} also equal the stored fixture", on_disk.len(), stored)
                    } else {
                        ", no stored fixture to compare".to_string()
                    }
                ));
                done += 1;
                if std::env::var_os("P415_KEEP_DET").is_none() {
                    for r in runs {
                        let _ = fs::remove_dir_all(r);
                    }
                }
            }
            if done == 0 {
                det.push(format!("det {mm}: no case could be run twice"));
            }
        }
    }

    drop(br);
    let hashes_after = hash_originals(&images);
    let same = hashes_before == hashes_after;

    let mut report = String::new();
    let _ = writeln!(report, "mode {mode}  originals unchanged: {same}");
    for (k, v) in &hashes_before {
        let _ = writeln!(report, "hash {k} before {} after {}", &v[..16], &hashes_after[k][..16]);
    }
    for mm in &modules {
        let plan = load_plan(mm);
        let have = captured.get(mm).unwrap();
        let _ = writeln!(report, "counts {mm} planned {} captured {}", plan.len(), have.len());
        for c in &plan {
            if !have.contains(&c.name) {
                let why = notcaptured
                    .iter()
                    .find(|n| n.starts_with(&format!("{mm}/{}:", c.name)))
                    .cloned()
                    .unwrap_or_else(|| format!("{mm}/{}: not captured in this run", c.name));
                let _ = writeln!(report, "notcaptured {why}");
            }
        }
        for n in notcaptured.iter().filter(|n| n.starts_with(&format!("{mm}/")) && have.iter().any(|h| n.starts_with(&format!("{mm}/{h}:")))) {
            let _ = writeln!(report, "partial {n}");
        }
    }
    for d in &det {
        let _ = writeln!(report, "determinism {d}");
    }
    for f in &failed {
        let _ = writeln!(report, "CLAMPED {f}");
    }
    let tag = format!("{mode}_{}", modules.join("_"));
    fs::write(work.join(format!("p415_{tag}.txt")), &report).unwrap();
    print!("{report}");
    if !same {
        panic!("an original RAW changed");
    }
}

fn hash_originals(images: &[Img]) -> BTreeMap<String, String> {
    let mut m = BTreeMap::new();
    for i in images {
        if let Ok(b) = fs::read(&i.path) {
            m.insert(i.name.clone(), sha256_bytes(&b));
        }
    }
    m
}

// ---------------- image path ----------------
/// A plan case whose oracle is the *decode status* (`"taps": []`, "capture only if
/// decoded"). The file is copied and loaded, and the decoder's own outcome — the
/// rawspeed error string for a gap, or a successful decode — is recorded verbatim
/// with the image's SHA-256. No pixels are written, so nothing is fabricated.
#[allow(clippy::too_many_arguments)]
fn capture_status(
    br: &Bridge,
    ext: &Ext,
    mm: &str,
    c: &Case,
    images: &[Img],
    work: &PathBuf,
    dir: &PathBuf,
    modver: &BTreeMap<String, u32>,
    buf: &mut Vec<u8>,
) -> Result<Option<usize>, String> {
    let cam = c.camera().unwrap();
    let Some(list) = camera_images(&cam) else {
        return Err(format!("unknown camera label {cam:?}"));
    };
    fs::create_dir_all(dir).unwrap();
    let mut made = 0usize;
    for iname in list {
        let Some(img) = images.iter().find(|i| i.name == iname) else {
            return Err(format!("no corpus file for {iname}"));
        };
        if !img.path.exists() {
            return Err(format!("{} is absent from the corpus", img.path.display()));
        }
        let ext_s = img.path.extension().unwrap().to_string_lossy().to_string();
        let copy = work.join(format!("p415_status_{}_{mm}.{ext_s}", img.name));
        let _ = fs::remove_file(format!("{}.xmp", copy.display()));
        fs::copy(&img.path, &copy).map_err(|e| format!("copy: {e}"))?;
        let sha = sha256_bytes(&fs::read(&img.path).map_err(|e| e.to_string())?);
        let load = br.load_image(&copy.display().to_string());
        let (load_ok, decode, detail) = match &load {
            Err(e) => (false, "load failed".to_string(), e.to_string()),
            Ok(id) => {
                let mut d = Desc::default();
                let (mut w, mut h, mut n) = (0, 0, 0);
                let rc = unsafe { (ext.raw_mip)(*id, buf.as_mut_ptr(), buf.len(), &mut d, &mut w, &mut h, &mut n) };
                // a present-but-empty buffer is a decode gap, not a success: the
                // case's oracle is precisely whether usable pixels exist
                if rc == 0 && n > 0 && w > 0 && h > 0 {
                    (true, "decoded".to_string(), format!("{w}x{h}, {} bytes, channels {}", n, d.channels))
                } else if rc != 0 {
                    (true, "decode failed".to_string(), last_error(ext))
                } else {
                    (
                        true,
                        "decode failed".to_string(),
                        format!("dtb_raw_mipmap returned 0 but produced no pixels ({w}x{h}, {n} bytes)"),
                    )
                }
            }
        };
        let case = format!("{iname}__{}", c.name);
        let notes = format!(
            "the plan's oracle for this case is the decoder's status, not pixel parity (\"taps\": []); no buffers are written, so no output is fabricated"
        );
        let json = format!(
            "{{\"module\": \"{mm}\", \"module_version\": {}, \"image\": \"{iname}\", \"case\": {}, \
             \"probe\": \"decode_status\", \"backend\": \"CPU only (OpenCL disabled via --disable-opencl)\", \
             \"image_sha256\": \"{sha}\", \"load_succeeded\": {load_ok}, \"decode\": {}, \"decode_detail\": {}, \
             \"note\": {}, \"plan_note\": {}}}\n",
            modver.get(mm).copied().unwrap_or(0),
            quote(&case),
            quote(&decode),
            quote(&detail),
            quote(&notes),
            quote(&c.note),
        );
        fs::write(dir.join(format!("{case}.json")), json).unwrap();
        made += 1;
    }
    Ok(Some(made))
}

fn stage(br: &Bridge, ext: &Ext, mm: &str, img: &Img, work: &PathBuf) -> Result<i32, String> {
    let ext_s = img.path.extension().unwrap().to_string_lossy().to_string();
    let copy = work.join(format!("p415_{}_{mm}.{ext_s}", img.name));
    let _ = fs::remove_file(format!("{}.xmp", copy.display()));
    fs::copy(&img.path, &copy).map_err(|e| format!("copy: {e}"))?;
    let id = br.load_image(&copy.display().to_string()).map_err(|e| format!("{e}"))?;
    assert_eq!(unsafe { (ext.bias)(id, 0.0, 0.0) }, 0);
    // every RAW-side module present and enabled, so the chain is the real one
    for m in MODULES {
        let cm = std::ffi::CString::new(m).unwrap();
        assert_eq!(unsafe { (ext.add)(id, cm.as_ptr() as *const u8) }, 0, "add {m}");
        br.set_enabled(id, m, true).ok();
    }
    Ok(id)
}

#[allow(clippy::too_many_arguments)]
fn capture_image(
    br: &Bridge,
    ext: &Ext,
    mm: &str,
    c: &Case,
    images: &[Img],
    work: &PathBuf,
    dir: &PathBuf,
    buf: &mut Vec<u8>,
    modver: &BTreeMap<String, u32>,
    verify: bool,
    det: &mut Vec<String>,
) -> Result<Option<()>, String> {
    let cam = c.camera().unwrap();
    let iname = camera_to_image(&cam).ok_or_else(|| format!("unknown camera label {cam:?}"))?;
    let img = images.iter().find(|i| i.name == iname).ok_or_else(|| format!("no corpus file for {iname}"))?;
    if !img.path.exists() {
        return Err(format!("{} is absent from the corpus", img.path.display()));
    }
    let id = stage(br, ext, mm, img, work)?;
    // the case's own params, then its pipe state
    let set = image_fields(mm, c)?;
    apply_fields(br, id, mm, &set)?;
    {
        // state the harness cannot express is a not-captured case, never a fake
        if let Some(J::Arr(_)) = c.get("mutations") {
            return Err("rejected-metadata gain-map variants need dtb_set_gainmaps with a positive map; the metadata mutation is driven on the synthetic path".into());
        }
        if let Some(J::Arr(v)) = c.get("flat_field") {
            // [0,1]: capture the OFF mode's output here; the EMBEDDED leg is the
            // separate gain-map case
            br.set_param(id, "rawprepare", "flat_field", v[0].as_f64()).map_err(|e| e.to_string())?;
        }
        case_state(br, ext, id, mm, c)?;
    }
    let (params, bad) = readback(br, id, mm, &set);
    if !bad.is_empty() {
        return Err(format!("params rejected: {}", bad.join("; ")));
    }

    // full-frame taps at scale 1
    let mut chain: Vec<String> = vec!["decoded".into()];
    chain.extend(MODULES.iter().map(|s| s.to_string()));
    let mut taps: Vec<(Vec<u8>, Desc)> = vec![];
    {
        let mut d = Desc::default();
        let (mut w, mut h, mut n) = (0, 0, 0);
        let rc = unsafe { (ext.raw_mip)(id, buf.as_mut_ptr(), buf.len(), &mut d, &mut w, &mut h, &mut n) };
        if rc != 0 {
            return Err(format!("decoded mipmap: {}", last_error(ext)));
        }
        taps.push((buf[..n].to_vec(), d));
    }
    for st in MODULES.iter() {
        let filter = std::ffi::CString::new(format!("pre:{st}")).unwrap();
        let mut d = Desc::default();
        let (mut w, mut h, mut n) = (0, 0, 0);
        let rc = unsafe {
            (ext.render_raw)(id, 0, 0, filter.as_ptr() as *const u8, buf.as_mut_ptr(), buf.len(), &mut d, &mut w, &mut h, &mut n)
        };
        if rc != 0 {
            return Err(format!("tap pre:{st}: {}", last_error(ext)));
        }
        taps.push((buf[..n].to_vec(), d));
    }
    let pos = MODULES.iter().position(|s| *s == mm).ok_or("module not in the chain")? + 1;
    let in_d = taps[pos - 1].1;
    let out_d = taps[pos].1;
    // a centre window, on an even origin so the Bayer/X-Trans parity is unchanged
    let fw = in_d.width as i64;
    let fh = in_d.height as i64;
    let w = WIN_W.min(fw);
    let h = WIN_H.min(fh);
    let ox = ((fw - w) / 2) & !1;
    let oy = ((fh - h) / 2) & !1;
    let (border, needs_frame) = module_border(mm);
    let margin = if needs_frame { IN_MARGIN } else { border.max(IN_MARGIN) };
    let in_win = window_of(&taps[pos - 1].0, &in_d, ox - margin, oy - margin, w + 2 * margin, h + 2 * margin);
    let out_win = window_of(&taps[pos].0, &out_d, ox, oy, w, h);

    // downstream colour boundaries at half scale: camera RGB (pre:colorin) and working RGB
    let dw = (w / DOWN_DIV).max(8);
    let dh = (h / DOWN_DIV).max(8);
    let dx = ox / DOWN_DIV;
    let dy = oy / DOWN_DIV;
    let cam_tap = &taps[4]; // pre:demosaic -> camera RGB
    let cam_win = if cam_tap.1.channels == 4 {
        Some(window_of(&cam_tap.0, &cam_tap.1, dx, dy, dw, dh))
    } else {
        None
    };
    let lab_tap = &taps[5];
    let work_win = if lab_tap.1.channels == 4 && lab_tap.1.cst == 1 {
        let px: Vec<f32> = window_of(&lab_tap.0, &lab_tap.1, dx, dy, dw, dh)
            .chunks(4)
            .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
            .collect();
        let mut rgb = vec![0f32; px.len()];
        let rc = unsafe { (ext.lab_to_working)(id, px.as_ptr(), rgb.as_mut_ptr(), dw as i32, dh as i32, 4) };
        if rc == 0 {
            Some(rgb.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>())
        } else {
            None
        }
    } else {
        None
    };

    // commit data, presented the way the pipe presents the module
    let mut cfg = DirectIn::default();
    cfg.buf_w = in_d.width.max(1);
    cfg.buf_h = in_d.height.max(1);
    cfg.w = cfg.buf_w;
    cfg.h = cfg.buf_h;
    cfg.in_channels = in_d.channels.max(1);
    cfg.in_datatype = in_d.datatype;
    cfg.filters = in_d.filters;
    cfg.xtrans = in_d.xtrans;
    cfg.processed_maximum = in_d.processed_maximum;
    cfg.temperature_coeffs = in_d.temperature_coeffs;
    cfg.temperature_enabled = in_d.temperature_enabled;
    cfg.raw_black_level = in_d.raw_black_level;
    cfg.raw_white_point = in_d.raw_white_point;
    let (hex, commit_note, x) =
        commit_dump(ext, id, mm, &cfg).ok_or_else(|| format!("commit dump: {}", last_error(ext)))?;

    // raw metadata, for the JSON
    let meta = raw_meta(ext, id);

    let case = format!("{iname}__{}", c.name);
    let extra = format!(
        "\"working_profile\": \"linear Rec.2020 (DT_COLORSPACE_LIN_REC2020)\", \"working_profile_enum\": 4, \
         \"module_iop_order\": {}, \"module_input_colorspace_enum\": {}, \"module_output_colorspace_enum\": {}, \
         \"piece_enabled\": {}, \"process_cl_ready\": {}, {}, \
         \"input\": {{{}}}, \"output\": {{{}}}, {}, \
         \"in_margin\": {margin}, \"valid_interior\": {border}, \
         \"needs_whole_frame\": {needs_frame}, \
         \"downstream\": {{\"origin\": [{dx}, {dy}], \"w\": {dw}, \"h\": {dh}}}, \
         \"image_exif_exposure_bias\": {}, \"image_exif_highlight_preservation\": {}, \
         \"raw\": {}, \"taps\": [\"pre:{mm}\", \"pre:colorin\", \"working:rec2020\"], \
         \"chain\": \"decoded -> pre:rawprepare -> pre:temperature -> pre:highlights -> pre:demosaic -> pre:colorin -> working Rec.2020 (all at scale 1)\"",
        x[2] as i32, x[3] as i32, x[4] as i32, x[5] > 0.5, x[6] > 0.5,
        crop_note(ox, oy, w, h, &in_d),
        desc_json(&in_d),
        desc_json(&out_d),
        cfa_json(&out_d),
        fbits(x[0]),
        fbits(x[1]),
        meta,
        mm = mm
    );
    let fix = Fix {
        module: mm.into(),
        version: *modver.get(mm).unwrap(),
        image: iname.into(),
        case: case.clone(),
        tap: format!("pre:{mm} (the module's own input and output at the same window)"),
        note: c.note.clone(),
        params,
        commit: commit_note,
        hex,
        extra,
    };
    let in_sfx = if in_d.datatype == 1 { "in.u16" } else { "in.f32" };
    let out_sfx = if out_d.datatype == 1 { "out.u16" } else { "out.f32" };
    if verify {
        let (oi, oo) = (dir.join(format!("{case}.{in_sfx}")), dir.join(format!("{case}.{out_sfx}")));
        if !oi.exists() || !oo.exists() {
            return Err("no stored fixture to verify".into());
        }
        let ok = fs::read(&oi).unwrap() == in_win && fs::read(&oo).unwrap() == out_win;
        det.push(format!("verify {mm} {case}: {}", if ok { "IDENTICAL" } else { "DIFFERS" }));
        if !ok {
            return Err("changed on re-capture".into());
        }
        return Ok(Some(()));
    }
    let mut files: Vec<(&str, Vec<u8>)> = vec![(in_sfx, in_win), (out_sfx, out_win)];
    if let Some(b) = cam_win {
        files.push(("pre-colorin-camera-rgb.f32", b));
    }
    if let Some(b) = work_win {
        files.push(("working-rec2020.f32", b));
    }
    write_fix(dir, &fix, &files);
    // determinism: a second full render of the same boundary must be byte-identical
    {
        let filter = std::ffi::CString::new(format!("pre:{mm}")).unwrap();
        let mut d2 = Desc::default();
        let (mut w2, mut h2, mut n2) = (0, 0, 0);
        let rc = unsafe {
            (ext.render_raw)(id, 0, 0, filter.as_ptr() as *const u8, buf.as_mut_ptr(), buf.len(), &mut d2, &mut w2, &mut h2, &mut n2)
        };
        if rc == 0 {
            let again = window_of(&buf[..n2], &d2, ox, oy, w, h);
            let ok = again == fs::read(dir.join(format!("{case}.{out_sfx}"))).unwrap();
            det.push(format!("det {mm} {case}: repeat {}", if ok { "identical" } else { "DIFFERS" }));
            if !ok {
                return Err("repeat render differs from the stored fixture".into());
            }
        }
    }
    Ok(Some(()))
}

#[allow(dead_code)]
fn mode_is_det() -> bool {
    std::env::args().any(|a| a == "det")
}

fn raw_meta(ext: &Ext, id: i32) -> String {
    // filters, xtrans, black[4], white, wb[4], d65[9], adobe[12], w/h/p_w/p_h, ...
    let mut v = [0f32; 81];
    let rc = unsafe { (ext.image_info)(id, v.as_mut_ptr(), 81) };
    if rc != 0 {
        return "{\"unavailable\": \"dtb_image_raw_info failed\"}".into();
    }
    let black = [v[37], v[38], v[39], v[40]];
    format!(
        "{{\"filters\": {:#010x}, \"raw_black_level_separate\": [{}, {}, {}, {}], \"raw_white_point\": {}, \
         \"wb_coeffs\": [{}, {}, {}, {}], \"camera_width\": {}, \"camera_height\": {}, \
         \"processed_width\": {}, \"processed_height\": {}, \"gain_map_count\": {}, \"is_raw\": {}, \
         \"rawprepare_supported\": {}, \"matrix_correction_supported\": {}, \"exif_iso\": {}}}",
        v[0] as u32,
        black[0] as i32, black[1] as i32, black[2] as i32, black[3] as i32,
        v[41] as u32,
        fbits(v[42]), fbits(v[43]), fbits(v[44]), fbits(v[45]),
        v[67] as i32, v[68] as i32, v[69] as i32, v[70] as i32, v[71] as i32,
        v[72] > 0.5, v[73] > 0.5, v[74] > 0.5, fbits(v[76])
    )
}

// ---------------- synthetic path ----------------
fn build_recipe(
    recipe: &str,
    w: i64,
    h: i64,
    filters: u32,
    xt: &[u8; 36],
    clip: [f32; 3],
    c: &Case,
) -> Result<(Vec<f32>, Desc, String), String> {
    let mut d = Desc::default();
    d.width = w as i32;
    d.height = h as i32;
    let r = recipe.to_lowercase();
    let site_ramp = |x: i64, y: i64| -> f32 {
        let site = cfa_site(filters, x, y) as f64;
        (0.04 + (site + 1.0) / 128.0 + x as f64 / 2048.0 + y as f64 / 4096.0) as f32
    };
    let px: Vec<f32> = if r.contains("coloured-clipping") {
        let squares = [(29.0, 29.0), (77.0, 29.0), (125.0, 29.0), (173.0, 29.0), (221.0, 29.0), (269.0, 29.0), (109.0, 101.0)];
        let factors = [
            [1.24, 0.55, 0.40],
            [0.50, 1.24, 0.45],
            [0.50, 0.60, 1.24],
            [1.24, 1.24, 0.50],
            [0.55, 1.24, 1.24],
            [1.24, 0.50, 1.24],
            [1.24, 1.24, 1.24],
        ];
        let mut px = vec![0f32; (w * h) as usize];
        for y in 0..h {
            for x in 0..w {
                let col = cfa_colour(filters, xt, x, y).min(2);
                let mut v = [0.18f64, 0.24, 0.30][col] * (1.0 + ((x + 3 * y) % 19) as f64 / 128.0);
                for (k, (cx, cy)) in squares.iter().enumerate() {
                    let dx = (x as f64 - cx).abs();
                    let dy = (y as f64 - cy).abs();
                    if dx < 16.0 && dy < 16.0 {
                        v = clip[col] as f64 * factors[k][col] as f64;
                    } else if dx < 20.0 && dy < 20.0 {
                        v = 0.95 * clip[col] as f64;
                    }
                }
                px[(y * w + x) as usize] = v as f32;
            }
        }
        px
    } else if r.contains("edge and texture") {
        let mut px = vec![0f32; (w * h) as usize];
        for y in 0..h {
            for x in 0..w {
                let panel = (x * 6) / w.max(1);
                let lo = 0.12f64;
                let hi = 0.85;
                let v = match panel {
                    0 => hi,
                    1 => if (x / 4) % 2 == 0 { lo } else { hi },
                    2 => if (2 * x - y).rem_euclid(8) < 4 { lo } else { hi },
                    3 => if (x + y) % 2 == 0 { lo } else { hi },
                    4 => if ((x / 2) + (y / 2)) % 2 == 0 { lo } else { hi },
                    _ => if (x / 3) % 3 == 0 { hi } else { lo },
                };
                let m = if x >= w / 2 { [1.0f64, 0.7, 0.42][cfa_colour(filters, xt, x, y).min(2)] } else { 1.0 };
                px[(y * w + x) as usize] = (v * m) as f32;
            }
        }
        px
    } else if r.contains("direction tie") {
        let mut px = vec![0f32; (w * h) as usize];
        for y in 0..h {
            for x in 0..w {
                let amp = [1e-10f64, 1e-5, 1e-4, 0.2][((y * 4 / h.max(1)) as usize).min(3)];
                px[(y * w + x) as usize] = (0.18 + amp * ((x + y) % 3) as f64) as f32;
            }
        }
        px
    } else if r.contains("transposed clipping") {
        let mut px = vec![0f32; (w * h) as usize];
        for y in 0..h {
            for x in 0..w {
                let c2 = cfa_colour(filters, xt, x, y).min(2);
                let base = if (x / 2) % 2 == 0 { 0.2 } else { 0.6 };
                px[(y * w + x) as usize] = (base * [1.0f64, 0.8, 0.6][c2]) as f32;
            }
        }
        for y in h / 2 - 7..(h / 2 + 8).min(h) {
            for x in w / 2 - 7..(w / 2 + 8).min(w) {
                let col = if (x / 2) % 2 == 0 { 2 } else { ((x + y) % 3) as usize };
                px[(y * w + x) as usize] = 1.2 * clip[col.min(2)];
            }
        }
        px
    } else if r.contains("opposed-count-sweep") {
        let mut px = vec![0.25f32; (w * h) as usize];
        for y in h / 2 - 10..(h / 2 + 10).min(h) {
            for x in w / 2 - 10..(w / 2 + 10).min(w) {
                if cfa_colour(filters, xt, x, y) == 0 {
                    px[(y * w + x) as usize] = clip[0];
                }
            }
        }
        px
    } else if r.contains("linear raw") {
        let mut px = vec![0f32; (w * h * 4) as usize];
        for p in px.chunks_mut(4) {
            p.copy_from_slice(&[0.2, 0.3, 0.4, 0.125]);
        }
        for y in h / 2 - 8..(h / 2 + 9).min(h) {
            for x in w / 2 - 11..(w / 2 + 12).min(w) {
                let o = ((y * w + x) * 4) as usize;
                px[o..o + 4].copy_from_slice(&[1.25, 0.8, 1.15, 0.5]);
            }
        }
        d.channels = 4;
        d.filters = 0;
        return Ok((px, d, "linear RAW 4f descriptor, filterless".into()));
    } else if r.contains("rgba float") {
        let p = c.get("pixel").map(|v| v.nums()).unwrap_or_else(|| vec![0.25, 0.5, 1.0, 0.125]);
        let mut px = vec![0f32; (w * h * 4) as usize];
        for q in px.chunks_mut(4) {
            for k in 0..4 {
                q[k] = p[k] as f32;
            }
        }
        d.channels = 4;
        d.filters = 0;
        return Ok((px, d, format!("RGBA float {p:?}")));
    } else if r.contains("cfa ramp with diagonal") || r.contains("cfa site ramp") {
        // a site-coded ramp with the plan's diagonal edge, plus the plan's sizes
        let mut px = vec![0f32; (w * h) as usize];
        for y in 0..h {
            for x in 0..w {
                let mut v = site_ramp(x, y) as f64;
                if 2 * x - y > 17 {
                    v += 0.35;
                }
                px[(y * w + x) as usize] = v as f32;
            }
        }
        px
    } else if r.contains("site ramp") || r.contains("site-coded") || r.contains("threshold stripe") {
        let mut px = vec![0f32; (w * h) as usize];
        for y in 0..h {
            for x in 0..w {
                px[(y * w + x) as usize] = site_ramp(x, y);
            }
        }
        if r.contains("stripe") {
            let y = h / 2;
            for x in 0..w {
                px[(y * w + x) as usize] = 0.987 * clip[cfa_colour(filters, xt, x, y).min(2)];
            }
        }
        px
    } else {
        return Err(format!("recipe {recipe:?} has no builder here"));
    };
    Ok((px, d, format!("{recipe} ({w}x{h}, filters {filters:#x})")))
}

fn params_snapshot(br: &Bridge, id: i32, mm: &str) -> String {
    let mut s = String::from("{");
    for (i, f) in scalar_fields(mm).iter().enumerate() {
        if i > 0 {
            s.push_str(", ");
        }
        match br.get_param(id, mm, f) {
            Ok(v) => {
                let _ = write!(s, "\"{f}\": {}", v as f32);
            }
            Err(_) => {
                let _ = write!(s, "\"{f}\": null");
            }
        }
    }
    s.push('}');
    s
}

/// Named enum states, for the sweeps the plans spell out as strings.
fn enum_value(field: &str, name: &str) -> Option<f64> {
    Some(match (field, name) {
        ("preset", "as-shot") => 0.0,
        ("preset", "spot") => 1.0,
        ("preset", "user") => 2.0,
        ("preset", "D65") => 3.0,
        ("preset", "D65-late") => 4.0,
        ("blue_mapping", "false") => 0.0,
        ("blue_mapping", "true") => 1.0,
        ("normalize", "off") => 0.0,
        ("normalize", "sRGB") => 1.0,
        ("normalize", "Adobe RGB compatible") => 2.0,
        ("normalize", "linear Rec.709") => 3.0,
        ("normalize", "linear Rec.2020") => 4.0,
        _ => return None,
    })
}

/// A named probe value from the plans: a number, or one of the descriptive f32
/// neighbours ("adjacent f32 around 1/65535" etc.).
fn probe_value(s: &str) -> Option<f64> {
    if let Ok(v) = s.parse::<f64>() {
        return Some(v);
    }
    let l = s.to_lowercase();
    if l.contains("adjacent f32 around 1") || l.contains("adjacent f32 around 1.0") {
        return Some(1.0 + f32::EPSILON as f64);
    }
    if l.contains("1/65535") {
        return Some((1.0f32 / 65535.0) as f64 + f32::EPSILON as f64);
    }
    if l.contains("negative") {
        return Some(-0.001);
    }
    None
}

/// colorin's input is camera RGB (4 f32 lanes, filterless), so it does not need the
/// mosaic chain: the case's pixel list (or a ramp) is presented directly and the
/// same module code runs. Output is Lab; the working-RGB leg is the pipe's own
/// Lab -> linear Rec.2020 conversion.
#[allow(clippy::too_many_arguments)]
fn capture_colorin(
    br: &Bridge,
    ext: &Ext,
    c: &Case,
    work: &PathBuf,
    dir: &PathBuf,
    modver: &BTreeMap<String, u32>,
    verify: bool,
    det: &mut Vec<String>,
    skipped: &mut Vec<String>,
) -> Result<Option<usize>, String> {
    let host = work.join("p415_host.dng");
    if !host.exists() {
        fs::copy(PathBuf::from(CORPUS).join("leica_m10.dng"), &host).map_err(|e| e.to_string())?;
        let _ = fs::remove_file(format!("{}.xmp", host.display()));
    }
    let id = br.load_image(&host.display().to_string()).map_err(|e| e.to_string())?;
    for m in MODULES {
        let cm = std::ffi::CString::new(m).unwrap();
        assert_eq!(unsafe { (ext.add)(id, cm.as_ptr() as *const u8) }, 0, "add {m}");
    }
    // input pixels: the plan's list, or a camera-RGB ramp covering the dossiers' probes
    let rows: Vec<Vec<f64>> = match c.get("pixels") {
        Some(J::Arr(a)) => a.iter().map(|p| p.nums()).collect(),
        _ => vec![],
    };
    let mut px: Vec<f32> = vec![];
    let (mut w, mut h) = (1i32, 1i32);
    if !rows.is_empty() {
        w = rows.len() as i32;
        h = 1;
        for p in &rows {
            px.extend_from_slice(&[p[0] as f32, p[1] as f32, p[2] as f32, 0.125]);
        }
    } else {
        // every sample value the plan names, into each RGB lane in turn
        let vals: Vec<f64> = match c.get("sample_values") {
            Some(J::Arr(a)) => a.iter().filter_map(|v| probe_value(&v.as_str())).collect(),
            _ => vec![0.18],
        };
        let n = 1 + vals.len() * 3;
        w = n as i32;
        h = 1;
        px = vec![0f32; n * 4];
        for i in 0..n {
            let o = i * 4;
            px[o] = 0.18;
            px[o + 1] = 0.18;
            px[o + 2] = 0.18;
            px[o + 3] = 0.125;
        }
        for (k, v) in vals.iter().enumerate() {
            for lane in 0..3 {
                let o = (1 + k * 3 + lane) * 4;
                px[o + lane] = *v as f32;
            }
        }
    }
    // profile selection, intent, normalization, blue mapping
    case_state(br, ext, id, "colorin", c)?;
    if let Some(J::Arr(a)) = c.get("blue_mapping") {
        if let Some(J::Bool(b)) = a.first() {
            br.set_param(id, "colorin", "blue_mapping", *b as i32 as f64).ok();
        }
    }
    // late-correction sweeps (the CPU blue mapping and proper paths read it)
    let late_vals: Vec<bool> = match c.get("late_correction") {
        Some(J::Arr(a)) => a.iter().map(|v| v.as_f64() != 0.0).collect(),
        Some(J::Bool(b)) => vec![*b],
        _ => vec![false],
    };
    let norm_vals: Vec<f64> = match c.get("normalize") {
        Some(v) => v
            .sweep()
            .iter()
            .filter_map(|x| match x {
                J::Num(_) | J::Bool(_) => Some(x.as_f64()),
                J::Str(s) => enum_value("normalize", s),
                _ => None,
            })
            .collect(),
        None => match c.get("normalize_modes") {
            Some(v) => v
                .sweep()
                .iter()
                .filter_map(|x| enum_value("normalize", &x.as_str()))
                .collect(),
            None => vec![0.0],
        },
    };
    let mut any = 0usize;
    for late in &late_vals {
        for norm in &norm_vals {
            br.set_param(id, "colorin", "normalize", *norm).ok();
            unsafe {
                let d65 = [1.0, 1.0, 1.0, 1.0];
                let as_shot = [1.0, 1.0, 1.0, 1.0];
                (ext.set_late)(id, *late as i32, d65.as_ptr(), as_shot.as_ptr());
            }
            let cfg = DirectIn {
                w,
                h,
                buf_w: w,
                buf_h: h,
                in_channels: 4,
                in_datatype: 0,
                in_cst: 2, // colorin's input is camera RGB
                filters: 0,
                work_profile: 4,
                out_profile: 4,
                ..DirectIn::default()
            };
            let mut out = vec![0f32; (w * h * 4) as usize];
            let mut din = Desc::default();
            let mut dout = Desc::default();
            let cs = std::ffi::CString::new("colorin").unwrap();
            let rc = unsafe {
                (ext.process_ex)(id, cs.as_ptr() as *const u8, px.as_ptr() as *const u8, &cfg, out.as_mut_ptr() as *mut u8, out.len() * 4, &mut din, &mut dout, std::ptr::null_mut())
            };
            if rc != 0 {
                skipped.push(format!("colorin/{} [{late}/{norm}]: process failed: {}", c.name, last_error(ext)));
                continue;
            }
            let Some((hex, commit_note, x)) = commit_dump(ext, id, "colorin", &cfg) else {
                skipped.push(format!("colorin/{}: commit dump failed: {}", c.name, last_error(ext)));
                continue;
            };
            // the working-RGB leg, through the pipe's own Lab -> linear Rec.2020
            let mut rgb = vec![0f32; out.len()];
            let lab_ok = unsafe { (ext.lab_to_working)(id, out.as_ptr(), rgb.as_mut_ptr(), w, h, 4) } == 0;
            let tag = format!("late{}_norm{}", *late as i32, *norm as i64);
            let case = format!("synthetic__{}_{}", c.name, tag);
            let extra = format!(
                "\"working_profile\": \"linear Rec.2020 (DT_COLORSPACE_LIN_REC2020)\", \"working_profile_enum\": 4, \
                 \"module_iop_order\": {}, \"module_input_colorspace_enum\": {}, \"module_output_colorspace_enum\": {}, \
                 \"piece_enabled\": {}, \"process_cl_ready\": {}, \
                 \"input\": {{{}}}, \"output\": {{{}}}, \
                 \"late_correction\": {late}, \"normalize\": {norm}, \
                 \"image_exif_exposure_bias\": {}, \"image_exif_highlight_preservation\": {}, \
                 \"synthetic_note\": {}, \"in_margin\": 0, \"valid_interior\": 0, \
                 \"chain\": \"synthetic camera RGB -> colorin (Lab) -> working linear Rec.2020\"",
                x[2] as i32, x[3] as i32, x[4] as i32, x[5] > 0.5, x[6] > 0.5,
                desc_json(&din),
                desc_json(&dout),
                fbits(x[0]),
                fbits(x[1]),
                quote(&c.note)
            );
            let fix = Fix {
                module: "colorin".into(),
                version: *modver.get("colorin").unwrap(),
                image: "synthetic".into(),
                case: case.clone(),
                tap: "module process() directly (no pipe): colorin".into(),
                note: c.note.clone(),
                params: params_snapshot(br, id, "colorin"),
                commit: commit_note,
                hex,
                extra,
            };
            let inb: Vec<u8> = px.iter().flat_map(|v| v.to_le_bytes()).collect();
            let outb: Vec<u8> = out.iter().flat_map(|v| v.to_le_bytes()).collect();
            if verify {
                let (oi, oo) = (dir.join(format!("{case}.in.f32")), dir.join(format!("{case}.out.f32")));
                if oi.exists() && oo.exists() {
                    let ok = fs::read(&oi).unwrap() == inb && fs::read(&oo).unwrap() == outb;
                    det.push(format!("verify colorin {case}: {}", if ok { "IDENTICAL" } else { "DIFFERS" }));
                    if !ok {
                        return Err("changed on re-capture".into());
                    }
                    any += 1;
                }
                continue;
            }
            let mut files: Vec<(&str, Vec<u8>)> = vec![("in.f32", inb), ("out.f32", outb)];
            if lab_ok {
                files.push(("working-rec2020.f32", rgb.iter().flat_map(|v| v.to_le_bytes()).collect()));
            }
            write_fix(dir, &fix, &files);
            any += 1;
        }
    }
    if any == 0 {
        return Err("no colorin capture produced".into());
    }
    Ok(Some(any))
}

/// Recipes for plan cases that describe their probe instead of naming one. Every
/// one of these runs on the site-coded CFA ramp the dossiers specify, with the
/// case's own levels/crop/CFA; the ones whose pixel path the dossier calls
/// undefined are excluded here and reported instead.
fn recipe_for(mm: &str, c: &Case) -> Option<String> {
    match c.name.as_str() {
        // a site-coded ramp carries every level/divisor probe
        "black-white-extremes" | "each-level-endpoint" | "negative-and-zero-divisor" => {
            Some("2x2 site-coded Bayer ramp".into())
        }
        "flat-field-enum" | "gainmap-boundary" | "gainmap-rejected-metadata" => {
            Some("2x2 site-coded Bayer ramp".into())
        }
        "xtrans-odd-crop-phase" => Some("6x6 X-Trans site-coded ramp".into()),
        "pre-downsampled-rgb" => Some("linear RAW 4f".into()),
        "fractional-crop-phase-and-map-id" => Some("2x2 site-coded Bayer ramp".into()),
        "crop-max" => Some("2x2 site-coded Bayer ramp".into()),
        // temperature's arithmetic probes: the plan names the WB state and the
        // coefficient sweep, so the mosaic only has to carry distinct sites.
        "wb-extremes" | "each-gain-endpoint" | "preset-enum-states" => {
            Some("2x2 site-coded Bayer ramp".into())
        }
        // "Hold RAW pixels fixed. Save pre/post temperature ... and Lab/working
        // RGB at colorin": the pixels are a fixed ramp, the sweep is the preset.
        "wb-late-descriptor" => Some("2x2 site-coded Bayer ramp".into()),
        _ => {
            if c.get("raw_black_level_separate").is_some() || c.get("raw_white_point").is_some() {
                Some("2x2 site-coded Bayer ramp".into())
            } else {
                let _ = mm;
                None
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn capture_synthetic(
    br: &Bridge,
    ext: &Ext,
    mm: &str,
    c: &Case,
    work: &PathBuf,
    dir: &PathBuf,
    modver: &BTreeMap<String, u32>,
    verify: bool,
    det: &mut Vec<String>,
    skipped: &mut Vec<String>,
) -> Result<Option<usize>, String> {
    if mm == "colorin" {
        return capture_colorin(br, ext, c, work, dir, modver, verify, det, skipped);
    }
    let recipe = match c.get("synthetic").map(|v| v.as_str()) {
        Some(r) => r,
        None => match recipe_for(mm, c) {
            Some(r) => r,
            None => {
                if c.get("legacy_versions").is_some() {
                    return Err("legacy history blobs need the old packed params layout through legacy_params; not driven".into());
                }
                return Err("no synthetic recipe for this case".into());
            }
        },
    };
    let host = work.join("p415_host.dng");
    if !host.exists() {
        fs::copy(PathBuf::from(CORPUS).join("leica_m10.dng"), &host).map_err(|e| e.to_string())?;
        let _ = fs::remove_file(format!("{}.xmp", host.display()));
    }
    let id = br.load_image(&host.display().to_string()).map_err(|e| e.to_string())?;
    for m in MODULES {
        let cm = std::ffi::CString::new(m).unwrap();
        assert_eq!(unsafe { (ext.add)(id, cm.as_ptr() as *const u8) }, 0, "add {m}");
    }
    // the case's params first: a sweep expands to one capture per value
    let set = case_fields(mm, c)?;
    apply_fields(br, id, mm, &set)?;
    // Every plan sweep, keyed by plan field -> introspection field. A case varies
    // them one at a time, which is what the dossiers ask for.
    const SWEEPS: [(&str, &str); 27] = [
        ("flat_field_values", "flat_field"),
        ("flat_field", "flat_field"),
        ("mode", "mode"),
        ("mode_values", "mode"),
        ("combine", "combine"),
        ("candidating", "candidating"),
        ("recovery", "recovery"),
        ("strength", "strength"),
        ("noise_level", "noise_level"),
        ("iterations", "iterations"),
        ("scales", "scales"),
        ("solid_color", "solid_color"),
        ("demosaicing_method", "demosaicing_method"),
        ("green_eq", "green_eq"),
        ("color_smoothing", "color_smoothing"),
        ("cs_enabled", "cs_enabled"),
        ("preset_values", "preset"),
        // wb-late-descriptor sweeps as-shot / D65 / D65-late; nikon-corpus-presets
        // names the same five states. Both are the module's own `preset` field.
        ("presets", "preset"),
        ("late_correction", "$late"),
        ("request_raster", "$raster"),
        ("transpose", "$transpose"),
        ("normalize", "normalize"),
        ("blue_mapping", "blue_mapping"),
        // temperature's four gains: "each gain parameter at min and max
        // independently", which is one field at a time
        ("red", "red"),
        ("green", "green"),
        ("blue", "blue"),
        ("various", "various"),
    ];
    let mut variants: Vec<(String, Vec<(String, f64)>)> = vec![];
    for (plan_key, field) in SWEEPS {
        let Some(v) = c.get(plan_key) else { continue };
        // the four WB gains are the one family where a scalar is a *case* value
        // (wb-extremes sets all four at once, which case_fields already applies)
        // and an array is a sweep (each-gain-endpoint). Everything else keeps the
        // scalar-as-one-variant behaviour so the existing tags stay put.
        let gain = matches!(field, "red" | "green" | "blue" | "various");
        if gain && !matches!(v, J::Arr(_)) {
            continue;
        }
        for val in v.sweep() {
            let num = match &val {
                J::Num(_) | J::Bool(_) => val.as_f64(),
                J::Str(s) => match enum_value(field, s) {
                    Some(n) => n,
                    None => continue, // a named state this harness does not resolve
                },
                _ => continue,
            };
            let tag = format!("{}_{}", field.trim_start_matches('$'), slug(&val.as_str()));
            variants.push((tag, vec![(field.to_string(), num)]));
        }
    }
    if variants.is_empty() {
        variants.push(("base".into(), vec![]));
    }
    // gainmap-rejected-metadata: "alter one field per image from the positive
    // case". Each mutation becomes its own capture, tagged by the field it breaks.
    if let Some(muts) = c.get("mutations") {
        for m in muts.sweep() {
            let name = m.as_str();
            let Some(code) = gainmap_variant_code(&name) else { continue };
            variants.push((
                format!("map_{}", slug(&name)),
                vec![("$mapvariant".to_string(), code as f64)],
            ));
        }
    }
    // levels, crop and processed-maximum set the *input* descriptor, so they stay
    // in the combo dimension rather than the module's own params
    let mut black_sweep: Vec<[f64; 4]> = vec![[0.0; 4]];
    let mut white_sweep: Vec<f64> = vec![65535.0];
    let mut procmax_sweep: Vec<[f64; 4]> = vec![[-1.0; 4]];
    let four = |v: &J| -> Option<[f64; 4]> {
        let a = v.as_arr();
        if a.len() == 4 {
            Some([a[0].as_f64(), a[1].as_f64(), a[2].as_f64(), a[3].as_f64()])
        } else {
            None
        }
    };
    // "capture every introspection endpoint independently as well as combined
    // extremes": the min and the max sweeps both contribute, and the combination
    // loop below crosses them.
    let mut black_explicit = false;
    if let Some(v) = c.get("raw_black_level_separate_min").and_then(four) {
        black_sweep = vec![v];
        black_explicit = true;
    }
    if let Some(v) = c.get("raw_black_level_separate").and_then(four) {
        black_sweep = vec![v];
        black_explicit = true;
    }
    if let Some(v) = c.get("raw_black_level_separate_max").and_then(four) {
        if !black_explicit {
            black_sweep = vec![v];
        } else {
            black_sweep.push(v);
        }
    }
    let mut white_explicit = false;
    if let Some(J::Num(n)) = c.get("raw_white_point") {
        white_sweep = vec![*n];
        white_explicit = true;
    }
    if let Some(J::Num(n)) = c.get("raw_white_point_min") {
        white_sweep = vec![*n];
        white_explicit = true;
    }
    if let Some(J::Num(n)) = c.get("raw_white_point_max") {
        if !white_explicit {
            white_sweep = vec![*n];
        } else {
            white_sweep.push(*n);
        }
    }
    if let Some(J::Arr(a)) = c.get("processed_maximum") {
        if a.len() == 4 {
            procmax_sweep = vec![[a[0].as_f64(), a[1].as_f64(), a[2].as_f64(), a[3].as_f64()]];
        }
    }

    let cfa_names: Vec<String> = match c.get("cfa") {
        Some(J::Str(s)) => vec![s.clone()],
        Some(J::Arr(a)) => a.iter().map(|x| x.as_str()).collect(),
        _ => vec!["RGGB".into()],
    };
    let crops: Vec<[i64; 4]> = match c.get("crop") {
        Some(J::Arr(a)) if a.first().map(|x| matches!(x, J::Arr(_))).unwrap_or(false) => a
            .iter()
            .map(|x| {
                let v = x.nums();
                [v[0] as i64, v[1] as i64, v[2] as i64, v[3] as i64]
            })
            .collect(),
        Some(J::Arr(a)) if a.len() == 4 => {
            vec![[a[0].as_i64(), a[1].as_i64(), a[2].as_i64(), a[3].as_i64()]]
        }
        // crop-max names the four edges directly, as rawprepare's own fields
        _ => match (c.get("left"), c.get("top"), c.get("right"), c.get("bottom")) {
            (Some(l), Some(t), Some(r), Some(b)) => {
                vec![[l.as_i64(), t.as_i64(), r.as_i64(), b.as_i64()]]
            }
            _ => vec![[0, 0, 0, 0]],
        },
    };
    // The WB gains the case asks for. `wb`/`coefficients` are the whole vector;
    // otherwise the case's own red/green/blue/various scalars (wb-extremes sets all
    // four at once), and only then the identity. case_fields already applied those
    // scalars to the module, so reading them here keeps the loop from overwriting
    // them with the default.
    let wb_from = |keys: [&str; 4]| -> Option<[f32; 4]> {
        let mut out = [1.0f32; 4];
        let mut any = false;
        for (i, k) in keys.iter().enumerate() {
            if let Some(J::Num(n)) = c.get(k) {
                out[i] = *n as f32;
                any = true;
            }
        }
        any.then_some(out)
    };
    let wb: [f32; 4] = match c.get("wb").or_else(|| c.get("coefficients")).or_else(|| c.get("wb_metadata")) {
        Some(a) => {
            let v = a.nums();
            if v.len() == 4 {
                [v[0] as f32, v[1] as f32, v[2] as f32, v[3] as f32]
            } else {
                [1.0, 1.0, 1.0, 1.0]
            }
        }
        None => wb_from(["red", "green", "blue", "various"]).unwrap_or([1.0; 4]),
    };
    let clip = [1.0f32 / wb[0].max(1e-6), 1.0, 1.0f32 / wb[2].max(1e-6)];
    let (dw, dh) = match c.get("size") {
        Some(J::Arr(a)) if a.len() == 2 => (a[0].as_i64(), a[1].as_i64()),
        _ => match c.get("widths") {
            Some(J::Arr(a)) => (a[0].as_i64(), c.get("height").map(|v| v.as_i64()).unwrap_or(209)),
            // gain-map cases declare the sensor the map spans; the mosaic must be
            // that sensor, or "each map ends at full sensor right/bottom" is false
            _ => match c.get("synthetic_gainmaps").and_then(|g| g.get("sensor_size")) {
                Some(J::Arr(a)) if a.len() == 2 => (a[0].as_i64(), a[1].as_i64()),
                _ => (301, 203),
            },
        },
    };

    // the input-descriptor dimensions other than the CFA/crop phase, which the loop
    // below supplies. The module's own settings are the `variants`, so nothing is
    // swept twice.
    let mut combos: Vec<(String, Vec<(String, f64)>)> = vec![];
    {
        for black in &black_sweep {
            for white in &white_sweep {
                for pm in &procmax_sweep {
                    let mut tag = String::new();
                    let mut extra: Vec<(String, f64)> = vec![];
                    if black.iter().any(|b| *b != 0.0) {
                        tag.push_str(&format!(
                            "_b{}",
                            black.iter().map(|b| format!("{}", *b as i64)).collect::<Vec<_>>().join("m")
                        ));
                        for (i, b) in black.iter().enumerate() {
                            extra.push((format!("raw_black_level_separate[{i}]"), *b));
                        }
                    }
                    if (*white - 65535.0).abs() > 0.0 {
                        tag.push_str(&format!("_w{}", *white as i64));
                        extra.push(("raw_white_point".into(), *white));
                    }
                    if pm[0] >= 0.0 {
                        tag.push_str(&format!("_pm{}", pm[0] as i64));
                        extra.push(("$procmax".into(), pm[0]));
                    }
                    combos.push((tag, extra));
                }
            }
        }
    }

    let mut any: usize = 0;
    for (cfa, crop) in cfa_names.iter().flat_map(|c| crops.iter().map(move |cr| (c, cr))) {
        let Some((filters, xt)) = cfa_name(cfa) else {
            return Err(format!("CFA {cfa:?} is not a 2x2 Bayer phase or X-Trans"));
        };
        // dt_dev_prepare_piece_cfa() hands the module this descriptor's CFA, which is
        // the one a synthetic buffer actually carries.
        for (tag1, extra_base) in &combos {
            let tag0 = format!("{}_c{}{}{}{}{}", slug(cfa), crop[0], crop[1], crop[2], crop[3], tag1);
            for (vtag, variant) in &variants {
                eprintln!("[p415] {mm} {} {tag0} {vtag}", c.name);
                let mut all = extra_base.clone();
                all.extend(variant.clone());
                let procmax = all.iter().find(|(k, _)| k == "$procmax").map(|(_, v)| *v as f32);
                let ff = all.iter().find(|(k, _)| k == "flat_field").map(|(_, v)| *v as f64).unwrap_or(0.0);
                let wpoint = all.iter().find(|(k, _)| k == "raw_white_point").map(|(_, v)| *v as f64).unwrap_or(65535.0);
                let mut black = [0f64; 4];
                for (k, v) in &all {
                    if let Some(rest) = k.strip_prefix("raw_black_level_separate[") {
                        let idx: usize = rest.trim_end_matches(']').parse().unwrap_or(0);
                        if idx < 4 {
                            black[idx] = *v;
                        }
                    }
                }
                // the gain-map contract: the plan's positive set is one compatible map
                // per Bayer phase. EMBEDDED on a file with no OpcodeList2 (the Leica)
                // is the negative control and must leave apply_gainmaps false.
                let want_maps = ff > 0.0 && gainmap_spec(c).is_some();
                if ff > 0.0 && !want_maps {
                    continue;
                }
                // true monochrome (method 7) reads the image's mono flags, which a
                // synthetic Bayer mosaic does not carry: darktable's own dispatch is
                // then undefined on this descriptor. Reported, never run.
                if all.iter().any(|(k, v)| k == "demosaicing_method" && (*v as i64) == 7) {
                    skipped.push(format!(
                        "{mm}/{} [{tag0}/{vtag}]: true-mono demosaic reads the image's DT_IMAGE_MONOCHROME flags, which a synthetic Bayer mosaic cannot carry; darktable's own dispatch is undefined",
                        c.name
                    ));
                    continue;
                }
                let (px, mut desc, label) = match build_recipe(&recipe, dw, dh, filters, &xt, clip, c) {
                    Ok(v) => v,
                    Err(e) => return Err(e),
                };
                desc.filters = filters;
                desc.xtrans = xt;
                if desc.channels == 0 {
                    desc.channels = 1;
                }
                desc.raw_white_point = wpoint as u32;
                if let Some(pm) = procmax {
                    desc.processed_maximum = [pm; 4];
                }
                if want_maps {
                    // the plan's own map geometry and gain values, not a stand-in.
                    // gainmap-rejected-metadata mutates "one field per image from the
                    // positive gain-map case", so it reuses that same spec.
                    if let Some(spec) = gainmap_spec(c) {
                        // the plan says each map "ends at full sensor right/bottom,
                        // with one image and one map plane", so the sensor it must
                        // span is the buffer actually presented; the declared
                        // sensor_size is not used as a literal (it would disagree
                        // with the recipe's own dimensions) — noted in the JSON.
                        let sensor: Vec<f64> = vec![dw as f64, dh as f64];
                        let size: Vec<f64> = spec.get("size").map(|v| v.nums()).unwrap_or_else(|| vec![2.0, 2.0]);
                        let origin: Vec<f64> = spec.get("origin").map(|v| v.nums()).unwrap_or_else(|| vec![0.25, 0.25]);
                        let spacing: Vec<f64> = spec.get("spacing").map(|v| v.nums()).unwrap_or_else(|| vec![0.25, 0.25]);
                        let pts_h = size[0] as i32;
                        let pts_v = size[1] as i32;
                        let blocks: Vec<Vec<f64>> = spec
                            .get("values")
                            .map(|v| v.as_arr().iter().map(|b| b.nums()).collect())
                            .unwrap_or_else(|| vec![vec![1.0, 1.0, 1.0, 1.0]; 4]);
                        let n = blocks.len().min(4) as i32;
                        let cnt = (pts_h * pts_v) as usize;
                        let mut vals = vec![0f32; (n as usize) * cnt];
                        for (f, b) in blocks.iter().take(n as usize).enumerate() {
                            for k in 0..cnt {
                                vals[f * cnt + k] = *b.get(k).unwrap_or(&1.0) as f32;
                            }
                        }
                        let variant = all
                            .iter()
                            .find(|(k, _)| k == "$mapvariant")
                            .map(|(_, v)| *v as i32)
                            .unwrap_or(0);
                        let rc = unsafe {
                            (ext.set_gainmaps)(
                                id, n, sensor[0] as i32, sensor[1] as i32, pts_h, pts_v,
                                spacing[0], spacing[1], origin[0], origin[1], vals.as_ptr(), variant,
                            )
                        };
                        if rc != 0 {
                            return Err(format!("gain-map injection failed: {}", last_error(ext)));
                        }
                    }
                }
                // the case's own input-descriptor state on the two stages that own it:
                // rawprepare (crop, levels, gain maps) and temperature (WB)
                for (k, v) in [("left", crop[0]), ("top", crop[1]), ("right", crop[2]), ("bottom", crop[3])] {
                    br.set_param(id, "rawprepare", k, v as f64).ok();
                }
                for i in 0..4 {
                    br.set_param(id, "rawprepare", &format!("raw_black_level_separate[{i}]"), black[i]).ok();
                }
                br.set_param(id, "rawprepare", "raw_white_point", wpoint).ok();
                br.set_param(id, "rawprepare", "flat_field", ff).ok();
                br.set_param(id, "temperature", "preset", 2.0).ok();
                for (k, v) in ["red", "green", "blue", "various"].iter().zip(wb) {
                    br.set_param(id, "temperature", k, v as f64).ok();
                }
                // ---- the RAW-side chain, up to and including the module under test.
                // rawprepare -> temperature always run (they are what the module's
                // input descriptor must reflect); the module's own pair is the fixture.
                let mut in_px = px.clone();
                let mut in_desc = desc;
                let mut cur_w = dw;
                let mut cur_h = dh;
                let mut cur_filters = filters;
                let mut cur_xt = xt;
                let mut cur_procmax = desc.processed_maximum;
                let mut cur_black = 0u32;
                let mut cur_white = wpoint as u32;
                let mut module_in: Option<(Vec<f32>, Desc)> = None;
                let mut module_out: Option<(Vec<f32>, Desc)> = None;
                let mut module_cfg = DirectIn::default();
                for step in ["rawprepare", "temperature", "highlights", "demosaic", "colorin"] {
                    let cfg = DirectIn {
                        w: cur_w as i32,
                        h: cur_h as i32,
                        buf_w: cur_w as i32,
                        buf_h: cur_h as i32,
                        in_channels: in_desc.channels.max(1),
                        in_datatype: in_desc.datatype,
                        filters: cur_filters,
                        xtrans: cur_xt,
                        processed_maximum: cur_procmax,
                        temperature_enabled: if step == "temperature" { 1 } else { in_desc.temperature_enabled },
                        temperature_coeffs: if step == "temperature" { wb } else { in_desc.temperature_coeffs },
                        raw_black_level: cur_black,
                        raw_white_point: cur_white,
                        in_cst: in_desc.cst,
                        // the pipe asks each module for its own input region: rawprepare
                        // crops (modify_roi_out), the neighbourhood modules expand
                        derive_roi: match step {
                            "rawprepare" => 2,
                            "demosaic" | "highlights" => 1,
                            _ => 0,
                        },
                        ..DirectIn::default()
                    };
                    // the module's own variant fields apply to it alone
                    if step == mm {
                        for (k, v) in &all {
                            match k.as_str() {
                                "$late" => unsafe {
                                    let late = *v != 0.0;
                                    let d65 = [1.0, 1.0, 1.0, 1.0];
                                    let as_shot = [1.0, 1.0, 1.0, 1.0];
                                    (ext.set_late)(id, late as i32, d65.as_ptr(), as_shot.as_ptr());
                                },
                                k2 if k2.starts_with('$') => {}
                                _ => {
                                    br.set_param(id, mm, k, *v).ok();
                                }
                            }
                        }
                        if let Err(e) = case_state(br, ext, id, mm, c) {
                            return Err(e);
                        }
                    }
                    let mut o = vec![0f32; (cur_w * cur_h * 4) as usize];
                    let mut dout = Desc::default();
                    let mut roi = [0i32; 10];
                    let cs = std::ffi::CString::new(step).unwrap();
                    if std::env::var_os("P415_TRACE").is_some() {
                        eprintln!("[p415] {mm} {} {tag0} {vtag} -> {step} {cur_w}x{cur_h}", c.name);
                    }
                    let rc = unsafe {
                        (ext.process_ex)(id, cs.as_ptr() as *const u8, in_px.as_ptr() as *const u8, &cfg, o.as_mut_ptr() as *mut u8, o.len() * 4, std::ptr::null_mut(), &mut dout, roi.as_mut_ptr())
                    };
                    if rc != 0 {
                        return Err(format!("{step} process: {}", last_error(ext)));
                    }
                    if step == mm {
                        module_in = Some((in_px.clone(), in_desc));
                        module_out = Some((o.clone(), dout));
                        module_cfg = cfg;
                        break;
                    }
                    // feed the next step
                    in_px = o;
                    in_desc = dout;
                    cur_w = dout.width as i64;
                    cur_h = dout.height as i64;
                    cur_filters = dout.filters;
                    cur_xt = dout.xtrans;
                    cur_procmax = dout.processed_maximum;
                    cur_black = dout.raw_black_level;
                    cur_white = dout.raw_white_point;
                }
                let (Some((in_px, in_desc)), Some((out_px, out_desc))) = (module_in, module_out) else {
                    return Err(format!("{mm} is not on the synthetic chain this harness drives"));
                };
                let npx = (out_desc.width * out_desc.height) as usize;
                let Some((hex, commit_note, x)) = commit_dump(ext, id, mm, &module_cfg) else {
                    return Err(format!("commit dump: {}", last_error(ext)));
                };
                let case = format!("synthetic__{}_{}_{}", c.name, tag0, vtag);
                let extra = format!(
                    "\"working_profile\": \"linear Rec.2020 (DT_COLORSPACE_LIN_REC2020)\", \"working_profile_enum\": 4, \
                     \"module_iop_order\": {}, \"module_input_colorspace_enum\": {}, \"module_output_colorspace_enum\": {}, \
                     \"piece_enabled\": {}, \"process_cl_ready\": {}, \
                     \"input\": {{{}}}, \"output\": {{{}}}, {}, \
                     \"scale\": 1, \"image_exif_exposure_bias\": {}, \"image_exif_highlight_preservation\": {}, \
                     \"synthetic_note\": {}, \"in_margin\": 0, \"valid_interior\": 0, \
                     \"chain\": \"synthetic sensor mosaic -> rawprepare (crop, levels, phase) -> temperature (WB) -> {mm}\"",
                    x[2] as i32, x[3] as i32, x[4] as i32, x[5] > 0.5, x[6] > 0.5,
                    desc_json(&in_desc),
                    desc_json(&out_desc),
                    cfa_json(&out_desc),
                    fbits(x[0]),
                    fbits(x[1]),
                    quote(&format!("{recipe}; {label}; cfa {cfa}; {tag0}; {vtag}"))
                );
                let fix = Fix {
                    module: mm.into(),
                    version: *modver.get(mm).unwrap(),
                    image: "synthetic".into(),
                    case: case.clone(),
                    tap: format!("module process() directly (no pipe): {mm}"),
                    note: format!("{} | {recipe}: {label}", c.note),
                    params: params_snapshot(br, id, mm),
                    commit: commit_note,
                    hex,
                    extra,
                };
                let inb: Vec<u8> = in_px.iter().flat_map(|v| v.to_le_bytes()).collect();
                let outb: Vec<u8> = out_px.iter().take(npx * out_desc.channels.max(1) as usize).flat_map(|v| v.to_le_bytes()).collect();
                let in_sfx = if in_desc.datatype == 1 { "in.u16" } else { "in.f32" };
                let out_sfx = if out_desc.datatype == 1 { "out.u16" } else { "out.f32" };
                if verify {
                    let (oi, oo) = (dir.join(format!("{case}.{in_sfx}")), dir.join(format!("{case}.{out_sfx}")));
                    if !oi.exists() || !oo.exists() {
                        return Err("no stored fixture to verify".into());
                    }
                    let ok = fs::read(&oi).unwrap() == inb && fs::read(&oo).unwrap() == outb;
                    det.push(format!("verify {mm} {case}: {}", if ok { "IDENTICAL" } else { "DIFFERS" }));
                    if !ok {
                        return Err("changed on re-capture".into());
                    }
                    any += 1;
                    continue;
                }
                write_fix(dir, &fix, &[(in_sfx, inb), (out_sfx, outb)]);
                any += 1;
            }
        }
    }
    if any == 0 {
        return Err("no capture produced (every sweep variant was skipped)".into());
    }
    Ok(Some(any))
}

// ---------------- reload_defaults probes ----------------
fn reload_probes(
    br: &Bridge,
    ext: &Ext,
    images: &[Img],
    work: &PathBuf,
    notcaptured: &mut Vec<String>,
    _failed: &mut Vec<String>,
    only_case: Option<&str>,
) {
    let dir = PathBuf::from(ROOT).join("ports/fixtures/temperature");
    fs::create_dir_all(&dir).unwrap();
    let plan = load_plan("temperature");
    for c in &plan {
        if let Some(n) = only_case {
            if c.name != n {
                continue;
            }
        }
        // cases whose oracle is the module's own WB selection logic
        if !matches!(
            c.name.as_str(),
            "bogus-daylight-fallback" | "wb-preset-fallback-order" | "wb-validity-per-lane" | "preset-enum-states" | "nikon-corpus-presets"
        ) {
            continue;
        }
        for img in images {
            if !matches!(img.name.as_str(), "leica_m10" | "nikon_z6_2" | "canon_r6") {
                continue;
            }
            let ext_s = img.path.extension().unwrap().to_string_lossy().to_string();
            let copy = work.join(format!("p415_reload_{}.{ext_s}", img.name));
            let _ = fs::remove_file(format!("{}.xmp", copy.display()));
            if fs::copy(&img.path, &copy).is_err() {
                continue;
            }
            let Ok(id) = br.load_image(&copy.display().to_string()) else { continue };
            let cm = std::ffi::CString::new("temperature").unwrap();
            assert_eq!(unsafe { (ext.add)(id, cm.as_ptr() as *const u8) }, 0);
            let mut params = vec![0u8; 4096];
            let mut chroma = [0f64; 13];
            let mut flags = [0f32; 2];
            let rc = unsafe {
                (ext.reload)(id, cm.as_ptr() as *const u8, params.as_mut_ptr(), params.len() as i32, chroma.as_mut_ptr(), 13, flags.as_mut_ptr())
            };
            if rc != 0 {
                notcaptured.push(format!("temperature/{} [{}]: reload_defaults probe: {}", c.name, img.name, last_error(ext)));
                continue;
            }
            let case = format!("{}__reload_{}", img.name, c.name);
            let json = format!(
                "{{\"module\": \"temperature\", \"probe\": \"reload_defaults\", \"image\": \"{}\", \"case\": {}, \
                 \"note\": {}, \"default_enabled\": {}, \"hide_enable_button\": {}, \"params_hex\": \"{}\", \
                 \"chroma\": {{\"wb_coeffs\": [{}, {}, {}, {}], \"D65coeffs\": [{}, {}, {}, {}], \
                 \"as_shot\": [{}, {}, {}, {}], \"late_correction\": {}}}}}\n",
                img.name,
                quote(&case),
                quote(&c.note),
                flags[0],
                flags[1],
                params.iter().take(20).map(|b| format!("{b:02x}")).collect::<String>(),
                fbits(chroma[0] as f32), fbits(chroma[1] as f32), fbits(chroma[2] as f32), fbits(chroma[3] as f32),
                fbits(chroma[4] as f32), fbits(chroma[5] as f32), fbits(chroma[6] as f32), fbits(chroma[7] as f32),
                fbits(chroma[8] as f32), fbits(chroma[9] as f32), fbits(chroma[10] as f32), fbits(chroma[11] as f32),
                chroma[12]
            );
            fs::write(dir.join(format!("{case}.json")), &json).unwrap();
        }
    }
}
