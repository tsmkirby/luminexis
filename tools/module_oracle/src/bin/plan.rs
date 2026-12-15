//! P4-04: generic plan-driven oracle capture for AgX, Filmic rgb and Base curve.
//!
//! usage: plan <image|synthetic|verify> [module ...] [--case NAME]
//!
//! Reads docs/ports/<module>-fixtures.json and writes ports/fixtures/<module>/.
//! Two capture paths, both through darktable's own code:
//!   * image cases (plain params) run inside the real export pipe: the module is
//!     added to the history and the buffers are taken with `pre:<op>` taps at
//!     Fit 512, exactly like p108 did;
//!   * synthetic cases ($pixels / $image) feed the module's CPU `process()` a
//!     caller-owned buffer (dtbridge `dtb_process_direct`), with the ROI scale,
//!     piece scale and full-buffer size the plan asks for. OpenCL is disabled in
//!     both paths.
#[path = "../sha.rs"]
mod sha;
use dt_bridge::Bridge;
use sha::sha256_bytes;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;

const ROOT: &str = r"C:\Dev\LUMINEXIS";
// P4-15: the Leica lives in the S3 spike fixtures, not the scratchpad it was downloaded to.
// Same file: SHA-256 26be5e06dfb53a2938dab3ca8f06024533a9c0dd0c652938f39eb48bc325f95e, which is
// checked at startup below so P4-04's provenance claim stays true rather than assumed.
const LEICA: &str = r"C:\Dev\LUMINEXIS\spikes\s3_oracle\fixtures\leica_m10.dng";
const LEICA_SHA256: &str = "26be5e06dfb53a2938dab3ca8f06024533a9c0dd0c652938f39eb48bc325f95e";
const Z62: &str = "C:\\Dev\\LUMINEXIS_data\\corpus\\nikon\\Nikon_-_Z_6_2_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF";
const FIT: i32 = 512;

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
            J::Bool(b) => {
                if *b {
                    1.0
                } else {
                    0.0
                }
            }
            _ => panic!("not a number: {self:?}"),
        }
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
                        // keep UTF-8 multi-byte sequences intact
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

// ---------------- extra shim symbols (S6 crate is read-only) ----------------
#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryW(name: *const u16) -> *mut std::ffi::c_void;
    fn GetProcAddress(m: *mut std::ffi::c_void, n: *const u8) -> *mut std::ffi::c_void;
}
type DirectFn = unsafe extern "C" fn(i32, *const u8, *const f32, i32, i32, i32, i32, f32, f32, i32, i32, i32, i32, i32, *mut f32) -> i32;
type PInfoFn = unsafe extern "C" fn(*mut f32, i32);
type HookFn = unsafe extern "C" fn(*const u8) -> i32;type CommitFn = unsafe extern "C" fn(i32, *const u8, *mut u8, i32, *mut f32, *mut f32, i32) -> i32;
type InfoFn = unsafe extern "C" fn(*const u8, *mut f32) -> i32;
type AddFn = unsafe extern "C" fn(i32, *const u8) -> i32;
type BiasFn = unsafe extern "C" fn(i32, f32, f32) -> i32;
struct Ext {
    process: DirectFn,
    commit: CommitFn,
    info: InfoFn,
    add: AddFn,
    bias: BiasFn,
    last: unsafe extern "C" fn() -> *const u8,
    hook: HookFn,
    pinfo: PInfoFn,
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
            process: std::mem::transmute(sym("dtb_process_direct")),
            commit: std::mem::transmute(sym("dtb_commit_dump")),
            info: std::mem::transmute(sym("dtb_module_info")),
            add: std::mem::transmute(sym("dtb_add_module")),
            bias: std::mem::transmute(sym("dtb_set_exif_bias")),
            last: std::mem::transmute(sym("dtb_last_error")),
            hook: std::mem::transmute(sym("dtb_hook_process")),
            pinfo: std::mem::transmute(sym("dtb_process_info")),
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
    // JSON has no non-finite numbers; these do occur (e.g. agx's toe fallback
    // coefficient at curve_gamma 0.01), so they are emitted as strings plus the
    // exact bit pattern.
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
fn bytes_of(buf: &[f32]) -> Vec<u8> {
    buf.iter().flat_map(|x| x.to_le_bytes()).collect()
}

/// RGB lanes only (lane 3 excluded). filmicrgb's CPU process() has no final alpha
/// copy (dossier §GPU and compiler evidence), so its lane 3 carries whatever the
/// scratch buffer held: reproducible within a process, not across processes.
fn bytes_of_rgb(buf: &[f32]) -> Vec<u8> {
    let mut o = Vec::with_capacity(buf.len() / 4 * 12);
    for p in buf.chunks(4) {
        for c in 0..3 {
            o.extend_from_slice(&p[c].to_le_bytes());
        }
    }
    o
}

/// Bytes as written to `<case>.out.f32` and compared against it. filmicrgb's CPU
/// path has no final alpha copy and its chroma path propagates lane 3 without a
/// defined value (verified: two renders of the same input differ in lane 3 by
/// ~1e-10 while lanes 0..2 are bit-identical), so lane 3 is zeroed in every
/// filmicrgb fixture and flagged in its JSON.
fn out_bytes(module: &str, buf: &[f32]) -> Vec<u8> {
    if module != "filmicrgb" {
        return bytes_of(buf);
    }
    let mut v = buf.to_vec();
    for p in v.chunks_mut(4) {
        p[3] = 0.0;
    }
    bytes_of(&v)
}


fn lane3(buf: &[f32]) -> Vec<f32> {
    buf.chunks(4).map(|p| p[3]).collect()
}

fn f32s(d: &[u8]) -> Vec<f32> {
    d.chunks(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}
/// Raw commit-data bytes for the JSON.
/// basecurve's commit data is 262192 B, of which 65536 f32 are the LUT (written
/// to `<case>.lut.f32` instead) and the first member is a heap pointer that is
/// reallocated per commit. So the hex carries only the non-LUT, non-pointer
/// fields: bytes 8..16 and 262160..262192.
fn hex_of(module: &str, d: &[u8]) -> String {
    let h = |s: &[u8]| s.iter().map(|b| format!("{b:02x}")).collect::<String>();
    if module == "basecurve" {
        format!("{}|{}", h(&d[8..16]), h(&d[262160..262192]))
    } else {
        h(d)
    }
}

fn i32at(d: &[u8], off: usize) -> i32 {
    i32::from_le_bytes([d[off], d[off + 1], d[off + 2], d[off + 3]])
}

// ---------------- plan model ----------------
struct Case {
    name: String,
    params: Vec<(String, J)>,
    note: String,
}

struct Plan {
    defaults: Vec<(String, J)>,
    cases: Vec<Case>,
}

fn load_plan(module: &str) -> Plan {
    let p = PathBuf::from(ROOT).join(format!("docs/ports/{module}-fixtures.json"));
    let j = parse_json(&fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display())));
    let mut defaults = vec![];
    let mut cases = vec![];
    for c in j.as_arr() {
        let name = c.get("case").unwrap().as_str();
        let note = c.get("note").map(|n| n.as_str()).unwrap_or_default();
        let params: Vec<(String, J)> = match c.get("params") {
            Some(J::Obj(v)) => v.clone(),
            _ => vec![],
        };
        if name == "defaults" {
            defaults = params.iter().filter(|(k, _)| !k.starts_with('$')).cloned().collect();
        }
        cases.push(Case { name, params, note });
    }
    Plan { defaults, cases }
}

/// Plan field name -> introspection field names (arrays expand, booleans become 0/1).
fn expand(name: &str, v: &J) -> Vec<(String, f64)> {
    match (name, v) {
        ("basecurve", J::Arr(chs)) => {
            let mut out = vec![];
            for (ch, nodes) in chs.iter().enumerate() {
                for (i, node) in nodes.as_arr().iter().enumerate() {
                    let xy = node.as_arr();
                    out.push((format!("basecurve[{ch}][{i}].x"), xy[0].as_f64()));
                    out.push((format!("basecurve[{ch}][{i}].y"), xy[1].as_f64()));
                }
            }
            out
        }
        ("basecurve_nodes", J::Arr(a)) | ("basecurve_type", J::Arr(a)) => a
            .iter()
            .enumerate()
            .map(|(i, x)| (format!("{name}[{i}]"), x.as_f64()))
            .collect(),
        (_, J::Bool(b)) => vec![(name.to_string(), if *b { 1.0 } else { 0.0 })],
        (_, J::Num(n)) => vec![(name.to_string(), *n)],
        (_, other) => panic!("unsupported param {name} = {other:?}"),
    }
}

/// Which params cannot be honoured by this harness, and why. `$` keys only.
fn unsupported_special(c: &Case) -> Option<String> {
    const OK: [&str; 12] = [
        "$pixels", "$image", "$width", "$height", "$clippedCount", "$outputProfile", "$roi",
        "$backend", "$workProfile", "$pipe", "$tiling", "$showMask",
    ];
    for (k, _) in &c.params {
        if k.starts_with('$') && !OK.contains(&k.as_str()) {
            return Some(format!("{k} needs history migration / preset or GUI state this harness does not drive"));
        }
    }
    // keys that are in the accepted set but still need machinery we do not have
    let has = |k: &str| c.params.iter().any(|(n, _)| n == k);
    if has("$tiling") {
        return Some("$tiling needs the scheduler's scanline grid; not driven".into());
    }
    if has("$showMask") {
        return Some("$showMask needs gui_attached and the mask-view GUI branch".into());
    }
    None
}

