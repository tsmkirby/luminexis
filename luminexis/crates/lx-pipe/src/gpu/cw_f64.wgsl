// Cody-Waite log/exp used by the Vulkan f64 twins of channel mixer and tone equalizer.

fn f64c(x: f32) -> f64 { return f64(x); }

fn nearby_i(v: f64) -> i32 {
    let two52 = f64(65536.0) * f64(65536.0) * f64(65536.0) * f64(16.0);
    if (v >= 0.0) { return i32(v + 0.5); }
    return i32(v - 0.5);
}

fn pow2_i(n: i32) -> f64 {
    if (n >= 1023) { return f64(1e300) * f64(1e300); }
    if (n <= -1022) { return f64(0.0); }
    var s = f64(1.0);
    var p = f64(2.0);
    var e = n;
    let neg = e < 0;
    if (neg) { e = -e; }
    for (var i = 0; i < 11; i = i + 1) {
        if ((e & 1) != 0) { s = s * p; }
        p = p * p;
        e = e / 2;
    }
    if (neg) { s = f64(1.0) / s; }
    return s;
}

fn ln_cw(x: f64) -> f64 {
    let ln2_hi = f64(0.69314718036912382);
    let ln2_lo = f64(1.9082149292705877e-10);
    let p64 = f64(65536.0) * f64(65536.0) * f64(65536.0) * f64(65536.0);
    let p32 = f64(65536.0) * f64(65536.0);
    let p16 = f64(65536.0);
    var f = x;
    var e: i32 = 0;
    if (f >= p64) { f = f / p64; e = e + 64; }
    if (f >= p32) { f = f / p32; e = e + 32; }
    if (f >= p16) { f = f / p16; e = e + 16; }
    if (f >= 256.0) { f = f / 256.0; e = e + 8; }
    if (f >= 16.0) { f = f / 16.0; e = e + 4; }
    if (f >= 4.0) { f = f / 4.0; e = e + 2; }
    if (f >= 2.0) { f = f / 2.0; e = e + 1; }
    if (f < f64(1.0)) {
        if (f < f64(1.0) / p64) { f = f * p64; e = e - 64; }
        if (f < f64(1.0) / p32) { f = f * p32; e = e - 32; }
        if (f < f64(1.0) / p16) { f = f * p16; e = e - 16; }
        if (f < f64(1.0) / 256.0) { f = f * 256.0; e = e - 8; }
        if (f < f64(1.0) / 16.0) { f = f * 16.0; e = e - 4; }
        if (f < 0.25) { f = f * 4.0; e = e - 2; }
        if (f < 1.0) { f = f * 2.0; e = e - 1; }
    }
    if (f > f64(1.4142135623730951)) { f = f * 0.5; e = e + 1; }
    let s = (f - f64(1.0)) / (f + f64(1.0));
    let s2 = s * s;
    var term = s;
    var acc = f64(0.0);
    for (var n = 0; n < 20; n = n + 1) {
        acc = acc + term / f64(2 * n + 1);
        term = term * s2;
    }
    let ee = f64(e);
    return (f64(2.0) * acc + ee * ln2_hi) + ee * ln2_lo;
}

fn exp_cw(a: f64) -> f64 {
    let ln2_hi = f64(0.69314718036912382);
    let ln2_lo = f64(1.9082149292705877e-10);
    let inv_ln2 = f64(1.4426950408889634);
    let n = nearby_i(a * inv_ln2);
    let nf = f64(n);
    var r = a - nf * ln2_hi;
    r = r - nf * ln2_lo;
    var term = f64(1.0);
    var acc = f64(1.0);
    for (var k = 1; k < 20; k = k + 1) {
        term = term * r / f64(k);
        acc = acc + term;
    }
    return acc * pow2_i(n);
}
