//! P4-62 colorbalancergb capture. Each plan case runs in its own cold process.
//! P462_OUT overrides the fixture root; `--case NAME` selects one case.
#[path = "../plan_json.rs"]
mod plan_json;
#[path = "../sha.rs"]
mod sha;

use dt_bridge::{Bridge, prepend_dll_path};
use plan_json::{J, parse_json};
use std::ffi::{CStr, CString, c_void};
use std::fs;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const MODULES: [&str; 1] = ["colorbalancergb"];
const LEICA: &str = "spikes/s3_oracle/fixtures/leica_m10.dng";
const SHA: &str = "26be5e06dfb53a2938dab3ca8f06024533a9c0dd0c652938f39eb48bc325f95e";
const DEADLINE: Duration = Duration::from_secs(90);

#[repr(C)]
struct ParamsV5 { floats: [f32; 32], saturation_formula: i32 }

#[repr(C, align(16))]
struct PieceV5 {
    prefix: [u8; 168], gamut_lut: *const f32, max_chroma: f32,
    pad0: [u8; 12], checker1: [f32; 4], checker2: [f32; 4],
    formula: i32, pad1: [u8; 4], checker_size: i32, pad2: [u8; 4],
    lut_valid: i32, pad3: [u8; 4], profile: *const c_void,
}

fn assert_darktable_layout() {
    use std::mem::{align_of, offset_of, size_of};
    assert_eq!(size_of::<ParamsV5>(), 132);
    assert_eq!(offset_of!(ParamsV5, saturation_formula), 128);
    assert_eq!(align_of::<PieceV5>(), 16);
    assert_eq!(size_of::<PieceV5>(), 256);
    assert_eq!(offset_of!(PieceV5, gamut_lut), 168);
    assert_eq!(offset_of!(PieceV5, max_chroma), 176);
    assert_eq!(offset_of!(PieceV5, checker1), 192);
    assert_eq!(offset_of!(PieceV5, checker2), 208);
    assert_eq!(offset_of!(PieceV5, formula), 224);
    assert_eq!(offset_of!(PieceV5, checker_size), 232);
    assert_eq!(offset_of!(PieceV5, lut_valid), 240);
    assert_eq!(offset_of!(PieceV5, profile), 248);
}

#[repr(C, align(16))]
#[derive(Clone, Copy)]
struct Pixel([f32; 4]);

#[repr(C)]
struct Config {
    w: i32,
    h: i32,
    x: i32,
    y: i32,
    scale: f32,
    iscale: f32,
    full_w: i32,
    full_h: i32,
    profile: i32,
    opencl: i32,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryW(path: *const u16) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const i8) -> *mut c_void;
}

fn c(s: &str) -> CString {
    CString::new(s).unwrap()
}

fn plan(root: &Path, module: &str) -> J {
    parse_json(&fs::read_to_string(root.join(format!("docs/ports/{module}-fixtures.json"))).unwrap())
}

fn pixel_value(value: &J) -> f32 {
    match value {
        J::Str(s) => s.parse().unwrap(),
        other => other.as_f64() as f32,
    }
}

fn input(root: &Path, module: &str, name: &str, params: &J) -> (i32, i32, Vec<Pixel>) {
    if let Some(pixels) = params.get("$pixels") {
        let pixels: Vec<_> = pixels.as_arr().iter()
            .map(|pixel| Pixel(std::array::from_fn(|ch| pixel_value(&pixel.as_arr()[ch]))))
            .collect();
        return (pixels.len() as i32, 1, pixels);
    }
    if module == "colorbalancergb" && name == "defaults" {
        let base = root.join("ports/fixtures/colorbalancergb/leica_m10__c1_defaults");
        let metadata = parse_json(&fs::read_to_string(base.with_extension("json")).unwrap());
        let w = metadata.get("w").unwrap().as_f64() as i32;
        let h = metadata.get("h").unwrap().as_f64() as i32;
        let bytes = fs::read(base.with_extension("in.f32")).unwrap();
        assert_eq!(bytes.len(), w as usize * h as usize * 16);
        let pixels = bytes.chunks_exact(16).map(|pixel| Pixel(std::array::from_fn(|ch| {
            f32::from_le_bytes(pixel[ch * 4..ch * 4 + 4].try_into().unwrap())
        }))).collect();
        return (w, h, pixels);
    }
    assert!(params.get("$image").is_none_or(|image| image.as_str() == "ramp"));
    let weights = [[1.0, 1.0, 1.0], [1.0, 0.25, 0.04], [0.04, 1.0, 0.25], [0.25, 0.04, 1.0]];
    let mut pixels = Vec::new();
    for (y, weights) in weights.into_iter().enumerate() {
        for x in 0..257 {
            let v = (0.18f64 * 2f64.powf(-20.0 + x as f64 / 8.0)) as f32;
            pixels.push(Pixel([
                (v as f64 * weights[0]) as f32,
                (v as f64 * weights[1]) as f32,
                (v as f64 * weights[2]) as f32,
                ((x + 3 * y) % 9) as f32 / 8.0,
            ]));
        }
    }
    (257, 4, pixels)
}

