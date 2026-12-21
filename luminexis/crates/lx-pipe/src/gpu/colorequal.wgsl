// colorequal twin: pointwise UCS, the guided-filter regression, and the finish.
// The IIR blur is gauss.wgsl. LUTs come from the exact CPU commit path, including its gamut table.
// Saturation weights are the CPU logistic table.
// The Vulkan SPIR-V path disables contraction for the CPU's separately rounded operations.
const native_rounding = false;

struct CeParams {
    width: u32,
    height: u32,
    stride: u32,
    use_filter: u32,
    white: f32,
    sat_shift: f32,
    bright_shift: f32,
    gradient_amp: f32,
    input_m: array<f32, 16>,
    output_m: array<f32, 16>,
}

struct Dim {
    width: u32,
    height: u32,
    stride: u32,
    flags: u32,
    eps: f32,
    src_w: u32,
    src_h: u32,
    src_stride: u32,
    dst_w: u32,
    dst_h: u32,
    dst_stride: u32,
    ch: u32,
}

@group(0) @binding(0) var<storage, read> src: array<vec4<f32>>;
@group(0) @binding(1) var<storage, read_write> uv: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read_write> pack: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read_write> corr: array<vec4<f32>>;
@group(0) @binding(4) var<storage, read_write> cov: array<vec4<f32>>;
@group(0) @binding(5) var<storage, read_write> coeff: array<vec4<f32>>;
@group(0) @binding(6) var<storage, read_write> abuf: array<vec4<f32>>;
@group(0) @binding(7) var<storage, read_write> bbuf: array<vec4<f32>>;
@group(0) @binding(8) var<storage, read_write> image: array<vec4<f32>>;
@group(0) @binding(9) var<storage, read> luts: array<f32>;
@group(0) @binding(10) var<storage, read> weights: array<f32>;
@group(0) @binding(11) var<storage, read> params: CeParams;
@group(0) @binding(12) var<storage, read> dim: Dim;

fn norm_min() -> f32 { return bitcast<f32>(0x37800000u); }
const M_PI: f32 = 3.141592653589793;
const DT_2PI: f32 = 6.283185307179586;
const L_RANGE: f32 = 2.098883786377;
const L_LIMIT: f32 = 2.09885;
const CHROMA: f32 = 15.932993652962535;
const L_EXP: f32 = 0.6523997524738018;
const M_EXP: f32 = 0.6007557017508491;
const M_INV: f32 = 0.8322850678616855;
const Y_EXP: f32 = 0.631651345306265;
const Y_OFF: f32 = 1.12426773749357;
const Y_INV: f32 = 1.5831518565279648;
const HK: f32 = 1.33654221029386;
const D65X: f32 = 0.31271;
const D65Y: f32 = 0.32902;

fn at(y: u32, x: u32, stride: u32) -> u32 { return y * stride + x; }
fn gmin(a: f32, b: f32) -> f32 { if (a < b) { return a; } return b; }
fn gmax(a: f32, b: f32) -> f32 { if (a > b) { return a; } return b; }
fn fmin(a: f32, b: f32) -> f32 {
    if (a != a) { return b; }
    if (b != b) { return a; }
    if (a < b) { return a; }
    return b;
}
fn fmax(a: f32, b: f32) -> f32 {
    if (a != a) { return b; }
    if (b != b) { return a; }
    if (a > b) { return a; }
    return b;
}
fn clampf(a: f32, mn: f32, mx: f32) -> f32 {
    if (a >= mn) { if (a <= mx) { return a; } return mx; }
    return mn;
}

fn dot_row(x: f32, y: f32, z: f32, r0: f32, r1: f32, r2: f32) -> f32 {
    let t0 = x * r0;
    let t1 = y * r1;
    let t2 = z * r2;
    return (t0 + t2) + t1;
}
fn apply_in(x: f32, y: f32, z: f32) -> vec3<f32> {
    return vec3<f32>(
        dot_row(x, y, z, params.input_m[0], params.input_m[1], params.input_m[2]),
        dot_row(x, y, z, params.input_m[4], params.input_m[5], params.input_m[6]),
        dot_row(x, y, z, params.input_m[8], params.input_m[9], params.input_m[10]),
    );
}
fn apply_out(x: f32, y: f32, z: f32) -> vec3<f32> {
    return vec3<f32>(
        dot_row(x, y, z, params.output_m[0], params.output_m[1], params.output_m[2]),
        dot_row(x, y, z, params.output_m[4], params.output_m[5], params.output_m[6]),
        dot_row(x, y, z, params.output_m[8], params.output_m[9], params.output_m[10]),
    );
}

