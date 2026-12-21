// toneequal twin.
// CPU LUT edges correct the native log2 seed. The guided box mean keeps the
// port's running sum and separately rounded reciprocal. EIGF and averaged
// guided blending follow the oracle's packed reciprocal/root and scalar-tail
// arithmetic. Scalar sqrt uses f64 to reproduce sqrtss rounding.

struct TeParams {
    op: u32,
    width: u32,
    height: u32,
    stride: u32,
    width_out: u32,
    height_out: u32,
    ch: u32,
    radius: u32,
    method: u32,
    blend: u32,
    flags: u32,
    lut_last: u32,
    exposure_boost: f32,
    fulcrum: f32,
    contrast: f32,
    feathering: f32,
    sampling: f32,
    quant_min: f32,
    quant_max: f32,
    min_float: f32,
    min_ev: f32,
    lut_res: f32,
    third_boost: f32,
    half_boost: f32,
    a0: f32,
    a1: f32,
    a2: f32,
    a3: f32,
    b1: f32,
    b2: f32,
    coefp: f32,
    coefn: f32,
    gmin: f32,
    scale_x: f32,
    scale_y: f32,
    quant_reciprocal: f32,
    reference_team: u32,
}

@group(0) @binding(0) var<storage, read> src: array<f32>;
@group(0) @binding(1) var<storage, read_write> dst: array<f32>;
@group(0) @binding(2) var<storage, read_write> scratch: array<f32>;
@group(0) @binding(3) var<storage, read> extra: array<f32>;
@group(0) @binding(4) var<storage, read> params: TeParams;
@group(0) @binding(5) var<storage, read> lut: array<f32>;
@group(0) @binding(6) var<storage, read_write> mm: array<atomic<u32>>;

fn hdiv(a: f32, b: f32) -> f32 { return f32(f64(a) / f64(b)); }

// Oracle virtual OpenMP chunk tails use scalar SSE instead of packed estimates.
fn packed_lane(k: u32, n: u32) -> bool {
    let q = n / params.reference_team;
    let r = n % params.reference_team;
    let boundary = (q + 1u) * r;
    if (k < boundary) { return (q % 2u == 1u) || (k % (q + 1u) != q); }
    return (q % 2u == 0u) || ((k - boundary) % max(q, 1u) != q - 1u);
}
fn div_cpu(x: f32, d: f32, packed: bool) -> f32 {
    if (!packed) { return hdiv(x, d); }
    let bits = bitcast<u32>(d);
    let exp = (bits >> 23u) & 255u;
    let sign = bits & 0x80000000u;
    if (exp == 255u || exp == 0u) { return bitcast<f32>(0x7fc00000u); }
    let offset = 2u * (params.lut_last + 1u);
    let mant = bitcast<u32>(lut[offset + ((bits >> 12u) & 2047u)]);
    let r = bitcast<f32>(sign | (max(253u, exp) - exp) << 23u | select(mant, 0u, exp >= 253u));
    return x * ((r + r) - (d * r) * r);
}
fn sqrt_cpu(x: f32, packed: bool) -> f32 {
    if (!packed) { return f32(sqrt(f64(x))); }
    if (x == 0.0) { return 0.0; }
    let bits = bitcast<u32>(x);
    let exp = i32((bits >> 23u) & 255u);
    let parity = (exp + 1) & 1;
    let shift = (127 + parity - exp) / 2;
    let offset = 2u * (params.lut_last + 1u) + 2048u;
    let r = bitcast<f32>(bitcast<u32>(lut[offset + u32(parity) * 2048u + ((bits >> 12u) & 2047u)]) + u32(shift * 0x800000));
    let xr = x * r;
    return (r * xr - 3.0) * (xr * -0.5);
}

fn nearby_i(v: f64) -> i32 {
    let two52 = f64(65536.0) * f64(65536.0) * f64(65536.0) * f64(16.0);
    let s = select(-two52, two52, v >= 0.0);
    return i32((v + s) - s);
}

