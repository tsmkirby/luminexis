//! The vectors against this machine's C runtime.
#![cfg(all(windows, target_arch = "x86_64"))]

use lx_vmath::{angles, avx2};
use std::arch::x86_64::*;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

fn lanes(x: [f32; 8], f: impl Fn(__m256) -> __m256) -> [f32; 8] {
    // SAFETY: every test returns early without AVX2 and FMA.
    unsafe {
        let mut out = [0.0; 8];
        _mm256_storeu_ps(out.as_mut_ptr(), f(_mm256_loadu_ps(x.as_ptr())));
        out
    }
}

fn same(a: f32, b: f32) -> bool {
    a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan())
}

fn mix(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// Groups of eight for which `ok` is false, over all threads.
fn failures(groups: u64, ok: impl Fn(u64) -> bool + Sync) -> u64 {
    let (at, bad) = (AtomicU64::new(0), AtomicU64::new(0));
    const RUN: u64 = 1 << 12;
    std::thread::scope(|scope| {
        for _ in 0..std::thread::available_parallelism().map_or(1, |n| n.get()) {
            scope.spawn(|| loop {
                let start = at.fetch_add(RUN, Relaxed);
                if start >= groups { break; }
                let missed = (start..(start + RUN).min(groups)).filter(|&i| !ok(i)).count();
                bad.fetch_add(missed as u64, Relaxed);
            });
        }
    });
    bad.into_inner()
}

fn check(groups: u64, base: impl Fn(u64, u64) -> u32 + Sync) {
    if !lx_vmath::available() {
        eprintln!("this runtime or processor keeps the scalar path");
        return;
    }
    let input = |i: u64| -> [f32; 8] { std::array::from_fn(|lane| f32::from_bits(base(i, lane as u64))) };
    let agree = |got: [f32; 8], want: [f32; 8]| (0..8).all(|l| same(got[l], want[l]));
    assert_eq!(0, failures(groups, |i| {
        let x = input(i);
        agree(lanes(x, |x| unsafe { avx2::exp(x) }), x.map(f32::exp))
    }), "exp");
    assert_eq!(0, failures(groups, |i| {
        let x = input(i);
        agree(lanes(x, |x| unsafe { avx2::cbrt(x) }), x.map(f32::cbrt))
    }), "cbrt");
    // Every fixed exponent of the ported kernels.
    for y in [0.41012058_f32, 0.6316513, 1.5831518, 0.65239978, 0.65239975, -0.65239978, 0.6007557,
        1.3365422, 0.83228505, 0.15930176, 134.03438, 2.4, 1.0 / 2.4, 1.0, 0.0] {
        assert_eq!(0, failures(groups, |i| {
            let x = input(i);
            agree(lanes(x, |x| unsafe { avx2::powf(x, y) }), x.map(|x| x.powf(y)))
        }), "powf {y}");
        assert_eq!(0, failures(groups, |i| {
            let x = input(i);
            let up = lanes(x, |x| unsafe { avx2::powf_both(x, y).0 });
            let down = lanes(x, |x| unsafe { avx2::powf_both(x, y).1 });
            (0..8).all(|l| same(up[l], x[l].powf(y)) && same(down[l], x[l].powf(-y)))
        }), "powf_both {y}");
    }
}

#[test]
fn sampled_inputs_match() {
    check(1 << 17, |i, lane| mix(i * 8 + lane) as u32);
    check(1 << 17, |i, lane| 0x3900_0000 + mix(i * 8 + lane) as u32 % 0x0900_0000);
    if !lx_vmath::available() { return; }
    assert_eq!(0, failures(1 << 20, |i| {
        let any = |k: u64| f32::from_bits(mix(i * 32 + k) as u32);
        let y = if i % 2 == 0 { any(31) } else { (mix(i) as u32 as f32 / u32::MAX as f32 - 0.3) * 6.0 };
        let x: [f32; 8] = std::array::from_fn(|l| if l < 4 { any(l as u64) } else { any(l as u64).abs().sqrt().sqrt() });
        let z: [f32; 8] = std::array::from_fn(|l| any(8 + l as u64));
        let pow = lanes(x, |x| unsafe { avx2::powf(x, y) });
        let hypot = lanes(x, |x| unsafe { avx2::hypot(x, _mm256_loadu_ps(z.as_ptr())) });
        (0..8).all(|l| same(pow[l], x[l].powf(y)) && same(hypot[l], x[l].hypot(z[l])))
    }));
}

/// Every f32 for `exp`, `cbrt` and for each fixed exponent. About a minute on 32 threads.
#[test]
#[ignore = "exhaustive"]
fn all_inputs_match() {
    check(1 << 29, |i, lane| (i * 8 + lane) as u32);
}

fn angles_match(groups: u64, x: impl Fn(u64, u64) -> f32 + Sync, y: impl Fn(u64, u64) -> f32 + Sync) {
    if !lx_vmath::angles() { return; }
    assert_eq!(0, failures(groups, |i| {
        let x: [f32; 8] = std::array::from_fn(|lane| x(i, lane as u64));
        let y: [f32; 8] = std::array::from_fn(|lane| y(i, lane as u64));
        let sine = lanes(x, |x| unsafe { angles::sin_cos(x).0 });
        let cosine = lanes(x, |x| unsafe { angles::sin_cos(x).1 });
        let angle = lanes(x, |x| unsafe { angles::atan2(_mm256_loadu_ps(y.as_ptr()), x) });
        (0..8).all(|l| same(sine[l], x[l].sin()) && same(cosine[l], x[l].cos()) && same(angle[l], y[l].atan2(x[l])))
    }));
}

#[test]
fn sampled_angles_match() {
    // This machine is the one the series were read from, so the fast path must be on.
    if lx_vmath::available() { assert!(lx_vmath::angles(), "the runtime has other angle functions"); }
    let bits = |i: u64, k: u64| mix(i * 16 + k);
    let unit = |v: u64| v as u32 as f32 / u32::MAX as f32 - 0.5;
    angles_match(1 << 20, |i, l| f32::from_bits(bits(i, l) as u32), |i, l| f32::from_bits(bits(i, 8 + l) as u32));
    angles_match(1 << 22, |i, l| unit(bits(i, l)) * 7.0, |i, l| unit(bits(i, 8 + l)) * 3.0);
    // Equal and nearly equal sizes, exact steps, exponents at the limits of each branch.
    angles_match(1 << 20, |i, l| unit(bits(i, l)), |i, l| {
        let x = unit(bits(i, l));
        let r = bits(i, 8 + l);
        let near = f32::from_bits(x.to_bits().wrapping_add((r % 5) as u32).wrapping_sub(2));
        match r >> 8 & 7 { 0 => near, 1 => -near, 2 => x * ((r >> 16) % 257) as f32 / 256.0, 3 => 0.0, 4 => -0.0,
            5 => x * 2f32.powi((r >> 16) as i32 % 30), 6 => x * 2f32.powi(-((r >> 16) as i32 % 30)), _ => x * 1e-4 }
    });
}

/// Every f32 for `sin` and `cos`, and eight billion pairs for `atan2`.
#[test]
#[ignore = "exhaustive"]
fn all_angles_match() {
    angles_match(1 << 29, |i, l| f32::from_bits((i * 8 + l) as u32), |i, l| f32::from_bits(mix(i * 8 + l) as u32));
    let near = |v: u64| f32::from_bits((v as u32 & 0x87ff_ffff) | 0x3800_0000);
    angles_match(1 << 29, |i, l| near(mix(i * 16 + l)), |i, l| near(mix(i * 16 + 8 + l)));
}