fn y_to_l(y: f32) -> f32 {
    let y_hat = ce_pow(y, Y_EXP);
    return ce_div(L_RANGE * y_hat, y_hat + Y_OFF);
}
fn l_to_y(l: f32) -> f32 { return ce_pow(ce_div(Y_OFF * l, L_RANGE - l), Y_INV); }

fn xyz_to_xyy(x: f32, y: f32, z: f32) -> vec3<f32> {
    let xx = max(x, 0.0);
    let yy = max(y, 0.0);
    let zz = max(z, 0.0);
    let sum = (xx + yy) + zz;
    if (sum > 0.0) { return vec3<f32>(ce_div(xx, sum), ce_div(yy, sum), yy); }
    return vec3<f32>(D65X, D65Y, yy);
}

fn xyy_to_uv(xy: f32, yy: f32) -> vec2<f32> {
    let u0 = (-0.783941002840055 * xy + 0.277512987809202 * yy) + 0.153836578598858;
    let u1 = (0.745273540913283 * xy + -0.205375866083878 * yy) + -0.165478376301988;
    let u2 = (0.318707282433486 * xy + 2.16743692732158 * yy) + 0.291320554395942;
    let a = ce_div(u0, u2);
    let b = ce_div(u1, u2);
    let s0 = ce_div(1.39656225667 * a, abs(a) + 1.49217352929);
    let s1 = ce_div(1.4513954287 * b, abs(b) + 1.52488637914);
    return vec2<f32>(
        -1.124983854323892 * s0 - 0.980483721769325 * s1,
        1.86323315098672 * s0 + 1.971853092390862 * s1,
    );
}

fn sat_of(r: f32, g: f32, b: f32) -> f32 {
    let dmin = fmin(fmin(r, g), b);
    let dmax = fmax(fmax(r, g), b);
    let delta = dmax - dmin;
    if (dmax > norm_min() && delta > norm_min()) { return ce_div(delta, dmax); }
    return 0.0;
}

fn lookup(base: u32, hue: f32) -> f32 {
    let x_test = (hue + M_PI) * 81.48732757568359375;
    let x_prev = floor(x_test);
    let x_next = ceil(x_test);
    let xi = i32(x_prev) & 511;
    let xii = i32(x_next) & 511;
    let y_prev = luts[base + u32(xi)];
    if (xi != xii) {
        return y_prev + (x_test - x_prev) * (luts[base + u32(xii)] - y_prev);
    }
    return y_prev;
}

fn satweight(sat: f32) -> f32 {
    let satsize = 4096.0;
    let hi = 1.0 - (1.0 / satsize);
    var s = sat;
    if (s > hi) { s = hi; } else if (s < -1.0) { s = -1.0; }
    let isat = satsize * (1.0 + s);
    let base = floor(isat);
    let i = u32(base);
    return weights[i] + (isat - base) * (weights[i + 1u] - weights[i]);
}

fn scharr_at(y: i32, x: i32) -> f32 {
    let stride = i32(params.stride);
    let id = u32(y * stride + x);
    return pack[id].x;
}

@compute @workgroup_size(16, 16, 1)
fn front(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= params.width || gid.y >= params.height) { return; }
    let i = at(gid.y, gid.x, params.stride);
    let p = src[i];
    let xyz = apply_in(p.x, p.y, p.z);
    let xyy = xyz_to_xyy(xyz.x, xyz.y, xyz.z);
    let uvv = xyy_to_uv(xyy.x, xyy.y);
    uv[i] = vec4<f32>(uvv.x, uvv.y, 0.0, 0.0);
    // Alpha rides in pack.z until hsb. The saturation blur copies that lane through,
    // so hsb does not have to read the source image (it may be the same buffer as image).
    pack[i] = vec4<f32>(sat_of(p.x, p.y, p.z), y_to_l(xyy.z), p.w, 0.0);
}

