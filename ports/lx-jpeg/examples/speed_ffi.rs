#[cfg(not(windows))]
fn main() {
    eprintln!("The shipped JPEG 8 benchmark is available on Windows.");
}

#[cfg(windows)]
fn main() {
    windows::run();
}

#[cfg(windows)]
mod windows {
    use lx_jpeg::{decode, encode_rgb, DecodeOptions, EncodeOptions};
    use std::{
        ffi::c_void, hint::black_box, os::windows::ffi::OsStrExt, path::Path, ptr, slice,
        time::Instant,
    };

    type Encode = unsafe extern "C" fn(*const u8, u32, u32, i32, *mut *mut u8, *mut u32) -> i32;
    type Decode = unsafe extern "C" fn(*const u8, u32, u32, u32, i32, *mut *mut u8) -> i32;
    type Free = unsafe extern "C" fn(*mut u8);
    type ClockOverhead = unsafe extern "C" fn() -> f64;
    type Stages = unsafe extern "C" fn(f64, *mut f64);

    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryExW(name: *const u16, file: *mut c_void, flags: u32) -> *mut c_void;
        fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
        fn GetCurrentThread() -> *mut c_void;
        fn SetThreadAffinityMask(thread: *mut c_void, mask: usize) -> usize;
    }

    struct Dll {
        encode: Encode,
        decode: Decode,
        free: Free,
        stages: Stages,
        overhead: f64,
    }

    impl Dll {
        fn load(path: &Path) -> Self {
            let path: Vec<_> = path
                .canonicalize()
                .unwrap()
                .as_os_str()
                .encode_wide()
                .chain([0])
                .collect();
            // Search the adapter directory for its pinned libjpeg-8.dll dependency.
            let module = unsafe { LoadLibraryExW(path.as_ptr(), ptr::null_mut(), 0x1100) };
            assert!(!module.is_null(), "{}", std::io::Error::last_os_error());
            let symbol = |name: &[u8]| {
                let address = unsafe { GetProcAddress(module, name.as_ptr()) };
                assert!(!address.is_null(), "missing adapter symbol: {name:?}");
                address
            };
            // Signatures mirror speed_ffi.c and the adapter remains loaded for the benchmark.
            unsafe {
                let clock: ClockOverhead = std::mem::transmute(symbol(b"bench_clock_overhead\0"));
                Self {
                    encode: std::mem::transmute::<*mut c_void, Encode>(symbol(b"bench_encode\0")),
                    decode: std::mem::transmute::<*mut c_void, Decode>(symbol(b"bench_decode\0")),
                    free: std::mem::transmute::<*mut c_void, Free>(symbol(b"bench_free\0")),
                    stages: std::mem::transmute::<*mut c_void, Stages>(symbol(
                        b"bench_take_stages\0",
                    )),
                    overhead: clock(),
                }
            }
        }

        fn take_stages(&self) -> [f64; 4] {
            let mut times = [0.0; 4];
            unsafe { (self.stages)(self.overhead, times.as_mut_ptr()) };
            times
        }
    }

    struct Output<'a> {
        dll: &'a Dll,
        data: *mut u8,
        len: usize,
    }

    impl Output<'_> {
        fn as_bytes(&self) -> &[u8] {
            // A successful adapter call exports ownership and the initialized length.
            unsafe { slice::from_raw_parts(self.data, self.len) }
        }
    }

    impl Drop for Output<'_> {
        fn drop(&mut self) {
            unsafe { (self.dll.free)(self.data) };
        }
    }

    const TIMINGS: usize = 8;

    fn rust_timings(whole: f64, encode: bool) -> [f64; TIMINGS] {
        let mut timings = [0.0; TIMINGS];
        timings[0] = whole;
        #[cfg(feature = "stage-profile")]
        {
            let stages = lx_jpeg::profile::take_stages().map(|time| time.as_secs_f64() * 1000.0);
            for (slot, index) in [0, 1, 2, if encode { 7 } else { 3 }, 5, 6].into_iter().enumerate() {
                timings[slot + 1] = stages[index];
            }
            timings[7] = (whole - stages.into_iter().sum::<f64>()).max(0.0);
        }
        #[cfg(not(feature = "stage-profile"))]
        let _ = encode;
        timings
    }

    fn dll_timings(whole: f64, stages: [f64; 4]) -> [f64; TIMINGS] {
        let [a, b, c, d] = stages;
        [whole, a, b, c, d, 0.0, 0.0, 0.0]
    }

    fn measure<T>(mut run: impl FnMut() -> T) -> f64 {
        let now = Instant::now();
        let output = black_box(run());
        let ms = now.elapsed().as_secs_f64() * 1000.0;
        drop(output);
        ms
    }

    fn summary(mut samples: Vec<f64>) -> (f64, f64) {
        samples.sort_unstable_by(f64::total_cmp);
        let middle = samples.len() / 2;
        let median = (samples[(samples.len() - 1) / 2] + samples[middle]) * 0.5;
        (median, samples[0])
    }

    fn paired(
        names: &[&str],
        reps: usize,
        profile: bool,
        mut rust: impl FnMut() -> [f64; TIMINGS],
        mut dll: impl FnMut() -> [f64; TIMINGS],
    ) {
        let mut timings = Vec::with_capacity(reps);
        for trial in 0..reps {
            // Reverse the starting engine on alternate pairs.
            let pair = if trial % 2 == 0 {
                let r = rust();
                [r, dll()]
            } else {
                let d = dll();
                [rust(), d]
            };
            timings.push(pair);
        }
        for (i, name) in names.iter().enumerate() {
            if profile == (i == 0) {
                continue;
            }
            let (rm, rn) = summary(timings.iter().map(|t| t[0][i]).collect());
            if i < 5 {
                let (dm, dn) = summary(timings.iter().map(|t| t[1][i]).collect());
                println!("{name:24} {rm:9.3} {rn:9.3} {dm:9.3} {dn:9.3}");
            } else {
                println!("{name:24} {rm:9.3} {rn:9.3}         -         -");
            }
        }
    }

    fn bench(dll: &Dll, width: u32, height: u32, reps: usize, profile: bool, fancy: bool) {
        let count = width as usize * height as usize * 3;
        let mut seed = 0x4a50_4547u32;
        let rgb: Vec<_> = (0..count)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                seed as u8
            })
            .collect();
        let options = EncodeOptions {
            quality: 85,
            ..EncodeOptions::default()
        };
        let rust_encode = || encode_rgb(&rgb, width as usize, height as usize, &options).unwrap();
        let dll_encode = || {
            let (mut data, mut len) = (ptr::null_mut(), 0);
            assert_eq!(
                unsafe {
                    (dll.encode)(
                        rgb.as_ptr(),
                        width,
                        height,
                        profile.into(),
                        &mut data,
                        &mut len,
                    )
                },
                0
            );
            Output {
                dll,
                data,
                len: len as usize,
            }
        };
        let jpeg = dll_encode();
        let rust = rust_encode();
        let reference = jpeg.as_bytes();
        assert_eq!(rust.len(), reference.len(), "JPEG length");
        assert_eq!(rust.iter().zip(reference).position(|(a, b)| a != b), None, "JPEG byte offset");
        drop(rust);
        let decode_options = DecodeOptions {
            fancy_upsampling: fancy,
            ..DecodeOptions::default()
        };
        let rust_decode = || decode(jpeg.as_bytes(), decode_options).unwrap();
        let dll_decode = || {
            let mut data = ptr::null_mut();
            assert_eq!(
                unsafe {
                    (dll.decode)(
                        jpeg.data,
                        jpeg.len.try_into().unwrap(),
                        width,
                        height,
                        i32::from(profile) | (i32::from(!fancy) << 1),
                        &mut data,
                    )
                },
                0
            );
            Output {
                dll,
                data,
                len: count,
            }
        };
        let reference = dll_decode();
        let expected = reference.as_bytes();
        let check = || {
            let image = rust_decode();
            assert_eq!(
                (image.width, image.height, image.components),
                (width, height, 3)
            );
            assert!(image
                .samples
                .iter()
                .copied()
                .eq(expected.iter().copied().map(u16::from)));
        };
        check();
        if (width, height) == (1537, 1025) {
            std::thread::scope(|scope| {
                for _ in 0..8 {
                    let bytes = jpeg.as_bytes();
                    let encode = &rust_encode;
                    scope.spawn(move || {
                        assert_eq!(encode(), bytes);
                        let image = decode(bytes, decode_options).unwrap();
                        assert!(image
                            .samples
                            .iter()
                            .copied()
                            .eq(expected.iter().copied().map(u16::from)));
                    });
                }
            });
        }
        rust_timings(0.0, false);
        dll.take_stages();
        println!(
            "{width}x{height}, {reps} pairs, {} JPEG bytes, {count} RGB samples",
            jpeg.len
        );
        paired(
            &[
                "encode whole",
                "entropy encode",
                "FDCT/quantize",
                "RGB to YCbCr",
                "downsample",
            ],
            reps,
            profile,
            || rust_timings(measure(rust_encode), true),
            || dll_timings(measure(&dll_encode), dll.take_stages()),
        );
        paired(
            &[
                "decode whole",
                "entropy decode",
                "IDCT",
                if fancy {
                    "YCbCr to RGB"
                } else {
                    "merged upsample and RGB"
                },
                "upsample",
                "pixel allocation",
                "explicit row copy",
                "other decode work",
            ],
            reps,
            profile,
            || rust_timings(measure(rust_decode), false),
            || dll_timings(measure(&dll_decode), dll.take_stages()),
        );
    }

    pub(super) fn run() {
        let args: Vec<_> = std::env::args().skip(1).collect();
        let [path, cpu, repeats, rest @ ..] = args.as_slice() else {
            panic!("usage: speed_ffi ADAPTER_DLL LOGICAL_CPU REPEATS [box]");
        };
        let fancy = match rest {
            [] => true,
            [mode] if mode == "box" => false,
            _ => panic!("expected box"),
        };
        let cpu: u32 = cpu.parse().unwrap();
        let reps: usize = repeats.parse().unwrap();
        assert!(reps > 0);
        let mask = 1usize.checked_shl(cpu).unwrap();
        let saved = unsafe { SetThreadAffinityMask(GetCurrentThread(), mask) };
        assert_ne!(saved, 0, "CPU {cpu}: {}", std::io::Error::last_os_error());
        let dll = Dll::load(Path::new(path));
        let profile = cfg!(feature = "stage-profile");
        println!("CPU {cpu}; stage-profile={profile}; fancy={fancy}; ms (Rust median/min, DLL median/min)");
        for (width, height) in [(257, 193), (1537, 1025), (3840, 2160)] {
            bench(&dll, width, height, reps, profile, fancy);
        }
    }
}
