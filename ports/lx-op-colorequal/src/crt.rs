//! UCRT math, the imports `libcolorequal.dll` and `libdarktable.dll` tail-call.
//! Rust `f32::{exp,powf,sin,cos,atan2,hypot}` does not match UCRT. `sqrtf` is `sqrtss`.

#[link(name = "ucrt")]
unsafe extern "C" {
    #[link_name = "expf"]
    fn c_expf(x: f32) -> f32;
    #[link_name = "exp2f"]
    fn c_exp2f(x: f32) -> f32;
    #[link_name = "powf"]
    fn c_powf(x: f32, y: f32) -> f32;
    #[link_name = "sinf"]
    fn c_sinf(x: f32) -> f32;
    #[link_name = "cosf"]
    fn c_cosf(x: f32) -> f32;
    #[link_name = "tanf"]
    fn c_tanf(x: f32) -> f32;
    #[link_name = "atan2f"]
    fn c_atan2f(y: f32, x: f32) -> f32;
    #[link_name = "_hypot"]
    fn c_hypot(x: f64, y: f64) -> f64;
    #[link_name = "floorf"]
    fn c_floorf(x: f32) -> f32;
    #[link_name = "roundf"]
    fn c_roundf(x: f32) -> f32;
    #[link_name = "fminf"]
    fn c_fminf(x: f32, y: f32) -> f32;
    #[link_name = "fmaxf"]
    fn c_fmaxf(x: f32, y: f32) -> f32;
    #[link_name = "floor"]
    fn c_floor(x: f64) -> f64;
    #[link_name = "ceil"]
    fn c_ceil(x: f64) -> f64;
    #[link_name = "exp"]
    fn c_exp(x: f64) -> f64;
}

#[inline]
pub fn exp(x: f32) -> f32 { unsafe { c_expf(x) } }
#[inline]
pub fn exp2(x: f32) -> f32 { unsafe { c_exp2f(x) } }
#[inline]
pub fn pow(x: f32, y: f32) -> f32 { unsafe { c_powf(x, y) } }
#[inline]
pub fn sin(x: f32) -> f32 { unsafe { c_sinf(x) } }
#[inline]
pub fn cos(x: f32) -> f32 { unsafe { c_cosf(x) } }
#[inline]
pub fn tan(x: f32) -> f32 { unsafe { c_tanf(x) } }
#[inline]
pub fn atan2(y: f32, x: f32) -> f32 { unsafe { c_atan2f(y, x) } }
/// The colorequal DLL imports `_hypot` (double). `hypotf` is not in its import table.
#[inline]
pub fn hypot(x: f32, y: f32) -> f32 { unsafe { c_hypot(x as f64, y as f64) as f32 } }
#[inline]
pub fn floor(x: f32) -> f32 { unsafe { c_floorf(x) } }
#[inline]
pub fn round(x: f32) -> f32 { unsafe { c_roundf(x) } }
#[inline]
pub fn fmin(x: f32, y: f32) -> f32 { unsafe { c_fminf(x, y) } }
#[inline]
pub fn fmax(x: f32, y: f32) -> f32 { unsafe { c_fmaxf(x, y) } }
#[inline]
pub fn floor_f64(x: f64) -> f64 { unsafe { c_floor(x) } }
#[inline]
pub fn ceil_f64(x: f64) -> f64 { unsafe { c_ceil(x) } }
#[inline]
pub fn exp_f64(x: f64) -> f64 { unsafe { c_exp(x) } }

pub const M_PI_F: f32 = 3.14159265358979323846;
pub const DT_2PI_F: f32 = 6.28318530717958647693;
pub const LUT_ELEM: usize = 512;
pub const NORM_MIN: f32 = 1.52587890625e-05;
pub const FLT_MIN: f32 = f32::MIN;
pub const NODES: usize = 8;
pub const SATSIZE: i32 = 4096;

/// GLib `MAX`: NaN on the left falls through to the right-hand value.
#[inline]
pub fn gmax(a: f32, b: f32) -> f32 { if a > b { a } else { b } }
#[inline]
pub fn gmin(a: f32, b: f32) -> f32 { if a < b { a } else { b } }
#[inline]
pub fn gmax_i(a: i32, b: i32) -> i32 { if a > b { a } else { b } }
#[inline]
pub fn gmin_i(a: i32, b: i32) -> i32 { if a < b { a } else { b } }

/// GLib `CLAMP`. Does not sanitise NaN (both comparisons fail, so `x` is returned).
#[inline]
pub fn gclamp(x: f32, low: f32, high: f32) -> f32 {
    if x > high { high } else if x < low { low } else { x }
}

/// `CLAMPF` (`common/math.h:80`). NaN compares false and becomes `mn`.
#[inline]
pub fn clampf(a: f32, mn: f32, mx: f32) -> f32 {
    if a >= mn { if a <= mx { a } else { mx } } else { mn }
}

/// `CLIP` (`common/math.h:73`). NaN becomes 0.
#[inline]
pub fn clip01(x: f32) -> f32 {
    if x >= 0.0 { if x <= 1.0 { x } else { 1.0 } } else { 0.0 }
}

#[inline]
pub fn sqrf(a: f32) -> f32 { a * a }

/// `interpolatef` (`common/math.h:141`): `a * (b - c) + c`.
#[inline]
pub fn interpolate(a: f32, b: f32, c: f32) -> f32 { a * (b - c) + c }