fn is_synthetic(c: &Case) -> bool {
    // $pixels and $image choose the input buffer outright; a lone $backend is a
    // params-only diagnostic, which the dossier says runs on the default `ramp`
    // buffer. Everything else is a plain param case and goes through the pipe.
    c.params.iter().any(|(k, _)| k == "$pixels" || k == "$image" || k == "$backend")
}

/// Cases whose *params* make darktable's own code undefined. These are reported,
/// never run: basecurve's commit reads `basecurve[0][nodes-1]` for the power fit,
/// so 0 or 1 node walks off the array (dossier §LUT and numerics).
fn undefined_by_params(module: &str, plan: &Plan, c: &Case) -> Option<String> {
    if module != "basecurve" {
        return None;
    }
    let mut nodes = 0f64;
    for (k, v) in plan.defaults.iter().chain(c.params.iter()) {
        if k == "basecurve_nodes" {
            if let J::Arr(a) = v {
                nodes = a.first().map(|x| x.as_f64()).unwrap_or(0.0);
            }
        }
    }
    if nodes < 2.0 {
        return Some(format!(
            "basecurve_nodes[0] = {nodes}: the commit extrapolator reads basecurve[0][nodes-1], so the complete commit is undefined below 2 nodes"
        ));
    }
    None
}

fn profile_enum(name: &str) -> i32 {
    match name {
        "sRGB" => 1,
        "Adobe RGB" | "Adobe RGB (compatible)" => 2,
        // darktable 5.6.2 has no "linear sRGB" profile; linear Rec709 is the
        // linear-TRC profile with sRGB/Rec709 primaries (colorspaces.c:1497)
        "linear sRGB" | "linear Rec.709" | "linear Rec709 RGB" => 3,
        "linear Rec.2020" | "linear Rec2020 RGB" => 4,
        "Display P3" => 26,
        _ => -1,
    }
}

/// (work_profile_enum, output_profile_enum) for one synthetic case.
/// -1 means "the pipe's own", -2 means "none at all".
/// The real export pipe (`dtb_render_filter`) installs linear Rec.2020 as its
/// *output* profile, so that is the default here too: filmicrgb gamut-maps
/// against it and would otherwise differ from the pipe.
fn profiles(c: &Case) -> (i32, i32) {
    let get = |k: &str| c.params.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone());
    let work = match get("$workProfile") {
        None => -1,
        Some(J::Null) => -2,
        Some(v) => {
            let e = profile_enum(&v.as_str());
            assert!(e >= 0, "unknown $workProfile {:?}", v.as_str());
            e
        }
    };
    let outp = match get("$outputProfile") {
        None => 4,
        Some(J::Null) => -1,
        Some(v) => {
            let e = profile_enum(&v.as_str());
            assert!(e >= 0, "unknown $outputProfile {:?}", v.as_str());
            e
        }
    };
    (work, outp)
}

// ---------------- synthetic buffers (dossier §Fixture plan) ----------------
fn px_value(v: &J) -> f32 {
    match v {
        J::Num(n) => *n as f32,
        J::Str(s) => match s.as_str() {
            "NaN" => f32::NAN,
            "+Inf" => f32::INFINITY,
            "-Inf" => f32::NEG_INFINITY,
            other => other.parse().unwrap(),
        },
        J::Bool(b) => {
            if *b {
                1.0
            } else {
                0.0
            }
        }
        other => panic!("bad pixel {other:?}"),
    }
}

/// ramp: 257 x 4, v = f32(0.18 * 2^(-20 + x/8)) rounded from double.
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

/// highlights (filmic): RGB = (1+(x+3y)%19)/1024 * (1,.7,.3), a 9x9 patch of 8/4/1
/// colours in the middle, optionally only `clipped` of them.
fn highlights(w: usize, h: usize, clipped: Option<usize>) -> (i32, i32, Vec<f32>) {
    let mut px = vec![0f32; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let v = ((1 + (x + 3 * y) % 19) as f64 / 1024.0) as f32;
            let o = (y * w + x) * 4;
            px[o] = v;
            px[o + 1] = v * 0.7;
            px[o + 2] = v * 0.3;
            px[o + 3] = ((x + 3 * y) % 9) as f32 / 8.0;
        }
    }
    let (cx, cy) = (w / 2, h / 2);
    let mut placed = 0usize;
    for y in cy.saturating_sub(4)..(cy + 5).min(h) {
        for x in cx.saturating_sub(4)..(cx + 5).min(w) {
            if let Some(n) = clipped {
                if placed >= n {
                    continue;
                }
                placed += 1;
            }
            let col = match (x + y) % 3 {
                0 => [8.0, 4.0, 1.0],
                1 => [1.0, 8.0, 4.0],
                _ => [4.0, 1.0, 8.0],
            };
            let o = (y * w + x) * 4;
            px[o..o + 3].copy_from_slice(&col);
        }
    }
    (w as i32, h as i32, px)
}

/// pyramid (base curve fusion): base RGB = ((x+2y)%37+1)/160 * (1,.6,.3), x24 on
/// the right half, two hot spots at (1,1) and (w-2,h-2).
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

// ---------------- commit_data naming (byte offsets from the s4 DWARF) ----------------
fn name_data(module: &str, d: &[u8]) -> String {
    let f = f32s(d);
    let fl = |i: usize| fbits(f[i]);
    let mut s = String::from("{");
    match module {
        "agx" => {
            // dt_iop_agx_data_t = tone_mapping_params_t (124) + primaries_params_t (60)
            let _ = write!(s, "\"tone_mapping.black_relative_ev\": {}, \"tone_mapping.white_relative_ev\": {}, \"tone_mapping.range_in_ev\": {}, \"tone_mapping.curve_gamma\": {}, \"tone_mapping.pivot_x\": {}, \"tone_mapping.pivot_y\": {}, \"tone_mapping.target_black\": {}, \"tone_mapping.toe_power\": {}, \"tone_mapping.toe_transition_x\": {}, \"tone_mapping.toe_transition_y\": {}, \"tone_mapping.toe_scale\": {}, \"tone_mapping.need_convex_toe\": {}, \"tone_mapping.toe_fallback_coefficient\": {}, \"tone_mapping.toe_fallback_power\": {}, \"tone_mapping.slope\": {}, \"tone_mapping.intercept\": {}, \"tone_mapping.target_white\": {}, \"tone_mapping.shoulder_power\": {}, \"tone_mapping.shoulder_transition_x\": {}, \"tone_mapping.shoulder_transition_y\": {}, \"tone_mapping.shoulder_scale\": {}, \"tone_mapping.need_concave_shoulder\": {}, \"tone_mapping.shoulder_fallback_coefficient\": {}, \"tone_mapping.shoulder_fallback_power\": {}, \"tone_mapping.look_lift\": {}, \"tone_mapping.look_slope\": {}, \"tone_mapping.look_power\": {}, \"tone_mapping.look_saturation\": {}, \"tone_mapping.look_original_hue_mix_ratio\": {}, \"tone_mapping.look_tuned\": {}, \"tone_mapping.restore_hue\": {}, ",
                fl(0), fl(1), fl(2), fl(3), fl(4), fl(5), fl(6), fl(7), fl(8), fl(9), fl(10), fl(11), fl(12), fl(13), fl(14), fl(15), fl(16), fl(17), fl(18), fl(19), fl(20), fl(21), fl(22), fl(23), fl(24), fl(25), fl(26), fl(27), fl(28), fl(29), fl(30));
            // primaries start at byte 124 -> float index 31
            let _ = write!(s, "\"primaries.base_primaries\": {}, \"primaries.inset\": [{}, {}, {}], \"primaries.rotation\": [{}, {}, {}], \"primaries.master_outset_ratio\": {}, \"primaries.master_unrotation_ratio\": {}, \"primaries.outset\": [{}, {}, {}], \"primaries.unrotation\": [{}, {}, {}]",
                i32at(d, 124), fl(32), fl(33), fl(34), fl(35), fl(36), fl(37), fl(38), fl(39), fl(40), fl(41), fl(42), fl(43), fl(44), fl(45));
        }
        "filmicrgb" => {
            let _ = write!(s, "\"max_grad\": {}, \"white_source\": {}, \"grey_source\": {}, \"black_source\": {}, \"reconstruct_threshold\": {}, \"reconstruct_feather\": {}, \"reconstruct_bloom_vs_details\": {}, \"reconstruct_grey_vs_color\": {}, \"reconstruct_structure_vs_texture\": {}, \"normalize\": {}, \"dynamic_range\": {}, \"saturation\": {}, \"output_power\": {}, \"contrast\": {}, \"sigma_toe\": {}, \"sigma_shoulder\": {}, \"noise_level\": {}, \"preserve_color\": {}, \"version\": {}, \"spline_version\": {}, \"high_quality_reconstruction\": {}, ",
                fl(0), fl(1), fl(2), fl(3), fl(4), fl(5), fl(6), fl(7), fl(8), fl(9), fl(10), fl(11), fl(12), fl(13), fl(14), fl(15), fl(16), i32at(d, 68), i32at(d, 72), i32at(d, 76), i32at(d, 80));
            // spline at byte 128: M1..M5 (float[4]) then latitude/y/x/type
            let o = 128;
            let m = |k: usize| {
                let b = o + k * 16;
                format!("[{}, {}, {}, {}]", fbits(f32s(&d[b..b + 16])[0]), fbits(f32s(&d[b..b + 16])[1]), fbits(f32s(&d[b..b + 16])[2]), fbits(f32s(&d[b..b + 16])[3]))
            };
            let mut ys = vec![];
            for i in 0..5 {
                ys.push(fbits(f32s(&d[o + 88 + 4 * i..o + 92 + 4 * i])[0]));
            }
            let mut xs = vec![];
            for i in 0..5 {
                xs.push(fbits(f32s(&d[o + 108 + 4 * i..o + 112 + 4 * i])[0]));
            }
            let t0 = i32at(d, o + 128);
            let t1 = i32at(d, o + 132);
            let _ = write!(s, "\"spline.M1\": {}, \"spline.M2\": {}, \"spline.M3\": {}, \"spline.M4\": {}, \"spline.M5\": {}, \"spline.latitude_min\": {}, \"spline.latitude_max\": {}, \"spline.y\": [{}], \"spline.x\": [{}], \"spline.type\": [{}, {}], \"noise_distribution\": {}, \"enable_highlight_reconstruction\": {}",
                m(0), m(1), m(2), m(3), m(4), fl(20), fl(21), ys.join(", "), xs.join(", "), t0, t1, i32at(d, 272), i32at(d, 276));
        }
        "basecurve" => {
            let _ = write!(s, "\"curve_pointer\": \"excluded\", \"basecurve_type\": {}, \"basecurve_nodes\": {}, \"table\": \"see <case>.lut.f32 (65536 f32)\", \"unbounded_coeffs\": [{}, {}, {}], \"exposure_fusion\": {}, \"exposure_stops\": {}, \"exposure_bias\": {}, \"preserve_colors\": {}",
                i32at(d, 8), i32at(d, 12), fbits(f32s(&d[262160..262164])[0]), fbits(f32s(&d[262164..262168])[0]), fbits(f32s(&d[262168..262172])[0]),
                i32at(d, 262172), fbits(f32s(&d[262176..262180])[0]), fbits(f32s(&d[262180..262184])[0]), i32at(d, 262184));
        }
        _ => {}
    }
    s.push('}');
    s
}

