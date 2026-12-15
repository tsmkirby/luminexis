//! The compiled half: darktable's own filter sources, built in `build.rs`.
//!
//! Everything here is an `extern "C"` declaration for a wrapper in `src/gcc/kernels.c`, which
//! calls the darktable source directly. The wrappers exist only to give Rust a C-ABI name; they
//! add no arithmetic.
//!
//! `dt_box_mean` is *not* here: it is Rust, in `src/boxfilter.rs`, and `src/gcc/kernels.c`
//! forwards darktable's name to it.

use std::path::Path;

unsafe extern "C" {
    pub fn lx_te_gaussian_mean_blur(buf: *mut f32, width: i32, height: i32, ch: i32, sigma: f32);
    pub fn lx_te_interpolate_bilinear(
        input: *const f32,
        width_in: usize,
        height_in: usize,
        output: *mut f32,
        width_out: usize,
        height_out: usize,
        ch: usize,
    );
    pub fn lx_te_variance_analyse(
        guide: *const f32,
        mask: *const f32,
        ab: *mut f32,
        width: usize,
        height: usize,
        radius: i32,
        feathering: f32,
    );
    pub fn lx_te_apply_linear_blending(image: *mut f32, ab: *const f32, num_elem: usize);
    pub fn lx_te_apply_linear_blending_w_geomean(image: *mut f32, ab: *const f32, num_elem: usize);
    pub fn lx_te_quantize(
        image: *const f32,
        out: *mut f32,
        num_elem: usize,
        sampling: f32,
        clip_min: f32,
        clip_max: f32,
    );
    pub fn lx_te_fast_surface_blur(
        image: *mut f32,
        width: usize,
        height: usize,
        radius: i32,
        feathering: f32,
        iterations: i32,
        blending: i32,
        scale: f32,
        quantization: f32,
        quantize_min: f32,
        quantize_max: f32,
    );
    pub fn lx_te_fast_eigf_surface_blur(
        image: *mut f32,
        width: usize,
        height: usize,
        sigma: f32,
        feathering: f32,
        iterations: i32,
        blending: i32,
        scale: f32,
        quantization: f32,
        quantize_min: f32,
        quantize_max: f32,
    );
    pub fn lx_toneequal_factors(gains: *const f32, smoothing: f32, out: *mut f32, ok: *mut i32);
    pub fn lx_toneequal_correction_lut(lut: *mut f32, sigma: f32, factors: *const f32);
    pub fn lx_toneequal_matrix(sigma: f32, out: *mut f32);
}

/// Add `target/native-dll` to the DLL search path so the delay-loaded `libgomp-1.dll` resolves.
///
/// The filter kernels and the radial-basis solve are OpenMP regions, exactly as in darktable; the
/// object carries a delay-load directive for `libgomp-1.dll`, and `build.rs` copies that DLL and
/// `libwinpthread-1.dll` next to the crate. Cargo runs a test binary from `target/release`, not
/// from `target/native-dll`, so the directory is set explicitly on first use.
///
/// # Team width is the caller's
///
/// darktable's `dt_get_num_threads()` is `omp_get_max_threads()`, which libgomp sizes from
/// `OMP_NUM_THREADS` and otherwise from the logical CPU count. Two kernels order a reduction by
/// the team (`DT_OMP_FOR(reduction(+:...))`), so their *value* depends on that width — a property
/// of darktable's own code, not of this port. `bad-feathering-zero` is the fixture that shows it:
/// its regulariser is `1/0 = +inf`, which produces a `NaN` in the variance wherever the local
/// variance is exactly zero, and the reduction order then decides which lanes stay `NaN`. At the
/// capture's width (32, the logical CPU count of the machine P4-22 measured on) every lane of
/// every fixture is bit-exact; at 16 threads 8 lanes differ and at 24 threads 70 do.
/// `tests/residual.rs` measures the dependence per width.
///
/// This function deliberately does *not* call `omp_set_num_threads`. That would rewrite global
/// process state on behalf of the caller, and it also made libgomp's team survive into DLL detach
/// and hang `cargo test` at exit. The width therefore stays whatever libgomp derived, which is
/// darktable's own default; a caller that needs a specific width sets `OMP_NUM_THREADS`.
pub fn load_gomp() {
    use std::sync::Once;
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        unsafe extern "system" {
            fn SetDllDirectoryW(path: *const u16) -> i32;
        }
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/native-dll");
        let mut wide: Vec<u16> = dir.to_string_lossy().encode_utf16().collect();
        wide.push(0);
        unsafe {
            SetDllDirectoryW(wide.as_ptr());
        }
    });
}