@compute @workgroup_size(16, 16, 1)
fn hsb(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= params.width || gid.y >= params.height) { return; }
    let i = at(gid.y, gid.x, params.stride);
    let p = pack[i];
    let alpha = p.z;
    let u = uv[i];
    let m2 = u.x * u.x + u.y * u.y;
    let recip = ce_div(1.0, params.white);
    let c = (ce_pow(p.y, L_EXP) * ce_pow(m2, M_EXP)) * (recip * CHROMA);
    let h = ce_atan2(u.y, u.x);
    let factor = 1.0 + ce_pow(c, HK);
    let bri = select(p.y * (recip * factor), (p.y * factor) * recip, params.use_filter != 0u);
    var s = 0.0;
    if (bri > 0.0) { s = ce_div(c, bri); }
    var ch = 0.0;
    var cs = 1.0;
    var bc = 0.0;
    if (c > norm_min()) {
        ch = lookup(512u, h);
        cs = lookup(0u, h);
        bc = s * (lookup(1024u, h) - 1.0);
    }
    var grad = 0.0;
    if (params.use_filter != 0u && params.width >= 3u && params.height >= 3u) {
        var col = i32(gid.x);
        var row = i32(gid.y);
        let w = i32(params.width);
        let ht = i32(params.height);
        if (col < 1) { col = 1; }
        if (row < 1) { row = 1; }
        if (col > w - 2) { col = w - 2; }
        if (row > ht - 2) { row = ht - 2; }
        let c00 = scharr_at(row - 1, col - 1);
        let c01 = scharr_at(row - 1, col);
        let c02 = scharr_at(row - 1, col + 1);
        let c10 = scharr_at(row, col - 1);
        let c12 = scharr_at(row, col + 1);
        let c20 = scharr_at(row + 1, col - 1);
        let c21 = scharr_at(row + 1, col);
        let c22 = scharr_at(row + 1, col + 1);
        let gx = (47.0 / 255.0) * ((c00 + c20) - (c02 + c22)) + (162.0 / 255.0) * (c10 - c12);
        let gy = (47.0 / 255.0) * ((c00 + c02) - (c20 + c22)) + (162.0 / 255.0) * (c01 - c21);
        let g = ce_hypot(gx, gy);
        grad = params.gradient_amp * sq(gmax(0.0, g - 0.02));
    }
    // The Scharr stencil reads neighboring pack entries in this dispatch.
    // Keep that buffer read-only here and store the gradient with the corrections.
    corr[i] = vec4<f32>(ch, cs, bc, grad);
    image[i] = vec4<f32>(h, s, bri, alpha);
}

fn sq(x: f32) -> f32 { return x * x; }

@compute @workgroup_size(16, 16, 1)
fn finish(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= params.width || gid.y >= params.height) { return; }
    let i = at(gid.y, gid.x, params.stride);
    let hsb = image[i];
    let c = corr[i];
    var hue = hsb.x + c.x;
    let sat = hsb.y * (1.0 + 2.0 * (c.y - 1.0));
    let bri = hsb.z * (1.0 + 8.0 * c.z);
    var s = sat;
    var br = bri;
    if (0.0 > s) { s = 0.0; }
    if (0.0 > br) { br = 0.0; }
    let jch_c = s * br;
    let jch_j = ce_div(br, ce_pow(jch_c, HK) + 1.0);
    let max_color = lookup(1536u, hue);
    let lstar_j = jch_j * params.white;
    let max_chroma = (ce_div(CHROMA, params.white)) * (ce_pow(lstar_j, L_EXP) * ce_pow(max_color, M_EXP));
    let boundary_b = jch_j * (ce_pow(max_chroma, HK) + 1.0);
    var boundary_s = 0.0;
    if (boundary_b > 0.0) { boundary_s = ce_div(max_chroma, boundary_b); }
    let soft = 0.8 * boundary_s;
    let hard = boundary_s;
    if (s > soft) {
        let norm = hard - soft;
        s = soft + (1.0 - exp(ce_div(-(s - soft), norm))) * norm;
    }
    let c2 = s * br;
    let j2 = ce_div(br, ce_pow(c2, HK) + 1.0);
    let l_star = clampf(j2 * params.white, 0.0, L_LIMIT);
    var m = 0.0;
    if (l_star != 0.0) {
        let pow_l = ce_pow(l_star, -L_EXP);
        m = ce_pow(((params.white * (1.0 / CHROMA)) * c2) * pow_l, M_INV);
    }
    let direction = ce_direction(hue);
    let uu = m * direction.x;
    let vv = m * direction.y;
    let s0 = -5.037522385190711 * uu - 2.504856328185843 * vv;
    let s1 = 4.760029407436461 * uu + 2.874012963239247 * vv;
    let uv0 = ce_div(-1.49217352929 * s0, abs(s0) - 1.39656225667);
    let uv1 = ce_div(-1.52488637914 * s1, abs(s1) - 1.4513954287);
    let x0 = (0.167171472114775 * uv0 + 0.141299802443708 * uv1) + -0.00801531300850582;
    let x1 = (-0.150959086409163 * uv0 + -0.155185060382272 * uv1) + -0.00843312433578007;
    let x2 = (0.940254742367256 * uv0 + 1.0 * uv1) + -0.0256325967652889;
    let xy = ce_div(x0, x2);
    let yy = ce_div(x1, x2);
    let yv = l_to_y(l_star);
    var X = 0.0;
    var Y = 0.0;
    var Z = 0.0;
    if (yy != 0.0) {
        Y = yv;
        X = ce_div(yv * xy, yy);
        Z = ce_div((1.0 - ce_div(x1 + x0, x2)) * yv, yy);
    }
    let rgb = apply_out(X, Y, Z);
    image[i] = vec4<f32>(rgb.x, rgb.y, rgb.z, hsb.w);
}

