//! P4-15 probe: what does a RAW-side `pre:<op>` tap actually hand back?
//!
//! usage: rawprobe <image-key> <fit>
//!
//! Prints, for each RAW-side module boundary, the pipe's own buffer descriptor
//! (channels, datatype, colours, filters), the size and the byte count, both with
//! the module disabled (its input) and enabled (its output).
#[path = "../sha.rs"]
mod sha;
use dt_bridge::Bridge;
use std::fs;
use std::path::PathBuf;

const ROOT: &str = r"C:\Dev\LUMINEXIS";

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

type RenderRawFn = unsafe extern "C" fn(
    i32, i32, i32, *const u8, *mut u8, usize, *mut Desc, *mut i32, *mut i32, *mut usize,
) -> i32;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryW(name: *const u16) -> *mut std::ffi::c_void;
    fn GetProcAddress(m: *mut std::ffi::c_void, n: *const u8) -> *mut std::ffi::c_void;
}

fn sym(m: *mut std::ffi::c_void, n: &str) -> *mut std::ffi::c_void {
    let c = std::ffi::CString::new(n).unwrap();
    let p = unsafe { GetProcAddress(m, c.as_ptr() as *const u8) };
    assert!(!p.is_null(), "missing export {n}");
    p
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let key = args.first().cloned().unwrap_or_else(|| "leica_m10".into());
    let fit: i32 = args.get(1).map(|s| s.parse().unwrap()).unwrap_or(512);
    let tool = PathBuf::from(ROOT).join("tools/module_oracle");
    let work = tool.join("work");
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
    assert!(!m.is_null());
    let render_raw: RenderRawFn = unsafe { std::mem::transmute(sym(m, "dtb_render_raw")) };

    let src: PathBuf = match key.as_str() {
        "leica_m10" => PathBuf::from(r"C:\Dev\LUMINEXIS\tools\decode_matrix\work\files\leica_m10.dng"),
        "nikon_z6_2" => PathBuf::from(
            r"C:\Dev\LUMINEXIS\tools\decode_matrix\work\files\Nikon_-_Z_6_2_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF",
        ),
        _ => panic!("unknown image key {key}"),
    };
    let copy = work.join(format!("probe_{key}.{}", src.extension().unwrap().to_string_lossy()));
    let _ = fs::remove_file(format!("{}.xmp", copy.display()));
    fs::copy(&src, &copy).unwrap();
    let id = br.load_image(&copy.display().to_string()).unwrap();
    println!("image {key} id {id}");
    println!("history: {}", br.history(id).unwrap().replace('\n', "; "));

    let mut buf = vec![0u8; 900 * 1024 * 1024];
    for op in ["rawprepare", "temperature", "highlights", "demosaic", "colorin"] {
        for on in [false, true] {
            let filter = std::ffi::CString::new(format!("pre:{op}")).unwrap();
            let mut d = Desc::default();
            let (mut w, mut h, mut n) = (0i32, 0i32, 0usize);
            let t0 = std::time::Instant::now();
            let rc = unsafe {
                render_raw(
                    id, fit, fit, filter.as_ptr() as *const u8, buf.as_mut_ptr(), buf.len(),
                    &mut d, &mut w, &mut h, &mut n,
                )
            };
            let dt = t0.elapsed().as_secs_f64();
            // pixel statistics of what the tap really produced
            let (mut mn, mut mx, mut nz, mut nan) = (f32::MAX, f32::MIN, 0usize, 0usize);
            let pixels = if d.datatype == 1 {
                unsafe { std::slice::from_raw_parts(buf.as_ptr() as *const u16, w as usize * h as usize * d.channels as usize) }
                    .iter().map(|v| *v as f32).collect::<Vec<f32>>()
            } else {
                unsafe { std::slice::from_raw_parts(buf.as_ptr() as *const f32, w as usize * h as usize * d.channels as usize) }.to_vec()
            };
            for v in &pixels {
                if v.is_nan() { nan += 1; continue; }
                if *v != 0.0 { nz += 1; }
                mn = mn.min(*v);
                mx = mx.max(*v);
            }
            println!(
                "{op:12} enabled={on:5} rc={rc} {w}x{h} bytes={n} ch={} dt={} cst={} filters={:#x} \
                 procmax={:?} black={} white={} gm={} | {dt:.2}s min={mn} max={mx} nz={nz}/{} nan={nan}",
                d.channels, d.datatype, d.cst, d.filters, d.processed_maximum,
                d.raw_black_level, d.raw_white_point, d.gain_maps, pixels.len()
            );
            assert!(rc == 0, "render_raw failed");
        }
        // put the module back on for the next boundary
        br.set_enabled(id, op, true).ok();
    }
    drop(br);
}