/// plan field -> (byte offset in commit data, kind): checked to report clamping.
/// kind 0 = copied verbatim, 1 = int copied verbatim, 2 = derived by commit from
/// other params (auto gamma, old-spline contrast floor), 3 = primaries, which
/// commit zeroes when the adjustments are disabled or completely reversed.
fn committed_pairs(module: &str) -> &'static [(&'static str, usize, u8)] {
    match module {
        "agx" => &[
            ("range_black_relative_ev", 0, 0),
            ("range_white_relative_ev", 4, 0),
            ("curve_gamma", 12, 2),
            ("curve_pivot_x", 16, 0),
            ("curve_toe_power", 28, 0),
            ("curve_shoulder_power", 68, 0),
            ("look_lift", 96, 0),
            ("look_slope", 100, 0),
            ("look_saturation", 108, 0),
            ("look_original_hue_mix_ratio", 112, 0),
            ("base_primaries", 124, 1),
            ("red_inset", 128, 3),
            ("green_inset", 132, 3),
            ("blue_inset", 136, 3),
            ("red_rotation", 140, 3),
            ("green_rotation", 144, 3),
            ("blue_rotation", 148, 3),
            ("master_outset_ratio", 152, 3),
            ("master_unrotation_ratio", 156, 3),
            ("red_outset", 160, 3),
            ("green_outset", 164, 3),
            ("blue_outset", 168, 3),
            ("red_unrotation", 172, 3),
            ("green_unrotation", 176, 3),
            ("blue_unrotation", 180, 3),
        ],
        "filmicrgb" => &[
            // d->white_source and d->max_grad are never written by commit_params
            // (calloc'd to 0), so white_point_source is checked via dynamic_range.
            ("black_point_source", 12, 0),
            ("white_point_source", 40, 4),
            ("output_power", 48, 0),
            ("contrast", 52, 2),
            ("noise_level", 64, 0),
            ("preserve_color", 68, 1),
            ("version", 72, 1),
            ("spline_version", 76, 1),
            ("high_quality_reconstruction", 80, 1),
            ("enable_highlight_reconstruction", 276, 1),
        ],
        "basecurve" => &[
            ("basecurve_nodes", 12, 1),
            ("basecurve_type", 8, 1),
            ("exposure_fusion", 262172, 1),
            ("exposure_stops", 262176, 0),
            ("exposure_bias", 262180, 0),
            ("preserve_colors", 262184, 1),
        ],
        _ => &[],
    }
}

// ---------------- capture ----------------
struct Out {
    file: String,
    module: String,
    ver: u32,
    image: String,
    /// file stem: `<image>__<plan case>`
    stem: String,
    /// the plan's case name, written to the JSON as `case`
    case: String,
    w: i32,
    h: i32,
    fit: i32,
    tap: String,
    note: String,
    commit: String,
    hex: String,
    params: String,
    extra: String,
}

fn fbits_json(x: f32) -> String {
    fbits(x)
}