@compute @workgroup_size(16, 16, 1)
fn cov_init(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= dim.width || gid.y >= dim.height) { return; }
    let i = at(gid.y, gid.x, dim.stride);
    let u = uv[i].x;
    let v = uv[i].y;
    cov[i] = vec4<f32>(u * u, u * v, u * v, v * v);
}

@compute @workgroup_size(16, 16, 1)
fn copy_cov(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= dim.width || gid.y >= dim.height) { return; }
    let i = at(gid.y, gid.x, dim.stride);
    coeff[i] = cov[i];
}

@compute @workgroup_size(16, 16, 1)
fn cov_finish(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= dim.width || gid.y >= dim.height) { return; }
    let i = at(gid.y, gid.x, dim.stride);
    let u = uv[i].x;
    let v = uv[i].y;
    let c = cov[i];
    cov[i] = vec4<f32>(c.x - u * u, c.y - u * v, c.z - u * v, c.w - v * v);
}

@compute @workgroup_size(16, 16, 1)
fn solve(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= dim.width || gid.y >= dim.height) { return; }
    let i = at(gid.y, gid.x, dim.stride);
    let q = coeff[i];
    let cv = cov[i];
    let s0 = cv.x + dim.eps;
    let s1 = cv.y;
    let s2 = cv.z;
    let s3 = cv.w + dim.eps;
    let det = s0 * s3 - s1 * s2;
    var a0 = 0.0;
    var a1 = 0.0;
    var a2 = 0.0;
    var a3 = 0.0;
    if (abs(det) > 4.0 * bitcast<f32>(0x34000000u)) {
        let reciprocal = ce_div(1.0, det);
        let i0 = s3 * reciprocal;
        let i1 = -(s1 * reciprocal);
        let i2 = -(s2 * reciprocal);
        let i3 = s0 * reciprocal;
        a0 = q.x * i0 + q.y * i1;
        a1 = q.x * i2 + q.y * i3;
        a2 = q.z * i0 + q.w * i1;
        a3 = q.z * i2 + q.w * i3;
    }
    let u = uv[i].x;
    let v = uv[i].y;
    var t0 = u;
    var t1 = v;
    if (dim.flags != 0u) {
        t0 = corr[i].y;
        t1 = corr[i].z;
    }
    // `a` replaces the covariance and `b` replaces the copied coefficient.
    // Both were read into registers above, and nothing later reads the old values.
    cov[i] = vec4<f32>(a0, a1, a2, a3);
    let b0 = select(u * (1.0 - a0) - a1 * v, (t0 - a1 * v) - a0 * u, dim.flags != 0u);
    coeff[i] = vec4<f32>(b0, t1 - (a2 * u + a3 * v), 0.0, 0.0);
}

@compute @workgroup_size(16, 16, 1)
fn pre_apply(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= params.width || gid.y >= params.height) { return; }
    let i = at(gid.y, gid.x, params.stride);
    let u = uv[i].x;
    let v = uv[i].y;
    let a = abuf[i];
    let b = bbuf[i];
    let delta0 = ((a.x * u + b.x) - u) + a.y * v;
    let delta1 = ((a.z * u + b.y) + a.w * v) - v;
    let w = satweight(pack[i].x - params.sat_shift);
    uv[i] = vec4<f32>(delta0 * w + u, delta1 * w + v, 0.0, 0.0);
}