fn pow2_i(n: i32) -> f64 {
    if (n >= 1023) { return f64(1e300) * f64(1e300); }
    if (n <= -1022) { return f64(0.0); }
    var e = n;
    var neg = false;
    if (e < 0) {
        neg = true;
        e = -e;
    }
    var s = f64(1.0);
    var p = f64(2.0);
    for (var i = 0u; i < 10u; i = i + 1u) {
        if ((e & 1) != 0) { s = s * p; }
        e = e >> 1;
        p = p * p;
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
    if (f >= 2.0) { f = f * 0.5; e = e + 1; }
    if (f < 1.0) {
        if (f < f64(1.0) / p64) { f = f * p64; e = e - 64; }
        if (f < f64(1.0) / p32) { f = f * p32; e = e - 32; }
        if (f < f64(1.0) / p16) { f = f * p16; e = e - 16; }
        if (f < f64(1.0) / 256.0) { f = f * 256.0; e = e - 8; }
        if (f < f64(1.0) / 16.0) { f = f * 16.0; e = e - 4; }
        if (f < 0.25) { f = f * 4.0; e = e - 2; }
        if (f < 1.0) { f = f * 2.0; e = e - 1; }
    }
    if (f > f64(1.4142135623730951)) { f = f * 0.5; e = e + 1; }
    let s = (f - 1.0) / (f + 1.0);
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

fn log2_f(x: f32) -> f32 {
    if (!(x > 0.0)) { return bitcast<f32>(0xff800000u); }
    let bits = bitcast<u32>(x);
    let exp = i32((bits >> 23u) & 0xffu) - 127;
    let mant = bitcast<f32>((bits & 0x7fffffu) | 0x3f800000u);
    let ln2 = f64(0.69314718055994530941723212145818);
    return f32(ln_cw(f64(mant)) / ln2 + f64(exp));
}

fn ucrt_poly(m: f32) -> f32 {
    let c1 = bitcast<f32>(0x3e79a416u);
    let c3 = bitcast<f32>(0x3f754413u);
    let c4 = bitcast<f32>(0x3e8f2a5au);
    let c6 = bitcast<f32>(0x3da1a0cfu);
    let t2a = m * c1;
    let t3 = m * 1.5;
    let t2b = t2a + c3;
    let t0 = m + c4;
    let t2c = t2b * m;
    let half_m = m * 0.5;
    let t2d = t2c + c6;
    let t2 = hdiv(t2d, t0);
    let sq = t2 * t2;
    let t4 = hdiv(half_m, t2) + sq;
    let t3b = hdiv(t3, t4) + t2;
    return t3b * 0.5;
}

fn cbrt_ucrt(x: f32) -> f32 {
    let u = bitcast<u32>(x);
    let exp = (u >> 23u) & 0xffu;
    if (exp == 0u || exp == 0xffu) { return x; }
    let mant = u & 0x7fffffu;
    var m = bitcast<f32>((0x7eu << 23u) | mant);
    var bx = i32(exp) - 126;
    var edi = 0;
    let q0 = bx / 3;
    if (q0 * 3 != bx) {
        bx = bx + 1;
        edi = edi - 1;
        let q1 = bx / 3;
        if (q1 * 3 != bx) {
            bx = bx + 1;
            edi = edi - 1;
        }
    }
    if (edi != 0) {
        let mu = bitcast<u32>(m);
        let me = i32((mu >> 23u) & 0xffu) + edi;
        m = bitcast<f32>((mu & 0x807fffffu) | (u32(me) << 23u));
    }
    let y = ucrt_poly(m);
    let quot = bx / 3;
    let yu = bitcast<u32>(y);
    let ye = i32((yu >> 23u) & 0xffu) + quot;
    var out = (yu & 0x807fffffu) | (u32(ye) << 23u);
    if ((u & 0x80000000u) != 0u) { out = out | 0x80000000u; }
    return bitcast<f32>(out);
}

fn round_half_away(x: f32) -> f32 {
    let bits = bitcast<u32>(x);
    let sign = bits & 0x80000000u;
    let mag = bitcast<f32>(bits & 0x7fffffffu);
    if (mag >= bitcast<f32>(0x5f000000u)) { return x; }
    let t = i32(mag + bitcast<f32>(0x3effffffu));
    return bitcast<f32>(bitcast<u32>(f32(t)) | sign);
}

fn load4(buf: u32, i: u32, ch: u32) -> vec4<f32> {
    var v = vec4<f32>(0.0);
    if (buf == 0u) {
        v.x = src[i];
        if (ch > 1u) { v.y = src[i + 1u]; }
        if (ch > 2u) { v.z = src[i + 2u]; v.w = src[i + 3u]; }
    } else {
        v.x = scratch[i];
        if (ch > 1u) { v.y = scratch[i + 1u]; }
        if (ch > 2u) { v.z = scratch[i + 2u]; v.w = scratch[i + 3u]; }
    }
    return v;
}

fn store_scratch(i: u32, v: vec4<f32>, ch: u32) {
    scratch[i] = v.x;
    if (ch > 1u) { scratch[i + 1u] = v.y; }
    if (ch > 2u) { scratch[i + 2u] = v.z; scratch[i + 3u] = v.w; }
}

fn store_scaled(i: u32, l: vec4<f32>, hits: u32, ch: u32) {
    let inv = hdiv(1.0, f32(hits));
    dst[i] = l.x * inv;
    if (ch > 1u) { dst[i + 1u] = l.y * inv; }
    if (ch > 2u) { dst[i + 2u] = l.z * inv; dst[i + 3u] = l.w * inv; }
}

fn acc_add(l: vec4<f32>, v: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(l.x + v.x, l.y + v.y, l.z + v.z, l.w + v.w);
}

fn acc_sub(l: vec4<f32>, v: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(l.x - v.x, l.y - v.y, l.z - v.z, l.w - v.w);
}

fn clampf(a: f32, mn: f32, mx: f32) -> f32 {
    if (a >= mn) {
        if (a <= mx) { return a; }
        return mx;
    }
    return mn;
}

fn bk_min(k: u32) -> f32 { return bitcast<f32>(atomicLoad(&mm[k * 2u])); }
fn bk_max(k: u32) -> f32 { return bitcast<f32>(atomicLoad(&mm[k * 2u + 1u])); }

fn extend_bounds(k: u32, v: f32) {
    let bits = bitcast<u32>(v);
    atomicMin(&mm[k * 2u], bits);
    atomicMax(&mm[k * 2u + 1u], bits);
}

@compute @workgroup_size(16, 16, 1)
fn lum(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= params.width || gid.y >= params.height) { return; }
    let base = (gid.y * params.stride + gid.x) * 4u;
    let p0 = src[base];
    let p1 = src[base + 1u];
    let p2 = src[base + 2u];
    let m = params.method;
    var raw = 0.0;
    if (m == 0u) {
        raw = ((p2 + p0) + p1) * params.third_boost;
    } else if (m == 1u) {
        let mx = max(max(p0, p1), p2);
        let mn = min(min(p0, p1), p2);
        raw = (mx + mn) * params.half_boost;
    } else if (m == 2u) {
        raw = max(max(p0, p1), p2) * params.exposure_boost;
    } else if (m == 3u) {
        raw = ((abs(p2) + abs(p0)) + abs(p1)) * params.exposure_boost;
    } else if (m == 4u) {
        let sum = (p2 * p2 + p0 * p0) + p1 * p1;
        raw = f32(sqrt(f64(sum))) * params.exposure_boost;
    } else if (m == 5u) {
        let a0 = abs(p0);
        let a1 = abs(p1);
        let a2 = abs(p2);
        let numerator = (a2 * (p2 * p2) + a0 * (p0 * p0)) + a1 * (p1 * p1);
        let denominator = (p0 * p0 + p2 * p2) + p1 * p1;
        raw = hdiv(params.exposure_boost * numerator, denominator);
    } else if (m == 6u) {
        let lumv = (abs(p2) * abs(p0)) * abs(p1);
        raw = cbrt_ucrt(lumv) * params.exposure_boost;
    } else {
        return;
    }
    let shaped = max((raw - params.fulcrum) * params.contrast + params.fulcrum, params.min_float);
    dst[gid.y * params.width + gid.x] = shaped;
}

@compute @workgroup_size(16, 16, 1)
fn apply(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= params.width || gid.y >= params.height) { return; }
    let lumv = extra[gid.y * params.width + gid.x];
    var idx = params.lut_last;
    if (lumv >= 0.0 && lumv < 1.0) {
        let e = max(log2(max(lumv, params.min_float)), params.min_ev);
        let scaled = (e - params.min_ev) * params.lut_res;
        idx = min(u32(round_half_away(scaled)), params.lut_last);
        let edges = params.lut_last + 1u;
        while (idx > 0u && lumv < lut[edges + idx]) { idx -= 1u; }
        while (idx < params.lut_last && lumv >= lut[edges + idx + 1u]) { idx += 1u; }
    }
    let g = lut[idx];
    let base = (gid.y * params.stride + gid.x) * 4u;
    dst[base] = g * src[base];
    dst[base + 1u] = g * src[base + 1u];
    dst[base + 2u] = g * src[base + 2u];
    dst[base + 3u] = g * src[base + 3u];
}