fn write_pixels(path: &Path, pixels: &[Pixel]) {
    let bytes: Vec<_> = pixels.iter().flat_map(|pixel| pixel.0)
        .flat_map(|lane| lane.to_bits().to_le_bytes()).collect();
    fs::write(path, bytes).unwrap();
}

fn worker(root: &Path, tool: &Path, module: &str, name: &str, scratch: &Path, threads: i32) {
    let cases = plan(root, module);
    let case = cases.as_arr().iter().find(|case| case.get("case").unwrap().as_str() == name).unwrap();
    let params = case.get("params").unwrap();
    let J::Obj(fields) = params else { panic!("invalid params for {name}") };
    let backend = params.get("$backend").map_or_else(|| "cpu".into(), J::as_str);
    let opencl = match backend.as_str() {
        "cpu" | "cpu-isolated" => 0,
        "opencl" => 1,
        _ => panic!("unsupported backend {backend}"),
    };
    let profile = match params.get("$workProfile") {
        None => 4,
        Some(J::Null) => -2,
        Some(profile) => match profile.as_str().as_str() {
            "sRGB" => 1,
            "linear Rec.709" => 3,
            "linear Rec.2020" => 4,
            value => panic!("unsupported work profile {value}"),
        },
    };

    let install = root.join("spikes/s4_dt_build/install");
    let shared = install.join("bin");
    prepend_dll_path(&[shared.to_str().unwrap(), r"C:\msys64\ucrt64\bin"]);
    let dll = tool.join("bin/dtbridge460.dll");
    let bridge = Bridge::open(&dll).unwrap();
    let path: Vec<_> = dll.as_os_str().encode_wide().chain(Some(0)).collect();
    let handle = unsafe { LoadLibraryW(path.as_ptr()) };
    assert!(!handle.is_null());
    let symbol = |name: &str| {
        let address = unsafe { GetProcAddress(handle, c(name).as_ptr()) };
        assert!(!address.is_null(), "missing bridge export {name}");
        address
    };
    macro_rules! api {
        ($name:literal, $signature:ty) => {{
            unsafe { std::mem::transmute::<*mut c_void, $signature>(symbol($name)) }
        }};
    }
    let last = api!("dtb_last_error", unsafe extern "C" fn() -> *const i8);
    let check = |rc: i32| {
        assert_eq!(rc, 0, "{}", unsafe { CStr::from_ptr(last()) }.to_string_lossy());
    };
    let init = api!("dtb_init_ex", unsafe extern "C" fn(*const i8, *const i8, *const i8, i32) -> i32);
    let data = c(install.join("share/darktable").to_str().unwrap());
    let config_dir = scratch.join("config");
    let cache_dir = scratch.join("cache");
    fs::create_dir(&config_dir).unwrap();
    fs::create_dir(&cache_dir).unwrap();
    let config_dir = c(config_dir.to_str().unwrap());
    let cache_dir = c(cache_dir.to_str().unwrap());
    check(unsafe { init(data.as_ptr(), config_dir.as_ptr(), cache_dir.as_ptr(), opencl) });
    let thread_api = api!("dtb_threads", unsafe extern "C" fn(i32) -> i32);
    assert_eq!(unsafe { thread_api(threads) }, threads);
    let image = scratch.parent().unwrap().join("host.dng");
    let id = bridge.load_image(image.to_str().unwrap()).unwrap();
    let op = c(module);
    let add = api!("dtb_add_module", unsafe extern "C" fn(i32, *const i8) -> i32);
    check(unsafe { add(id, op.as_ptr()) });
    for (field, value) in fields {
        if field.starts_with('$') {
            assert!(matches!(field.as_str(), "$backend" | "$workProfile" | "$pixels" | "$image" | "$roi"));
        } else {
            bridge.set_param(id, module, field, value.as_f64()).unwrap();
        }
    }
    let params_fn = api!("dtb_get_params_blob", unsafe extern "C" fn(i32, *const i8, *mut u8, i32) -> i32);
    let mut history = vec![0u8; if module == "rgbcurve" { 516 } else { 132 }];
    check(unsafe { params_fn(id, op.as_ptr(), history.as_mut_ptr(), history.len() as i32) });

    let (w, h, input) = input(root, module, name, params);
    let roi = |field: &str, default: f64| {
        params.get("$roi").and_then(|roi| roi.get(field)).map_or(default, J::as_f64)
    };
    let config = Config {
        w, h, x: roi("x", 0.0) as i32, y: roi("y", 0.0) as i32,
        scale: roi("scale", 1.0) as f32, iscale: roi("iscale", 1.0) as f32,
        full_w: roi("fullWidth", w.into()) as i32, full_h: roi("fullHeight", h.into()) as i32,
        profile, opencl,
    };
    let mut output = vec![Pixel([f32::from_bits(0x7fc0_c460); 4]); input.len()];
    let capture = api!("dtb_p460_process", unsafe extern "C" fn(
        i32, *const i8, *const Config, *const Pixel, *mut Pixel, usize, *const i8,
    ) -> i32);
    let piece = c(scratch.join("piece.bin").to_str().unwrap());
    check(unsafe { capture(id, op.as_ptr(), &config, input.as_ptr(), output.as_mut_ptr(),
                            input.len() * size_of::<Pixel>(), piece.as_ptr()) });
    if opencl != 0 {
        let device_fn = api!("dtb_opencl_device", unsafe extern "C" fn(i32, *mut i8, usize) -> i32);
        let state_fn = api!("dtb_opencl_state", unsafe extern "C" fn(*mut f32, i32) -> i32);
        let mut state = [0.0; 4];
        check(unsafe { state_fn(state.as_mut_ptr(), 4) });
        let mut name = [0i8; 1024];
        let count = unsafe { device_fn(state[3] as i32, name.as_mut_ptr(), name.len()) };
        assert!(count > 0, "unable to identify OpenCL device");
        fs::write(scratch.join("device.txt"), unsafe { CStr::from_ptr(name.as_ptr()) }.to_bytes()).unwrap();
    }
    write_pixels(&scratch.join("in.f32"), &input);
    write_pixels(&scratch.join("out.f32"), &output);
    fs::write(scratch.join("params.bin"), history).unwrap();
    fs::write(scratch.join("capture.txt"), format!(
        "module={module}\ncase={name}\nbackend={backend}\nthreads={threads}\n+         width={w}\nheight={h}\nx={}\ny={}\nscale_bits={:08x}\niscale_bits={:08x}\n+         full_width={}\nfull_height={}\nprofile={profile}\noriginal_sha256={SHA}\n",
        config.x, config.y, config.scale.to_bits(), config.iscale.to_bits(),
        config.full_w, config.full_h,
    )).unwrap();
    let shutdown = api!("dtb_shutdown", unsafe extern "C" fn());
    unsafe { shutdown() };
}