@compute @workgroup_size(16, 16, 1)
fn guide_corr(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= dim.width || gid.y >= dim.height) { return; }
    let i = at(gid.y, gid.x, dim.stride);
    let u = uv[i].x;
    let v = uv[i].y;
    let sat = corr[i].y;
    let b = corr[i].z;
    coeff[i] = vec4<f32>(u * sat, v * sat, u * b, v * b);
}

@compute @workgroup_size(16, 16, 1)
fn guide_sub(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= dim.width || gid.y >= dim.height) { return; }
    let i = at(gid.y, gid.x, dim.stride);
    let u = uv[i].x;
    let v = uv[i].y;
    let sat = corr[i].y;
    let b = corr[i].z;
    let c = coeff[i];
    coeff[i] = vec4<f32>(c.x - u * sat, c.y - v * sat, c.z - u * b, c.w - v * b);
}

@compute @workgroup_size(16, 16, 1)
fn guide_apply(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= params.width || gid.y >= params.height) { return; }
    let i = at(gid.y, gid.x, params.stride);
    let u = uv[i].x;
    let v = uv[i].y;
    let a = abuf[i];
    let b = bbuf[i];
    let cv0 = (a.x * u + a.y * v) + (b.x - 1.0);
    let cv1 = (a.z * u + a.w * v) + b.y;
    let sat = pack[i].x;
    let c = corr[i];
    let wy = 1.0 + cv0 * satweight(sat - params.sat_shift);
    var grad = c.w;
    if (grad >= 0.0) { if (grad > 1.0) { grad = 1.0; } } else { grad = 0.0; }
    let bz = (cv1 * (1.0 - grad)) * satweight(sat - params.bright_shift);
    corr[i] = vec4<f32>(c.x, wy, bz, 0.0);
}

@compute @workgroup_size(16, 16, 1)
fn bilinear(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= dim.dst_w || gid.y >= dim.dst_h) { return; }
    let x_in = ce_div(f32(gid.x), f32(dim.dst_w)) * f32(dim.src_w);
    let y_in = ce_div(f32(gid.y), f32(dim.dst_h)) * f32(dim.src_h);
    var x_prev = u32(floor(x_in));
    var y_prev = u32(floor(y_in));
    var x_next = x_prev + 1u;
    var y_next = y_prev + 1u;
    if (x_prev >= dim.src_w) { x_prev = dim.src_w - 1u; }
    if (x_next >= dim.src_w) { x_next = dim.src_w - 1u; }
    if (y_prev >= dim.src_h) { y_prev = dim.src_h - 1u; }
    if (y_next >= dim.src_h) { y_next = dim.src_h - 1u; }
    let dy_next = f32(y_next) - y_in;
    let dy_prev = 1.0 - dy_next;
    let dx_next = f32(x_next) - x_in;
    let dx_prev = 1.0 - dx_next;
    let nw = uv[y_prev * dim.src_stride + x_prev];
    let ne = uv[y_prev * dim.src_stride + x_next];
    let se = uv[y_next * dim.src_stride + x_next];
    let sw = uv[y_next * dim.src_stride + x_prev];
    let o = dy_prev * (sw * dx_next + se * dx_prev) + dy_next * (nw * dx_next + ne * dx_prev);
    var out = vec4<f32>(0.0);
    if (dim.ch >= 1u) { out.x = o.x; }
    if (dim.ch >= 2u) { out.y = o.y; }
    if (dim.ch >= 4u) { out.z = o.z; out.w = o.w; }
    image[at(gid.y, gid.x, dim.dst_stride)] = out;
}

fn ce_div(a: f32, b: f32) -> f32 {
    let q = a / b;
    if (!native_rounding) { return q; }
    // Recover the quotient error with a fused residual. Plain Vulkan division
    // loses low bits before the cancellations in the UCS matrix.
    let inv = 1.0 / b;
    if (abs(b) >= 1.17549435e-38 && abs(b) <= 3.40282347e38
        && abs(inv) >= 1.17549435e-38 && abs(q) <= 3.40282347e38) {
        return fma(fma(-q, b, a), inv, q);
    }
    return q;
}