@compute @workgroup_size(16, 16, 1)
fn bilinear(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= params.width_out || gid.y >= params.height_out) { return; }
    let width_in = params.width;
    let height_in = params.height;
    if (width_in == 0u || height_in == 0u) { return; }
    let x_in = f32(gid.x) * params.scale_x;
    let y_in = f32(gid.y) * params.scale_y;
    var x_prev = u32(floor(x_in));
    var y_prev = u32(floor(y_in));
    var x_next = x_prev + 1u;
    var y_next = y_prev + 1u;
    if (x_prev >= width_in) { x_prev = width_in - 1u; }
    if (x_next >= width_in) { x_next = width_in - 1u; }
    if (y_prev >= height_in) { y_prev = height_in - 1u; }
    if (y_next >= height_in) { y_next = height_in - 1u; }
    let ch = params.ch;
    let dy_next = f32(y_next) - y_in;
    let dy_prev = (y_in + 1.0) - f32(y_next);
    let dx_next = f32(x_next) - x_in;
    let dx_prev = (x_in + 1.0) - f32(x_next);
    let out_i = (gid.y * params.width_out + gid.x) * ch;
    for (var c = 0u; c < ch; c = c + 1u) {
        let nw = src[(y_prev * width_in + x_prev) * ch + c];
        let ne = src[(y_prev * width_in + x_next) * ch + c];
        let se = src[(y_next * width_in + x_next) * ch + c];
        let sw = src[(y_next * width_in + x_prev) * ch + c];
        dst[out_i + c] = dy_prev * (sw * dx_next + se * dx_prev) + dy_next * (nw * dx_next + ne * dx_prev);
    }
}