fn write_case(dir: &PathBuf, o: &Out, inp: &[f32], out: &[f32], lut: Option<&[f32]>) {
    let stem = &o.stem;
    let case = &o.case;
    // filmicrgb's CPU process() has no final alpha copy, so in the pipe run lane 3 of
    // its output is whatever the pipe's scratch buffer held. A fixture must be
    // reproducible, so that undefined lane is zeroed and flagged in the JSON. On the
    // synthetic path the output buffer is caller-zeroed and the input alpha is
    // well-defined, so lane 3 is real data there and is written as captured.
    let outv: Vec<f32> = if o.module == "filmicrgb" {
        let mut v = out.to_vec();
        for p in v.chunks_mut(4) {
            p[3] = 0.0;
        }
        v
    } else {
        out.to_vec()
    };
    fs::write(dir.join(format!("{stem}.in.f32")), bytes_of(inp)).unwrap();
    fs::write(dir.join(format!("{stem}.out.f32")), bytes_of(&outv)).unwrap();
    if let Some(l) = lut {
        fs::write(dir.join(format!("{stem}.lut.f32")), bytes_of(l)).unwrap();
    }
    let _ = o.file;
    let lane3_note = if o.module != "filmicrgb" {
        ", \"alpha_lane\": \"copied from the input by the module\""
    } else {
        ", \"alpha_lane\": \"zeroed in .out: filmicrgb's CPU process() has no final alpha copy and its chroma path leaves lane 3 undefined (dossier \\\"GPU and compiler evidence\\\"); compare RGB only\""
    };
    let json = format!(
        "{{\"module\": \"{}\", \"module_version\": {}, \"image\": \"{}\", \"case\": \"{case}\", \"w\": {}, \"h\": {}, \"fit\": {}, \"channels\": 4, \"layout\": \"RGBA f32 little-endian row-major, alpha unused\", \"tap\": \"{}\", \"backend\": \"CPU only (OpenCL disabled via --disable-opencl)\"{lane3_note}, \"note\": {}, {}, \"commit_data\": {}, \"commit_data_hex\": \"{}\", \"params\": {}}}\n",
        o.module, o.ver, o.image, o.w, o.h, o.fit, o.tap, quote(&o.note), o.extra, o.commit, o.hex, o.params
    );
    fs::write(dir.join(format!("{stem}.json")), json).unwrap();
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

fn apply_params(br: &Bridge, id: i32, module: &str, plan: &Plan, c: &Case) -> (Vec<(String, f64)>, Vec<(String, f64)>) {
    let mut want: Vec<(String, f64)> = vec![];
    for (k, v) in &plan.defaults {
        want.extend(expand(k, v));
    }
    for (k, v) in &c.params {
        if !k.starts_with('$') {
            want.extend(expand(k, v));
        }
    }
    // dedupe keeping the last occurrence (case overrides defaults)
    let mut idx: BTreeMap<&str, usize> = BTreeMap::new();
    let mut uniq: Vec<(String, f64)> = vec![];
    for (k, v) in &want {
        match idx.get(k.as_str()) {
            Some(&i) => uniq[i].1 = *v,
            None => {
                idx.insert(k, uniq.len());
                uniq.push((k.clone(), *v));
            }
        }
    }
    for (k, v) in &uniq {
        br.set_param(id, module, k, *v).unwrap_or_else(|e| panic!("{module}.{k}: {e}"));
    }
    let read = uniq
        .iter()
        .map(|(k, _)| (k.clone(), br.get_param(id, module, k).unwrap_or_else(|e| panic!("get {module}.{k}: {e}"))))
        .collect();
    (uniq, read)
}

fn check_readback(module: &str, case: &str, want: &[(String, f64)], got: &[(String, f64)], bad: &mut Vec<String>) {
    for ((k, w), (_, g)) in want.iter().zip(got) {
        let same = if k == "curve_pivot_x" || k.contains("pivot_y") {
            (*w - *g).abs() < 1e-3
        } else {
            (*w as f32 - *g as f32).abs() <= 1e-6 * (w.abs() as f32).max(1.0)
        };
        if !same {
            bad.push(format!("{module}/{case}: {k} requested {w} read back {g}"));
        }
    }
}

fn clamping(module: &str, case: &str, want: &[(String, f64)], data: &[u8], auto_gamma: bool, out: &mut Vec<String>) {
    let flag = |n: &str| want.iter().any(|(k, v)| k == n && *v != 0.0);
    let disable = flag("disable_primaries_adjustments");
    let reverse = flag("completely_reverse_primaries");
    for &(name, off, kind) in committed_pairs(module) {
        let Some((_, w)) = want.iter().find(|(k, _)| k == name) else { continue };
        if kind == 3 {
            // commit rewrites these: zeroed when the adjustments are disabled,
            // copied inbound->outbound when completely reversed
            let is_out = name.starts_with("red_out") || name.starts_with("green_out")
                || name.starts_with("blue_out") || name.starts_with("red_unrot")
                || name.starts_with("green_unrot") || name.starts_with("blue_unrot")
                || name.starts_with("master_");
            if disable || (reverse && is_out) {
                continue;
            }
        }
        if name == "curve_gamma" && auto_gamma {
            continue; // auto gamma derives it on purpose
        }
        let got = match kind {
            1 => i32at(data, off) as f64,
            // filmicrgb's white_point_source is only observable as
            // dynamic_range = white - black (d->white_source itself is never set)
            4 => f32s(&data[off..off + 4])[0] as f64 + f32s(&data[12..16])[0] as f64,
            _ => f32s(&data[off..off + 4])[0] as f64,
        };
        if (got as f32 - *w as f32).abs() > 1e-6 * (w.abs() as f32).max(1.0) {
            // kind 2 marks fields that commit derives from other values; report
            // them as derived rather than as a read-back mismatch
            let tag = if kind == 2 { "derived" } else { "clamped" };
            out.push(format!("{module}/{case}: {tag} {name} requested {w} committed {got}"));
        }
    }
}

fn json_num(x: f64) -> String {
    if x.is_nan() {
        "\"NaN\"".into()
    } else if x.is_infinite() {
        if x > 0.0 { "\"+Inf\"".into() } else { "\"-Inf\"".into() }
    } else {
        format!("{}", x as f32)
    }
}

fn params_json(read: &[(String, f64)]) -> String {
    let mut s = String::from("{");
    for (i, (k, v)) in read.iter().enumerate() {
        if i > 0 {
            s.push_str(", ");
        }
        let _ = write!(s, "\"{k}\": {}", json_num(*v));
    }
    s.push('}');
    s
}

/// (w, h, buffer, roi scale, iscale, x, y, full_w, full_h, fast) for a synthetic case.
struct Synth {
    w: i32,
    h: i32,
    px: Vec<f32>,
    scale: f32,
    iscale: f32,
    x: i32,
    y: i32,
    full_w: i32,
    full_h: i32,
    fast: bool,
    desc: String,
}

fn synth_input(c: &Case) -> Synth {
    let get = |k: &str| c.params.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone());
    let roi = get("$roi");
    let f = |k: &str, d: f32| roi.as_ref().and_then(|r| r.get(k)).map(|v| v.as_f64() as f32).unwrap_or(d);
    let i = |k: &str| roi.as_ref().and_then(|r| r.get(k)).map(|v| v.as_f64() as i32).unwrap_or(0);
    let (w, h, px, desc) = if let Some(J::Arr(px)) = get("$pixels") {
        // "$pixels: instead use the listed RGBA values as a single row"
        let w = px.len();
        let mut b = vec![0f32; w * 4];
        for (n, v) in px.iter().enumerate() {
            let rgba = v.as_arr();
            assert_eq!(rgba.len(), 4, "a $pixels entry must be RGBA");
            for k in 0..4 {
                b[n * 4 + k] = px_value(&rgba[k]);
            }
        }
        (w as i32, 1, b, format!("$pixels: one row of {w} RGBA values"))
    } else {
        let img = get("$image").map(|v| v.as_str()).unwrap_or_else(|| "ramp".into());
        let (dw, dh) = match img.as_str() {
            "highlights" => (193usize, 129usize),
            "pyramid" => (257usize, 193usize),
            _ => (257, 4),
        };
        let w = get("$width").map(|v| v.as_f64() as usize).unwrap_or(dw);
        let h = get("$height").map(|v| v.as_f64() as usize).unwrap_or(dh);
        let (w, h, b) = match img.as_str() {
            "highlights" => {
                let n = get("$clippedCount").map(|v| v.as_f64() as usize);
                highlights(w, h, n)
            }
            "pyramid" => pyramid(w, h),
            _ => ramp(),
        };
        (w, h, b, format!("$image {img:?} at {w}x{h}"))
    };
    Synth {
        w,
        h,
        px,
        scale: f("scale", 1.0),
        iscale: f("iscale", 1.0),
        x: i("x"),
        y: i("y"),
        full_w: roi.as_ref().and_then(|r| r.get("fullWidth")).map(|v| v.as_f64() as i32).unwrap_or(w),
        full_h: roi.as_ref().and_then(|r| r.get("fullHeight")).map(|v| v.as_f64() as i32).unwrap_or(h),
        fast: get("$pipe").map(|v| v.as_str() == "fast").unwrap_or(false),
        desc,
    }
}

/// Cases that darktable itself does not define for the given input: the dossiers
/// say to run these in an isolated process and record the status instead of
/// treating undefined output as parity data. basecurve's fusion border loops
/// assume adequate dimensions and its first reduction always targets level 1
/// (dossier §Exposure fusion and ROI); filmicrgb's mask-view needs a GUI.
fn needs_isolation(module: &str, c: &Case) -> bool {
    let _ = module;
    if let Some((_, v)) = c.params.iter().find(|(k, _)| k == "$backend") {
        return v.as_str().to_lowercase().contains("isolated");
    }
    c.name.starts_with("small-fusion-") || c.name == "fusion-tile-odd"
}

/// The tone mappers this harness captures sit next to each other in the pipe order
/// (basecurve 44, sigmoid 45.3, agx 45.5, filmicrgb 46). A sibling that is upstream
/// of the module under test would change its input, and for agx/filmicrgb the
/// default history has sigmoid enabled *before* them, which would hand them
/// display-referred data instead of the scene-linear input their dossiers specify.
/// So every capture disables the other three.
const SIBLINGS: [&str; 4] = ["agx", "filmicrgb", "basecurve", "sigmoid"];

fn isolate_siblings(br: &Bridge, id: i32, module: &str) {
    for s in SIBLINGS {
        if s != module {
            let _ = br.set_enabled(id, s, false);
        }
    }
}