fn main() {
    assert_darktable_layout();
    let tool = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let root = tool.parent().unwrap().parent().unwrap();
    let args: Vec<_> = std::env::args().skip(1).collect();
    if let [mode, module, case, scratch, threads] = args.as_slice()
        && mode == "worker"
    {
        worker(root, &tool, module, case, Path::new(scratch), threads.parse().unwrap());
        return;
    }
    let mut selected = None;
    let mut threads = 1;
    for option in args.chunks(2) {
        match option {
            [key, value] if key == "--case" => selected = Some(value.as_str()),
            [key, value] if key == "--threads" => threads = value.parse().unwrap(),
            _ => panic!("expected --case NAME or --threads COUNT"),
        }
    }
    assert!(threads > 0);
    let fixtures = std::env::var_os("P462_OUT").map_or_else(
        || root.join("ports/fixtures"), PathBuf::from,
    );
    let original = root.join(LEICA);
    let hash_original = || {
        assert_eq!(sha::sha256_bytes(&fs::read(&original).unwrap()), SHA);
    };
    hash_original();
    let run = tool.join("work").join(format!("p460-{}", std::process::id()));
    fs::create_dir_all(&run).unwrap();
    fs::copy(&original, run.join("host.dng")).unwrap();
    let mut attempted = 0;
    let mut failed = 0;
    for module in MODULES {
        let cases = plan(root, module);
        for case in cases.as_arr() {
            let name = case.get("case").unwrap().as_str();
            if selected.is_some_and(|filter| filter != name && filter != format!("{module}/{name}")) {
                continue;
            }
            attempted += 1;
            let scratch = run.join(format!("{module}-{name}"));
            fs::create_dir(&scratch).unwrap();
            let log = fs::File::create(scratch.join("worker.log")).unwrap();
            hash_original();
            let deadline = Instant::now() + DEADLINE;
            let mut child = Command::new(std::env::current_exe().unwrap())
                .args(["worker", module, &name]).arg(&scratch).arg(threads.to_string())
                .env("OMP_NUM_THREADS", threads.to_string()).env("OMP_DYNAMIC", "FALSE")
                .stdout(Stdio::from(log.try_clone().unwrap())).stderr(Stdio::from(log))
                .spawn().unwrap();
            let captured = loop {
                if let Some(status) = child.try_wait().unwrap() {
                    break status.success();
                }
                if Instant::now() >= deadline {
                    eprintln!("{module}/{name} exceeded {DEADLINE:?}");
                    child.kill().unwrap();
                    child.wait().unwrap();
                    break false;
                }
                std::thread::sleep(Duration::from_millis(50));
            };
            hash_original();
            if captured {
                let destination = fixtures.join(module).join("p462").join(&name);
                fs::create_dir_all(&destination).unwrap();
                for file in ["in.f32", "out.f32", "piece.bin", "params.bin", "capture.txt", "device.txt"] {
                    if scratch.join(file).exists() {
                        fs::copy(scratch.join(file), destination.join(file)).unwrap();
                    }
                }
                println!("{module}/{name} captured, original SHA-256 verified");
            } else {
                failed += 1;
                eprintln!("{module}/{name} failed, original SHA-256 verified, see {}", scratch.join("worker.log").display());
            }
        }
    }
    assert!(attempted > 0, "no matching cases");
    assert_eq!(failed, 0, "{failed} of {attempted} cases failed");
}