@compute @workgroup_size(16, 16, 1)
fn pack(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= params.width || gid.y >= params.height) { return; }
    let i = gid.y * params.width + gid.x;
    if (params.flags == 1u) {
        let p = src[i];
        let p2 = p * p;
        let base = i * params.ch;
        dst[base] = p;
        dst[base + 1u] = p2;
        extend_bounds(0u, p);
        extend_bounds(1u, p2);
        if (params.ch == 4u) {
            let m = extra[i];
            let pm = p * m;
            dst[base + 2u] = m;
            dst[base + 3u] = pm;
            extend_bounds(2u, m);
            extend_bounds(3u, pm);
        }
    } else {
        let g = src[i];
        let m = extra[i];
        dst[i * 4u] = g;
        dst[i * 4u + 1u] = m;
        dst[i * 4u + 2u] = g * g;
        dst[i * 4u + 3u] = g * m;
    }
}

@compute @workgroup_size(1, 1, 1)
fn mm_init(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x != 0u) { return; }
    let bits = bitcast<u32>(params.gmin);
    atomicStore(&mm[0], bits);
    atomicStore(&mm[1], 0u);
    atomicStore(&mm[2], bits);
    atomicStore(&mm[3], 0u);
    atomicStore(&mm[4], bits);
    atomicStore(&mm[5], 0u);
    atomicStore(&mm[6], bits);
    atomicStore(&mm[7], 0u);
}