/// The same isolation, but with the module under test switched on/off.
fn tap_isolated(br: &Bridge, id: i32, module: &str, on: bool, fit: i32, buf: &mut Vec<f32>) -> (i32, i32, Vec<f32>) {
    isolate_siblings(br, id, module);
    br.set_enabled(id, module, on).unwrap();
    let (w, h) = br.render_filter(id, fit, fit, Some(&format!("pre:{module}")), buf).unwrap();
    (w, h, buf[..(w * h * 4) as usize].to_vec())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mode = args.first().cloned().unwrap_or_else(|| "image".into());
    let only_case = args.iter().position(|a| a == "--case").map(|i| args[i + 1].clone());
    let only: Vec<String> = args
        .iter()
        .skip(1)
        .filter(|a| !a.starts_with("--") && !a.starts_with('$'))
        .filter(|a| Some(a.as_str()) != only_case.as_deref())
        .cloned()
        .collect();
    let modules: Vec<String> = if only.is_empty() {
        vec!["agx".into(), "filmicrgb".into(), "basecurve".into()]
    } else {
        only
    };

    let root = PathBuf::from(ROOT);
    let tool = root.join("tools/module_oracle");
    let work = tool.join("work");
    fs::create_dir_all(&work).unwrap();
    dt_bridge::prepend_dll_path(&[r"C:\Dev\LUMINEXIS\spikes\s4_dt_build\install\bin", r"C:\msys64\ucrt64\bin"]);

    let leica_b = fs::read(LEICA).unwrap();
    let z_b = fs::read(Z62).unwrap();
    let (hl0, hz0) = (sha256_bytes(&leica_b), sha256_bytes(&z_b));
    // P4-15: prove the repointed fixture is the same file P4-04 used, rather than trust the path.
    assert_eq!(hl0, LEICA_SHA256, "the Leica fixture is not the P4-04 input");
    println!("hash before leica {hl0}\nhash before z62 {hz0}");
    let images = [("leica_m10", "dng", leica_b), ("nikon_z6_2", "nef", z_b)];
    let mut copies = vec![];
    for (n, e, b) in &images {
        let p = work.join(format!("{n}.{e}"));
        let _ = fs::remove_file(format!("{}.xmp", p.display()));
        fs::write(&p, b).unwrap();
        copies.push(p);
    }

    let dll = tool.join("bin/dtbridge.dll");
    let mut br = Bridge::open(&dll).unwrap();
    br.init(
        r"C:\Dev\LUMINEXIS\spikes\s4_dt_build\install\share\darktable",
        &tool.join("dtcfg").display().to_string(),
        &tool.join("dtcache").display().to_string(),
    )
    .unwrap();
    let ext = load_ext(&dll.display().to_string());

    let mut report = String::new();
    let mut clamped: Vec<String> = vec![];
    let mut failed: Vec<String> = vec![];
    let skipped: Vec<String> = vec![];
    let mut planned: BTreeMap<String, usize> = BTreeMap::new();
    let mut captured: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut det: Vec<String> = vec![];
    for m in &modules {
        planned.insert(m.clone(), load_plan(m).cases.len());
        captured.insert(m.clone(), vec![]);
    }

    // module version / params size from darktable itself
    let mut modver: BTreeMap<String, u32> = BTreeMap::new();
    for m in &modules {
        let mut info = [0f32; 2];
        let cm = std::ffi::CString::new(m.as_str()).unwrap();
        assert_eq!(unsafe { (ext.info)(cm.as_ptr() as *const u8, info.as_mut_ptr()) }, 0, "module_info {m}");
        println!("{m}: introspection params_version {} size {}", info[0], info[1]);
        modver.insert(m.clone(), info[0] as u32);
    }

    if mode == "image" || mode == "verify" {
        for m in &modules {
            let plan = load_plan(m);
            let dir = root.join("ports/fixtures").join(m);
            fs::create_dir_all(&dir).unwrap();
            for ((iname, _, _), copy) in images.iter().zip(&copies) {
                let ext_s = copy.extension().unwrap().to_str().unwrap().to_string();
                let c2 = work.join(format!("{iname}_{m}_p404.{ext_s}"));
                fs::copy(copy, &c2).unwrap();
                let id = br.load_image(&c2.display().to_string()).unwrap();
                assert_eq!(unsafe { (ext.bias)(id, 0.0, 0.0) }, 0);
                let cm = std::ffi::CString::new(m.as_str()).unwrap();
                assert_eq!(unsafe { (ext.add)(id, cm.as_ptr() as *const u8) }, 0, "add_module {m}");
                let mut buf = vec![0f32; 1100 * 1100 * 4];
                let ver = *modver.get(m).unwrap();
                // isolate_siblings() runs inside every tap: agx and filmicrgb sit after
                // sigmoid in the default history, and would otherwise receive
                // display-referred rather than the scene-linear input their dossiers describe.
                isolate_siblings(&br, id, m);
                for c in &plan.cases {
                    if is_synthetic(c) {
                        continue;
                    }
                    if unsupported_special(c).is_some() || undefined_by_params(m, &plan, c).is_some() {
                        continue; // reported once, in the not-captured section
                    }
                    if let Some(n) = &only_case {
                        if &c.name != n {
                            continue;
                        }
                    }
                    let (want, read) = apply_params(&br, id, m, &plan, c);
                    let mut bad = vec![];
                    check_readback(m, &c.name, &want, &read, &mut bad);
                    if !bad.is_empty() {
                        failed.extend(bad);
                        continue;
                    }
                    // commit data from a scratch pipe (no profile needed by these commits)
                    let mut d = vec![0u8; match m.as_str() { "agx" => 184, "filmicrgb" => 320, _ => 262_192 }];
                    let mut x = vec![0f32; 8];
                    assert_eq!(
                        unsafe { (ext.commit)(id, cm.as_ptr() as *const u8, d.as_mut_ptr(), d.len() as i32, x.as_mut_ptr(), std::ptr::null_mut(), 0) },
                        0,
                        "commit_dump {m}"
                    );
                    let auto_gamma = want.iter().any(|(k, v)| k == "auto_gamma" && *v != 0.0);
                    clamping(m, &c.name, &want, &d, auto_gamma, &mut clamped);
                    let hex = hex_of(m, &d);
                    let lut = if m == "basecurve" { Some(f32s(&d[16..16 + 65536 * 4])) } else { None };
                    let tap = |on: bool, buf: &mut Vec<f32>| tap_isolated(&br, id, m, on, FIT, buf);
                    let (w, h, inp) = tap(false, &mut buf);
                    let (_, _, inp2) = tap(false, &mut buf);
                    let (w2, h2, out) = tap(true, &mut buf);
                    let (_, _, out2) = tap(true, &mut buf);
                    assert_eq!((w, h), (w2, h2));
                    let det_ok = bytes_of_rgb(&inp) == bytes_of_rgb(&inp2) && out_bytes(m, &out) == out_bytes(m, &out2);
                    if !det_ok {
                        failed.push(format!("{m}/{iname}/{}: repeat render differs", c.name));
                    }
                    if mode == "verify" {
                        let case = format!("{iname}__{}", c.name);
                        let old_in = fs::read(dir.join(format!("{case}.in.f32"))).unwrap();
                        let old_out = fs::read(dir.join(format!("{case}.out.f32"))).unwrap();
                        let ok = old_in == bytes_of(&inp) && old_out == out_bytes(m, &out);
                        det.push(format!("{m} {case} verify {}", if ok { "IDENTICAL" } else { "DIFFERS" }));
                        if !ok {
                            // keep the fresh bytes so a mismatch can be diagnosed
                            let pd = work.join("verify_probe");
                            fs::create_dir_all(&pd).unwrap();
                            fs::write(pd.join(format!("{m}_{case}_fresh.in.f32")), bytes_of(&inp)).unwrap();
                            fs::write(pd.join(format!("{m}_{case}_fresh.out.f32")), out_bytes(m, &out)).unwrap();
                            failed.push(format!("{m} {case} changed on re-capture"));
                        }
                        continue;
                    }
                    let extra = format!(
                        "\"working_profile\": \"linear Rec.2020 (DT_COLORSPACE_LIN_REC2020)\", \"working_profile_enum\": 4, \"module_iop_order\": {}, \"module_input_colorspace_enum\": {}, \"module_output_colorspace_enum\": {}, \"image_exif_exposure_bias\": {}, \"image_exif_highlight_preservation\": {}, \"roi_scale\": {}, \"iscale\": {}, \"sibling_tone_mappers\": \"sigmoid, agx, filmicrgb, basecurve all disabled except the one under test\"",
                        x[2] as i32, x[3] as i32, x[4] as i32, fbits(x[0]), fbits(x[1]), fbits_json(1.0), fbits_json(1.0)
                    );
                    let case = format!("{iname}__{}", c.name);
                    let o = Out {
                        file: dir.display().to_string(),
                        module: m.clone(),
                        ver,
                        image: iname.to_string(),
                        stem: case.clone(),
                        case: c.name.clone(),
                        w,
                        h,
                        fit: FIT,
                        tap: format!("pre:{m}"),
                        note: c.note.clone(),
                        commit: name_data(m, &d),
                        hex,
                        params: params_json(&read),
                        extra,
                    };
                    write_case(&dir, &o, &inp, &out, lut.as_deref());
                    println!("{m} {case}: {w}x{h} in={} out={}", inp.len(), out.len());
                    captured.get_mut(m).unwrap().push(c.name.clone());
                }
            }
        }
    }

    if mode == "full" {
        // Neighbourhood operators at native resolution: the same committed data as
        // a Fit-512 case, but on the whole frame (tiling off, single process call).
        // filmicrgb: highlight reconstruction on; basecurve: 2-exposure fusion.
        for m in &modules {
            let (case_name, fit) = if m == "filmicrgb" {
                ("enable_highlight_reconstruction-1", 0)
            } else if m == "basecurve" {
                ("norm-1-fusion-1", 0)
            } else {
                continue;
            };
            let plan = load_plan(m);
            let dir = root.join("ports/fixtures").join(m);
            fs::create_dir_all(&dir).unwrap();
            let cm = std::ffi::CString::new(m.as_str()).unwrap();
            for ((iname, _, _), copy) in images.iter().zip(&copies) {
                let ext_s = copy.extension().unwrap().to_str().unwrap().to_string();
                let c2 = work.join(format!("{iname}_{m}_p404.{ext_s}"));
                fs::copy(copy, &c2).unwrap();
                let id = br.load_image(&c2.display().to_string()).unwrap();
                assert_eq!(unsafe { (ext.bias)(id, 0.0, 0.0) }, 0);
                assert_eq!(unsafe { (ext.add)(id, cm.as_ptr() as *const u8) }, 0);
                let c = plan.cases.iter().find(|c| c.name == case_name).expect("case in plan");
                let (want, read) = apply_params(&br, id, m, &plan, c);
                let mut bad = vec![];
                check_readback(m, &c.name, &want, &read, &mut bad);
                assert!(bad.is_empty(), "{bad:?}");
                let mut d = vec![0u8; match m.as_str() { "agx" => 184, "filmicrgb" => 320, _ => 262_192 }];
                let mut x = vec![0f32; 8];
                assert_eq!(
                    unsafe { (ext.commit)(id, cm.as_ptr() as *const u8, d.as_mut_ptr(), d.len() as i32, x.as_mut_ptr(), std::ptr::null_mut(), 0) },
                    0
                );
                let auto_gamma = want.iter().any(|(k, v)| k == "auto_gamma" && *v != 0.0);
                clamping(m, &c.name, &want, &d, auto_gamma, &mut clamped);
                let hex = hex_of(m, &d);
                let lut = if m == "basecurve" { Some(f32s(&d[16..16 + 65536 * 4])) } else { None };
                // full resolution: two buffers the size of the whole RGBA frame
                let mut bi = vec![0f32; 6100 * 4100 * 4];
                let mut bo = vec![0f32; 6100 * 4100 * 4];
                let (w, h, inp) = tap_isolated(&br, id, m, false, 0, &mut bi);
                bi = vec![];
                let (w2, h2, out) = tap_isolated(&br, id, m, true, 0, &mut bo);
                let (w3, h3, out2) = tap_isolated(&br, id, m, true, 0, &mut bo);
                bo = vec![];
                assert_eq!((w, h), (w2, h2));
                assert_eq!((w, h), (w3, h3));
                if out != out2 {
                    failed.push(format!("{m}/{iname}/{case_name}: repeat full-resolution render differs"));
                }
                let case = format!("{iname}__{}_full", c.name);
                let extra = format!(
                    "\"working_profile\": \"the export pipe's work profile (colourin type_work = linear Rec.2020)\", \"working_profile_enum\": 4, \"module_iop_order\": {}, \"module_input_colorspace_enum\": {}, \"module_output_colorspace_enum\": {}, \"image_exif_exposure_bias\": {}, \"image_exif_highlight_preservation\": {}, \"roi_scale\": {}, \"iscale\": {}, \"full_resolution\": true",
                    x[2] as i32, x[3] as i32, x[4] as i32, fbits(x[0]), fbits(x[1]), fbits_json(1.0), fbits_json(1.0)
                );
                let o = Out {
                    file: dir.display().to_string(),
                    module: m.clone(),
                    ver: *modver.get(m).unwrap(),
                    image: iname.to_string(),
                    stem: case.clone(),
                    case: format!("{}_full", c.name),
                    w,
                    h,
                    fit: fit,
                    tap: format!("pre:{m}"),
                    note: format!("{} | native resolution (no Fit), neighbourhood path end-to-end", c.note),
                    commit: name_data(m, &d),
                    hex,
                    params: params_json(&read),
                    extra,
                };
                write_case(&dir, &o, &inp, &out, lut.as_deref());
                println!("{m} {case}: {w}x{h} ({} MB in)", inp.len() * 4 / 1_000_000);
                captured.get_mut(m).unwrap().push(c.name.clone());
            }
        }
    }

    if mode == "det" {
        // Determinism: 5 cases per module (3 image-path, 2 synthetic-path),
        // captured twice in this process and also compared against the bytes
        // already on disk from the earlier run.
        for m in &modules {
            let plan = load_plan(m);
            let dir = root.join("ports/fixtures").join(m);
            let ok_plain = |c: &&Case| {
                !is_synthetic(c) && unsupported_special(c).is_none() && undefined_by_params(m, &plan, c).is_none()
            };
            let ok_syn = |c: &&Case| {
                is_synthetic(c) && unsupported_special(c).is_none() && undefined_by_params(m, &plan, c).is_none()
            };
            let mut plain: Vec<&Case> = plan.cases.iter().filter(ok_plain).collect();
            let mut syn: Vec<&Case> = plan.cases.iter().filter(ok_syn).collect();
            plain.truncate(3);
            // prefer a $pixels case and an $image case for the synthetic half
            syn.sort_by_key(|c| if c.params.iter().any(|(k, _)| k == "$pixels") { 0 } else { 1 });
            syn.truncate(2);

            let cm = std::ffi::CString::new(m.as_str()).unwrap();
            for ((iname, _, _), copy) in images.iter().zip(&copies) {
                let ext_s = copy.extension().unwrap().to_str().unwrap().to_string();
                let c2 = work.join(format!("{iname}_{m}_p404det.{ext_s}"));
                fs::copy(copy, &c2).unwrap();
                let id = br.load_image(&c2.display().to_string()).unwrap();
                assert_eq!(unsafe { (ext.bias)(id, 0.0, 0.0) }, 0);
                assert_eq!(unsafe { (ext.add)(id, cm.as_ptr() as *const u8) }, 0);
                let mut buf = vec![0f32; 1100 * 1100 * 4];
                for c in &plain {
                    let (want, read) = apply_params(&br, id, m, &plan, c);
                    let mut bad = vec![];
                    check_readback(m, &c.name, &want, &read, &mut bad);
                    assert!(bad.is_empty(), "{bad:?}");
                    let tap = |on: bool, buf: &mut Vec<f32>| tap_isolated(&br, id, m, on, FIT, buf);
                    let (_, _, a_in) = tap(false, &mut buf);
                    let (_, _, a_out) = tap(true, &mut buf);
                    let (_, _, b_in) = tap(false, &mut buf);
                    let (_, _, b_out) = tap(true, &mut buf);
                    let stem = format!("{iname}__{}", c.name);
                    let disk_in = fs::read(dir.join(format!("{stem}.in.f32"))).unwrap_or_default();
                    let disk_out = fs::read(dir.join(format!("{stem}.out.f32"))).unwrap_or_default();
                    let in_same = bytes_of(&a_in) == bytes_of(&b_in);
                    let out_same = out_bytes(m, &a_out) == out_bytes(m, &b_out);
                    let disk_same = bytes_of(&a_in) == disk_in && out_bytes(m, &a_out) == disk_out;
                    let digest = sha256_bytes(&out_bytes(m, &a_out));
                    det.push(format!(
                        "det {m} {stem}: repeat in {} out {} | vs disk {} | sha256(out) {}",
                        if in_same { "identical" } else { "DIFFERS" },
                        if out_same { "identical" } else { "DIFFERS" },
                        if disk_same { "identical" } else { "DIFFERS" },
                        &digest[..16]
                    ));
                    if !in_same || !out_same || !disk_same {
                        failed.push(format!("{m}/{stem}: determinism check failed"));
                    }
                }
                for c in &syn {
                    let (want, read) = apply_params(&br, id, m, &plan, c);
                    let mut bad = vec![];
                    check_readback(m, &c.name, &want, &read, &mut bad);
                    assert!(bad.is_empty(), "{bad:?}");
                    let sy = synth_input(c);
                    let (work_profile, out_profile) = profiles(c);
                    let run = || {
                        let mut out = vec![0f32; sy.px.len()];
                        let rc = unsafe {
                            (ext.process)(id, cm.as_ptr() as *const u8, sy.px.as_ptr(), sy.w, sy.h, sy.x, sy.y, sy.scale, sy.iscale, sy.full_w, sy.full_h, work_profile, out_profile, sy.fast as i32, out.as_mut_ptr())
                        };
                        assert_eq!(rc, 0, "{m}/{}: {}", c.name, last_error(&ext));
                        out
                    };
                    let a = run();
                    let b = run();
                    let stem = format!("synthetic__{}", c.name);
                    let disk = fs::read(dir.join(format!("{stem}.out.f32"))).unwrap_or_default();
                    let same = out_bytes(m, &a) == out_bytes(m, &b);
                    let disk_same = out_bytes(m, &a) == disk;
                    let digest = sha256_bytes(&out_bytes(m, &a));
                    det.push(format!(
                        "det {m} {stem}: repeat {} | vs disk {} | sha256(out) {}",
                        if same { "identical" } else { "DIFFERS" },
                        if disk_same { "identical" } else { "DIFFERS" },
                        &digest[..16]
                    ));
                    if !same || !disk_same {
                        failed.push(format!("{m}/{stem}: determinism check failed"));
                    }
                }
            }
        }
    }

    if mode == "selftest" {
        // Prove the synthetic path is the same code path as the pipe: render the
        // module inside the real export pipe, then re-run the same committed
        // data on the pipe's own input buffer with dtb_process_direct at the
        // scale/iscale the pipe reported. The two outputs must be bit-identical.
        let mut buf = vec![0f32; 1100 * 1100 * 4];
        // hook every module first: the pipe copies so->process_plain into each
        // module instance when the develop is loaded, so this must come before
        // the first load_image
        for m in &modules {
            let cm = std::ffi::CString::new(m.as_str()).unwrap();
            assert_eq!(unsafe { (ext.hook)(cm.as_ptr() as *const u8) }, 0, "hook {m}");
        }
        for m in &modules {
            let plan = load_plan(m);
            let dir = root.join("ports/fixtures").join(m);
            fs::create_dir_all(&dir).unwrap();
            let cm = std::ffi::CString::new(m.as_str()).unwrap();
            for ((iname, _, _), copy) in images.iter().zip(&copies) {
                let ext_s = copy.extension().unwrap().to_str().unwrap().to_string();
                let c2 = work.join(format!("{iname}_{m}_p404.{ext_s}"));
                fs::copy(copy, &c2).unwrap();
                let id = br.load_image(&c2.display().to_string()).unwrap();
                assert_eq!(unsafe { (ext.bias)(id, 0.0, 0.0) }, 0);
                assert_eq!(unsafe { (ext.add)(id, cm.as_ptr() as *const u8) }, 0);
                let cases: Vec<&Case> = plan
                    .cases
                    .iter()
                    .filter(|c| {
                        !is_synthetic(c)
                            && unsupported_special(c).is_none()
                            && undefined_by_params(m, &plan, c).is_none()
                    })
                    .take(3)
                    .collect();
                for c in &cases {
                    let (want, read) = apply_params(&br, id, m, &plan, c);
                    let mut bad = vec![];
                    check_readback(m, &c.name, &want, &read, &mut bad);
                    assert!(bad.is_empty(), "{bad:?}");
                    let mut z = [0f32; 8];
                    unsafe { (ext.pinfo)(z.as_mut_ptr(), 1) };
                    let (w, h, inp) = tap_isolated(&br, id, m, false, FIT, &mut buf);
                    let (w2, h2, piped) = tap_isolated(&br, id, m, true, FIT, &mut buf);
                    unsafe { (ext.pinfo)(z.as_mut_ptr(), 0) };
                    assert_eq!((w, h), (w2, h2));
                    // one process() call per render; a disabled module is not called
                    assert_eq!(z[3], 1.0, "{m}: process() called {} times (tiling?)", z[3]);
                    let mut out = vec![0f32; inp.len()];
                    let rcx = unsafe {
                        // -1 work profile = the pipe's own; 4 = the export pipe's output profile
                        (ext.process)(id, cm.as_ptr() as *const u8, inp.as_ptr(), w, h, z[4] as i32, z[5] as i32, z[1], z[0], w, h, -1, 4, 0, out.as_mut_ptr())
                    };
                    assert_eq!(rcx, 0, "{m}: {iname}: {}", last_error(&ext));
                    let d: f32 = piped.iter().zip(&out).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
                    // RGB lanes must agree bit for bit; filmicrgb's lane 3 is never
                    // written by its CPU path, so it is reported, not asserted.
                    let same = bytes_of_rgb(&piped) == bytes_of_rgb(&out);
                    let lane3_same = lane3(&piped) == lane3(&out);
                    det.push(format!(
                        "selftest {m} {iname} {}: {w}x{h} roi_scale {:?} iscale {:?} direct-vs-pipe RGB {} max|d| {d:e} lane3 {}",
                        c.name, z[1], z[0],
                        if same { "BIT-IDENTICAL" } else { "DIFFERS" },
                        if lane3_same { "identical" } else { "differs (undefined in the CPU path)" }
                    ));
                    assert!(same, "{m} {}: direct process() differs from the pipe by {d:e}", c.name);
                }
            }
        }
    }

    if mode == "validate" {
        // Step 3 of the task: every case has .in/.out/.json; params read back equal
        // the requested values; the defaults case's version matches the dossier.
        for m in &modules {
            let plan = load_plan(m);
            let dir = root.join("ports/fixtures").join(m);
            let mut n_json = 0;
            let mut bad = 0;
            for img in ["leica_m10", "nikon_z6_2", "synthetic"] {
                for c in &plan.cases {
                    let stem = format!("{img}__{}", c.name);
                    let jp = dir.join(format!("{stem}.json"));
                    if !jp.exists() {
                        continue;
                    }
                    n_json += 1;
                    let txt = fs::read_to_string(&jp).unwrap();
                    let j = match std::panic::catch_unwind(|| parse_json(&txt)) {
                        Ok(j) => j,
                        Err(_) => {
                            failed.push(format!("{m} {stem}: JSON does not parse"));
                            bad += 1;
                            continue;
                        }
                    };
                    let w = j.get("w").unwrap().as_f64() as usize;
                    let h = j.get("h").unwrap().as_f64() as usize;
                    let want_bytes = w * h * 4 * 4;
                    for ext in ["in.f32", "out.f32"] {
                        let p = dir.join(format!("{stem}.{ext}"));
                        match fs::metadata(&p) {
                            Ok(md) if md.len() as usize == want_bytes => {}
                            Ok(md) => {
                                failed.push(format!("{m} {stem}.{ext}: {} bytes, expected {want_bytes}", md.len()));
                                bad += 1;
                            }
                            Err(_) => {
                                failed.push(format!("{m} {stem}.{ext}: missing"));
                                bad += 1;
                            }
                        }
                    }
                    // params read back == requested
                    let mut req: Vec<(String, f64)> = vec![];
                    for (k, v) in &plan.defaults {
                        req.extend(expand(k, v));
                    }
                    for (k, v) in &c.params {
                        if !k.starts_with('$') {
                            req.extend(expand(k, v));
                        }
                    }
                    // case values override defaults, as in apply_params
                    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
                    let mut deduped: Vec<(String, f64)> = vec![];
                    for (k, v) in req {
                        match seen.get(&k) {
                            Some(&i) => deduped[i].1 = v,
                            None => {
                                seen.insert(k.clone(), deduped.len());
                                deduped.push((k, v));
                            }
                        }
                    }
                    let req = deduped;
                    let pj = j.get("params").unwrap();
                    for (k, v) in &req {
                        match pj.get(k) {
                            Some(g) => {
                                let gv = match g {
                                    J::Num(n) => *n,
                                    J::Str(_) => f64::NAN,
                                    other => panic!("bad params value {other:?}"),
                                };
                                let same = if gv.is_nan() {
                                    v.is_nan()
                                } else {
                                    (gv as f32 - *v as f32).abs() <= 1e-6 * (v.abs() as f32).max(1.0)
                                };
                                if !same {
                                    failed.push(format!("{m} {stem}: param {k} requested {v} fixture {gv}"));
                                    bad += 1;
                                }
                            }
                            None => {
                                failed.push(format!("{m} {stem}: params has no {k}"));
                                bad += 1;
                            }
                        }
                    }
                    // the defaults case must carry the dossier's history version
                    if c.name == "defaults" {
                        let v = j.get("module_version").unwrap().as_f64() as u32;
                        let dossier = match m.as_str() {
                            "agx" => 7,
                            "filmicrgb" => 6,
                            _ => 6,
                        };
                        if v != dossier {
                            failed.push(format!("{m} {stem}: module_version {v} != dossier {dossier}"));
                            bad += 1;
                        }
                        det.push(format!("validate {m} defaults: module_version {v} (dossier {dossier})"));
                    }
                }
            }
            det.push(format!("validate {m}: {n_json} json files checked, {bad} problems"));
            println!("validate {m}: {n_json} json files, {bad} problems");
        }
    }

    if mode == "isolated" {
        // Each case that darktable leaves undefined runs in its own process: the
        // dossier asks for the status, not for parity data. A crash is a recorded
        // outcome, so no fixture is written for it.
        let exe = std::env::current_exe().unwrap();
        for m in &modules {
            let plan = load_plan(m);
            for c in &plan.cases {
                if !is_synthetic(c) || !needs_isolation(m, c) {
                    continue;
                }
                if let Some(n) = &only_case {
                    if &c.name != n {
                        continue;
                    }
                }
                let out = std::process::Command::new(&exe)
                    .args(["isolated_one", m, "--case", &c.name])
                    .output()
                    .expect("spawn child");
                let code = match out.status.code() {
                    Some(c) => format!("exit {c}"),
                    None => "killed by a signal (no exit code)".to_string(),
                };
                let wrote = root
                    .join("ports/fixtures")
                    .join(m)
                    .join(format!("synthetic__{}.json", c.name))
                    .exists();
                det.push(format!(
                    "isolated {m} {}: {code}, fixture {} | {}",
                    c.name,
                    if wrote { "written" } else { "not written (output undefined)" },
                    c.note
                ));
                // persist the status so later runs can explain a missing fixture
                let st = work.join("p404_isolated_status.txt");
                let mut all = fs::read_to_string(&st).unwrap_or_default();
                let line = format!("{m} {} {code}", c.name);
                all = all
                    .lines()
                    .filter(|l| !l.starts_with(&format!("{m} {} ", c.name)))
                    .map(|l| format!("{l}\n"))
                    .collect::<String>();
                all.push_str(&line);
                all.push('\n');
                fs::write(&st, all).unwrap();
                println!("isolated {m} {}: {code} fixture {wrote}", c.name);
            }
        }
    }

    if mode == "synthetic" || mode == "verify" || mode == "isolated_one" {
        let isolated = mode == "isolated_one";
        // one develop, module in history, buffers supplied by the plan
        let (iname, _, _) = images[0];
        let ext_s = "dng".to_string();
        let c2 = work.join(format!("{iname}_synth_p404.{ext_s}"));
        fs::copy(&copies[0], &c2).unwrap();
        let id = br.load_image(&c2.display().to_string()).unwrap();
        for m in &modules {
            let plan = load_plan(m);
            let dir = root.join("ports/fixtures").join(m);
            fs::create_dir_all(&dir).unwrap();
            let cm = std::ffi::CString::new(m.as_str()).unwrap();
            assert_eq!(unsafe { (ext.add)(id, cm.as_ptr() as *const u8) }, 0, "add_module {m}");
            let ver = *modver.get(m).unwrap();
            for c in &plan.cases {
                if !is_synthetic(c) {
                    continue;
                }
                if needs_isolation(m, c) && !isolated {
                    continue; // run by the "isolated" driver, one process per case
                }
                if unsupported_special(c).is_some() {
                    continue; // reported once, in the not-captured section
                }
                if undefined_by_params(m, &plan, c).is_some() {
                    continue;
                }
                if let Some(n) = &only_case {
                    if &c.name != n {
                        continue;
                    }
                }
                let (want, read) = apply_params(&br, id, m, &plan, c);
                let mut bad = vec![];
                check_readback(m, &c.name, &want, &read, &mut bad);
                if !bad.is_empty() {
                    failed.extend(bad);
                    continue;
                }
                let sy = synth_input(c);
                let (w, h, inp) = (sy.w, sy.h, sy.px);
                let (scale, iscale) = (sy.scale, sy.iscale);
                let (rx, ry) = (sy.x, sy.y);
                let (full_w, full_h) = (sy.full_w, sy.full_h);
                // The export pipe in dtb_render_filter sets DT_COLORSPACE_LIN_REC2020 as
                // the output profile; modules that gamut-map (filmicrgb) read it, so the
                // direct path must present the same profile unless the plan overrides it.
                let (work_profile, out_profile) = profiles(c);
                let work_profile_note = match work_profile {
                    -1 => "the export pipe's work profile (colourin type_work = linear Rec.2020)".to_string(),
                    -2 => "no work profile at all (profileless: the dossier's NULL-lookup cases)".to_string(),
                    e => format!("darktable profile enum {e}"),
                };
                let fast = sy.fast;
                // ---- commit data (same params, scratch pipe)
                let mut d = vec![0u8; match m.as_str() { "agx" => 184, "filmicrgb" => 320, _ => 262_192 }];
                let mut x = vec![0f32; 8];
                assert_eq!(
                    unsafe { (ext.commit)(id, cm.as_ptr() as *const u8, d.as_mut_ptr(), d.len() as i32, x.as_mut_ptr(), std::ptr::null_mut(), 0) },
                    0,
                    "commit_dump {m}"
                );
                let auto_gamma = want.iter().any(|(k, v)| k == "auto_gamma" && *v != 0.0);
                clamping(m, &c.name, &want, &d, auto_gamma, &mut clamped);
                let hex = hex_of(m, &d);
                let lut = if m == "basecurve" { Some(f32s(&d[16..16 + 65536 * 4])) } else { None };
                // ---- run the module's CPU process
                let mut out = vec![0f32; inp.len()];
                let rc = unsafe {
                    (ext.process)(id, cm.as_ptr() as *const u8, inp.as_ptr(), w, h, rx, ry, scale, iscale, full_w, full_h, work_profile, out_profile, fast as i32, out.as_mut_ptr())
                };
                if rc != 0 {
                    failed.push(format!("{m}/{}: dtb_process_direct failed rc={rc}: {}", c.name, last_error(&ext)));
                    continue;
                }
                if mode == "verify" {
                    let case = format!("synthetic__{}", c.name);
                    let old_in = fs::read(dir.join(format!("{case}.in.f32"))).unwrap();
                    let old_out = fs::read(dir.join(format!("{case}.out.f32"))).unwrap();
                    let ok = old_in == bytes_of(&inp) && old_out == out_bytes(m, &out);
                    det.push(format!("{m} {case} verify {}", if ok { "IDENTICAL" } else { "DIFFERS" }));
                    if !ok {
                        let pd = work.join("verify_probe");
                        fs::create_dir_all(&pd).unwrap();
                        fs::write(pd.join(format!("{m}_{case}_fresh.out.f32")), out_bytes(m, &out)).unwrap();
                        failed.push(format!("{m} {case} changed on re-capture"));
                    }
                    continue;
                }
                let extra = format!(
                    "\"working_profile\": {}, \"working_profile_enum\": {work_profile}, \"module_iop_order\": {}, \"module_input_colorspace_enum\": {}, \"module_output_colorspace_enum\": {}, \"image_exif_exposure_bias\": {}, \"image_exif_highlight_preservation\": {}, \"roi_scale\": {}, \"iscale\": {}, \"roi_origin\": [{rx}, {ry}], \"full_buffer_wh\": [{full_w}, {full_h}], \"output_profile_enum\": {}, \"fast_pipe\": {}, \"sibling_tone_mappers\": \"sigmoid, agx, filmicrgb, basecurve all disabled except the one under test\", \"synthetic_note\": {}",
                    quote(&work_profile_note), x[2] as i32, x[3] as i32, x[4] as i32, fbits(x[0]), fbits(x[1]), fbits_json(scale), fbits_json(iscale), out_profile, fast, quote(&c.note)
                );
                let buffer_desc = &sy.desc;
                let o = Out {
                    file: dir.display().to_string(),
                    module: m.clone(),
                    ver,
                    image: "synthetic".into(),
                    stem: format!("synthetic__{}", c.name),
                    case: c.name.clone(),
                    w,
                    h,
                    fit: 0,
                    tap: format!("module process() directly (no pipe): {m}"),
                    note: format!("{} | input: {buffer_desc}{}", c.note, if isolated { " | isolated-process probe: the dossier classes this output as undefined" } else { "" }),
                    commit: name_data(m, &d),
                    hex,
                    params: params_json(&read),
                    extra,
                };
                write_case(&dir, &o, &inp, &out, lut.as_deref());
                println!("{m} synthetic__{}: {w}x{h} scale {scale} iscale {iscale}", c.name);
                captured.get_mut(m).unwrap().push(format!("synthetic__{}", c.name));
            }
        }
    }

    drop(br);
    let (hl1, hz1) = (sha256_bytes(&fs::read(LEICA).unwrap()), sha256_bytes(&fs::read(Z62).unwrap()));
    println!("hash after leica {hl1} z62 {hz1}");
    assert_eq!((hl0.clone(), hz0.clone()), (hl1.clone(), hz1.clone()), "originals changed");

    let _ = writeln!(report, "mode {mode}");
    // inventory from what is actually on disk, not from this run
    let mut captured_by_plan: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for m in &modules {
        let dir = root.join("ports/fixtures").join(m);
        let plan = load_plan(m);
        let mut have = vec![];
        for c in &plan.cases {
            let mut ok = false;
            for img in ["leica_m10", "nikon_z6_2", "synthetic"] {
                let stem = format!("{img}__{}", c.name);
                ok = ok
                    || (dir.join(format!("{stem}.in.f32")).exists()
                        && dir.join(format!("{stem}.out.f32")).exists()
                        && dir.join(format!("{stem}.json")).exists());
            }
            if ok {
                have.push(c.name.clone());
            }
        }
        let _ = writeln!(
            report,
            "counts {m} planned_in_plan {} cases_with_fixtures {} module_version {}",
            plan.cases.len(),
            have.len(),
            modver.get(m).unwrap()
        );
        captured_by_plan.insert(m.clone(), have);
    }
    for m in &modules {
        let plan = load_plan(m);
        let have = captured_by_plan.get(m).unwrap();
        let status = fs::read_to_string(work.join("p404_isolated_status.txt")).unwrap_or_default();
        for c in &plan.cases {
            if have.contains(&c.name) {
                continue;
            }
            let why = unsupported_special(c)
                .or_else(|| undefined_by_params(m, &plan, c))
                .or_else(|| {
                    // undefined for these inputs: report the isolated process status
                    status
                        .lines()
                        .find(|l| l.starts_with(&format!("{m} {} ", c.name)))
                        .map(|l| {
                            format!(
                                "undefined for this input; isolated process {} wrote no fixture (dossier: record the status, not parity data)",
                                l.rsplit_once(' ').map(|(_, s)| s).unwrap_or("?")
                            )
                        })
                })
                .unwrap_or_else(|| "not captured in this run".into());
            let _ = writeln!(report, "notcaptured {m} {} : {why}", c.name);
        }
    }
    for s in &skipped {
        let _ = writeln!(report, "skipped {s}");
    }
    for s in &clamped {
        let _ = writeln!(report, "clamped {s}");
    }
    for s in &failed {
        let _ = writeln!(report, "FAILED {s}");
    }
    for s in &det {
        let _ = writeln!(report, "determinism {s}");
    }
    let tag = format!("{mode}_{}", modules.join("_"));
    fs::write(work.join(format!("p404_{tag}.txt")), &report).unwrap();
    fs::write(work.join(format!("p404_hashes_{tag}.txt")), format!("leica before {hl0}\nleica after  {hl1}\nz62 before {hz0}\nz62 after  {hz1}\n")).unwrap();
    println!("{report}");
    if !failed.is_empty() {
        panic!("{} failures", failed.len());
    }
}
