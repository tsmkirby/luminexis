struct Params {
    extent: vec4<u32>,
    a: vec4<f32>,
    b: vec4<f32>,
    band: vec4<u32>,
}

@group(0) @binding(0) var<storage, read> input: array<f32>;
@group(0) @binding(1) var<storage, read_write> filtered: array<vec2<f32>>;
@group(0) @binding(2) var<storage, read> p: Params;
@group(0) @binding(3) var<storage, read> blur_result: array<vec2<f32>>;
@group(0) @binding(4) var<storage, read_write> output: array<vec4<f32>>;

fn sample_line(x: u32, y: u32) -> vec2<f32> {
    let i = (y * p.extent.z + x) * p.extent.w;
    let v = vec2<f32>(input[i], input[i + p.extent.w - 1u]);
    var lo = vec2<f32>(0.0);
    var hi = vec2<f32>(100.0, 1.0);
    if p.band.z != 0u {
        hi = vec2<f32>(bitcast<f32>(0x7f7fffffu));
        lo = -hi;
    }
    return select(lo, min(v, hi), v >= lo);
}

// Each invocation owns a whole line, including both boundary states. Only L
// and the fourth channel survive the mixer, so the other two can be omitted.
// Splat coefficients explicitly so SPIR-V emits decorated OpFMul operations.
@compute @workgroup_size(64)
fn blur(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = p.band.x + id.x;
    let width = p.extent.x;
    let count = min(p.extent.y, 8192u);
    if id.x >= p.band.y || x >= width || count == 0u { return; }
    var xp = sample_line(x, 0u);
    var yp = xp * vec2<f32>(p.b.z);
    var yb = yp;
    for (var i = 0u; i < count; i++) {
        let xc = sample_line(x, i);
        let yc = (vec2<f32>(p.a.x) * xc - vec2<f32>(p.b.x) * yp)
               + (vec2<f32>(p.a.y) * xp - vec2<f32>(p.b.y) * yb);
        filtered[i * width + x] = yc;
        xp = xc;
        yb = yp;
        yp = yc;
    }
    var xn = sample_line(x, count - 1u);
    var xa = xn;
    var yn = xn * vec2<f32>(p.b.w);
    var ya = yn;
    for (var i = count; i > 0u; i--) {
        let y = i - 1u;
        let xc = sample_line(x, y);
        let yc = (vec2<f32>(p.a.w) * xa - vec2<f32>(p.b.y) * ya)
               + (vec2<f32>(p.a.z) * xn - vec2<f32>(p.b.x) * yn);
        let j = y * width + x;
        filtered[j] += yc;
        xa = xn;
        xn = xc;
        ya = yn;
        yn = yc;
    }
}

var<workgroup> tile: array<array<vec2<f32>, 17>, 16>;

@compute @workgroup_size(16, 16)
fn transpose(@builtin(local_invocation_id) local: vec3<u32>,
             @builtin(workgroup_id) group: vec3<u32>) {
    let x = group.x * 16u + local.x;
    let y = p.band.x + group.y * 16u + local.y;
    if x < p.extent.x && y < p.extent.y {
        let i = (y * p.extent.x + x) * 2u;
        tile[local.y][local.x] = vec2<f32>(input[i], input[i + 1u]);
    }
    workgroupBarrier();
    let tx = p.band.x + group.y * 16u + local.x;
    let ty = group.x * 16u + local.y;
    if tx < p.extent.y && ty < p.extent.x {
        filtered[ty * p.extent.y + tx] = tile[local.x][local.y];
    }
}

fn sign_positive_zero(x: f32) -> f32 {
    return select(1.0, -1.0, x < 0.0);
}

fn cpu_clamp(x: f32, lo: f32, hi: f32) -> f32 {
    return select(lo, min(x, hi), x >= lo);
}

fn signed_reference(x: f32) -> f32 {
    let d = select(p.b.z, abs(x), abs(x) > p.b.z);
    let estimate = 1.0 / d;
    // GPU division may use an approximate reciprocal. Refine it with a fused
    // residual before the reference is used in the chroma mixer.
    var reciprocal = estimate;
    if abs(estimate) > 0.0 && abs(estimate) <= bitcast<f32>(0x7f7fffffu) {
        reciprocal = fma(estimate, fma(-d, estimate, 1.0), estimate);
    }
    return bitcast<f32>((bitcast<u32>(reciprocal) & 0x7fffffffu) | (bitcast<u32>(x) & 0x80000000u));
}

fn overlay(pixel: vec3<f32>, mask: f32, strength: f32, transform: f32,
           low: f32, high: f32, shift: u32) -> vec3<f32> {
    var a = pixel;
    var remaining = strength * strength;
    let flags = p.band.z;
    for (var i = 0u; i < 4u && remaining > 0.0; i++) {
        let la = select(cpu_clamp(a.x, 0.0, 1.0), a.x, (flags & 8u) != 0u);
        var lb = select(mask, 1.0 - mask, strength < 0.0);
        if (flags & 8u) != 0u {
            lb = (mask - 0.5) * sign_positive_zero(strength) * sign_positive_zero(1.0 - la) + 0.5;
        }
        if p.band.w == 0u { lb = cpu_clamp(lb, 0.0, 1.0); }
        let lref = signed_reference(la);
        let href = signed_reference(1.0 - la);
        let opacity = min(remaining, 1.0) * transform;
        remaining -= 1.0;
        let mixed = select(2.0 * la * lb, 1.0 - (1.0 - 2.0 * (la - 0.5)) * (1.0 - lb), la > 0.5);
        a.x = la * (1.0 - opacity) + mixed * opacity;
        if (flags & (1u << shift)) == 0u { a.x = cpu_clamp(a.x, 0.0, 1.0); }
        let factor = a.x * (lref * low) + (1.0 - a.x) * (href * high);
        let ab = a.yz * vec2<f32>(1.0 - opacity) + (a.yz * vec2<f32>(opacity)) * vec2<f32>(factor);
        a.y = select(cpu_clamp(ab.x, -1.0, 1.0), ab.x, (flags & (2u << shift)) != 0u);
        a.z = select(cpu_clamp(ab.y, -1.0, 1.0), ab.y, (flags & (4u << shift)) != 0u);
    }
    return a;
}

@compute @workgroup_size(16, 16)
fn apply(@builtin(global_invocation_id) id: vec3<u32>) {
    let y = p.band.x + id.y;
    if id.x >= p.extent.x || id.y >= p.band.y || y >= p.extent.y { return; }
    let i = y * p.extent.z + id.x;
    let b = blur_result[y * p.extent.x + id.x];
    var a = vec3<f32>(input[i * 4u] * 0.01, input[i * 4u + 1u] * 0.0078125,
                      input[i * 4u + 2u] * 0.0078125);
    var mask = (100.0 - b.x) * 0.01;
    if a.x > 0.0 { a.x *= p.a.z; }
    if mask > 0.0 { mask *= p.a.z; }
    let hx = cpu_clamp(1.0 + mask * p.b.w, 0.0, 1.0);
    let sx = cpu_clamp(p.b.w * (p.a.w - mask), 0.0, 1.0);
    a = overlay(a, mask, p.a.y, hx, 1.0 - p.b.y, p.b.y, 3u);
    a = overlay(a, mask, p.a.x, sx, p.b.x, 1.0 - p.b.x, 0u);
    output[i] = vec4<f32>(a * vec3<f32>(100.0, 128.0, 128.0), b.y);
}