@compute @workgroup_size(64, 1, 1)
fn box_row(@builtin(global_invocation_id) gid: vec3<u32>) {
    let row = gid.x;
    if (row >= params.height || params.width == 0u) { return; }
    let width = params.width;
    let ch = params.ch;
    let radius = params.radius;
    let row_base = row * width * ch;
    var l = vec4<f32>(0.0);
    var hits = 0u;
    let wide = min(radius, width);
    for (var x = 0u; x < wide; x = x + 1u) {
        hits = hits + 1u;
        let v = load4(0u, row_base + x * ch, ch);
        store_scratch(row_base + x * ch, v, ch);
        l = acc_add(l, v);
    }
    var x = 0u;
    loop {
        if (!(x <= radius && (x + radius) < width)) { break; }
        let np = x + radius;
        hits = hits + 1u;
        let v = load4(0u, row_base + np * ch, ch);
        store_scratch(row_base + np * ch, v, ch);
        l = acc_add(l, v);
        store_scaled(row_base + x * ch, l, hits, ch);
        x = x + 1u;
    }
    loop {
        if (!(x <= radius && x < width)) { break; }
        store_scaled(row_base + x * ch, l, hits, ch);
        x = x + 1u;
    }
    loop {
        if (!(x + radius < width)) { break; }
        let op = x - radius - 1u;
        let np = x + radius;
        let old = load4(1u, row_base + op * ch, ch);
        l = acc_sub(l, old);
        let v = load4(0u, row_base + np * ch, ch);
        store_scratch(row_base + np * ch, v, ch);
        l = acc_add(l, v);
        store_scaled(row_base + x * ch, l, hits, ch);
        x = x + 1u;
    }
    loop {
        if (!(x < width)) { break; }
        let op = x - radius - 1u;
        hits = hits - 1u;
        let old = load4(1u, row_base + op * ch, ch);
        l = acc_sub(l, old);
        store_scaled(row_base + x * ch, l, hits, ch);
        x = x + 1u;
    }
}

@compute @workgroup_size(16, 16, 1)
fn transpose(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= params.width || gid.y >= params.height) { return; }
    let ch = params.ch;
    let sbase = (gid.y * params.width + gid.x) * ch;
    let dbase = (gid.x * params.height + gid.y) * ch;
    for (var c = 0u; c < ch; c = c + 1u) {
        dst[dbase + c] = src[sbase + c];
    }
}

@compute @workgroup_size(16, 16, 1)
fn var_ab(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= params.width || gid.y >= params.height) { return; }
    let i = gid.y * params.width + gid.x;
    let b = i * 4u;
    let i0 = src[b];
    let i1 = src[b + 1u];
    let i2 = src[b + 2u];
    let i3 = src[b + 3u];
    let d = max((i2 + params.feathering) - i0 * i0, 1e-15);
    let a = div_cpu(i3 - i0 * i1, d, packed_lane(i, params.width * params.height));
    let bb = i1 - a * i0;
    dst[i * 2u] = a;
    dst[i * 2u + 1u] = bb;
}

@compute @workgroup_size(16, 16, 1)
fn blend(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= params.width || gid.y >= params.height) { return; }
    let k = gid.y * params.width + gid.x;
    let image = dst[k];
    let packed = packed_lane(k, params.width * params.height);
    let base = k * select(2u, params.ch, params.flags == 1u);
    let s0 = src[base];
    let s1 = src[base + 1u];
    var a: f32;
    var b: f32;
    var mixed: f32;
    if ((params.flags & 1u) != 0u) {
        let norm = max(s0 * image, 1e-6);
        let nvar = div_cpu(s1, norm, packed);
        if (params.ch == 4u) {
            let avg_m = src[base + 2u];
            let norm_m = max(avg_m * extra[k], 1e-6);
            a = div_cpu(src[base + 3u], sqrt_cpu(norm * norm_m, packed) * (nvar + params.feathering), packed);
            mixed = (image * a + avg_m) - s0 * a;
        } else {
            a = div_cpu(nvar, nvar + params.feathering, packed);
            mixed = s0 * (1.0 - a) + image * a;
        }
    } else {
        a = s0;
        b = s1;
        mixed = image * a + b;
    }
    if (params.blend == 0u) {
        dst[k] = select(params.min_float, mixed, mixed >= params.min_float);
    } else {
        dst[k] = sqrt_cpu(image * select(params.min_float, mixed, mixed >= params.min_float), packed);
    }
}

@compute @workgroup_size(16, 16, 1)
fn var_finish(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= params.width || gid.y >= params.height) { return; }
    let i = (gid.y * params.width + gid.x) * params.ch;
    let avg = dst[i];
    dst[i + 1u] = dst[i + 1u] - avg * avg;
    if (params.ch == 4u) {
        dst[i + 3u] = dst[i + 3u] - avg * dst[i + 2u];
    }
}

fn gauss_line(line: u32, vertical: bool) {
    let width = params.width;
    let height = params.height;
    let ch = params.ch;
    if (ch == 0u || ch > 4u) { return; }
    var xp: array<f32, 4>;
    var yb: array<f32, 4>;
    var yp: array<f32, 4>;
    var lower: array<f32, 4>;
    var upper: array<f32, 4>;
    for (var k = 0u; k < ch; k = k + 1u) {
        lower[k] = bk_min(k);
        upper[k] = bk_max(k);
        var sidx = line * ch + k;
        if (!vertical) { sidx = line * width * ch + k; }
        let s = clampf(src[sidx], lower[k], upper[k]);
        xp[k] = s;
        yb[k] = s * params.coefp;
        yp[k] = yb[k];
    }
    let inner = select(width, height, vertical);
    for (var j = 0u; j < inner; j = j + 1u) {
        var offset = (j * width + line) * ch;
        if (!vertical) { offset = (line * width + j) * ch; }
        for (var k = 0u; k < ch; k = k + 1u) {
            let xc = clampf(src[offset + k], lower[k], upper[k]);
            let yc = select((params.a0 * xc + params.a1 * xp[k]) - (params.b1 * yp[k] + params.b2 * yb[k]), (params.a0 * xc - params.b1 * yp[k]) + (params.a1 * xp[k] - params.b2 * yb[k]), ch == 4u || k == 0u);
            dst[offset + k] = yc;
            xp[k] = xc;
            yb[k] = yp[k];
            yp[k] = yc;
        }
    }
    var xn: array<f32, 4>;
    var xa: array<f32, 4>;
    var yn: array<f32, 4>;
    var ya: array<f32, 4>;
    for (var k = 0u; k < ch; k = k + 1u) {
        var sidx = ((height - 1u) * width + line) * ch + k;
        if (!vertical) { sidx = ((line + 1u) * width - 1u) * ch + k; }
        let s = clampf(src[sidx], lower[k], upper[k]);
        xn[k] = s;
        xa[k] = s;
        yn[k] = s * params.coefn;
        ya[k] = yn[k];
    }
    var j = inner - 1u;
    loop {
        var offset = (j * width + line) * ch;
        if (!vertical) { offset = (line * width + j) * ch; }
        for (var k = 0u; k < ch; k = k + 1u) {
            let xc = clampf(src[offset + k], lower[k], upper[k]);
            let yc = select((params.a2 * xn[k] + params.a3 * xa[k]) - (params.b1 * yn[k] + params.b2 * ya[k]), (params.a2 * xn[k] - params.b1 * yn[k]) + (params.a3 * xa[k] - params.b2 * ya[k]), ch == 4u || k == 0u);
            xa[k] = xn[k];
            xn[k] = xc;
            ya[k] = yn[k];
            yn[k] = yc;
            dst[offset + k] = dst[offset + k] + yc;
        }
        if (j == 0u) { break; }
        j = j - 1u;
    }
}

@compute @workgroup_size(64, 1, 1)
fn gauss_col(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= params.width || params.height == 0u) { return; }
    gauss_line(gid.x, true);
}

@compute @workgroup_size(64, 1, 1)
fn gauss_row(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= params.height || params.width == 0u) { return; }
    gauss_line(gid.x, false);
}

@compute @workgroup_size(16, 16, 1)
fn quant(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= params.width || gid.y >= params.height) { return; }
    let i = gid.y * params.width + gid.x;
    if (params.sampling == 0.0) {
        dst[i] = src[i];
        return;
    }
    if (params.op > 0u) {
        let offset = 2u * (params.lut_last + 1u) + 6144u;
        var lo = 0u;
        var hi = params.op;
        while (lo + 1u < hi) {
            let mid = (lo + hi) / 2u;
            if (src[i] >= lut[offset + 2u * mid]) { lo = mid; }
            else { hi = mid; }
        }
        dst[i] = lut[offset + 2u * lo + 1u];
        return;
    }
    var q: f32;
    if (params.sampling == 1.0) {
        q = exp2(floor(log2_f(src[i])));
    } else {
        q = exp2(floor(log2_f(src[i]) * params.quant_reciprocal) * params.sampling);
    }
    dst[i] = max(min(q, params.quant_max), params.quant_min);
}


