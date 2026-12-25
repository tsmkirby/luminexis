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

// DX12 FXC contracts the Young-van Vliet recurrence. Pin each CPU rounding
// point; Vulkan passthrough sets native_rounding and leaves the values alone.
const native_rounding = false;
var<workgroup> rounded: array<atomic<u32>, 256>;
var<private> rounding_lane: u32;
fn pin(v: f32) -> f32 {
    if (native_rounding) { return v; }
    atomicStore(&rounded[rounding_lane], bitcast<u32>(v));
    return bitcast<f32>(atomicLoad(&rounded[rounding_lane]));
}
fn add(a: f32, b: f32) -> f32 { return pin(a + b); }
fn sub(a: f32, b: f32) -> f32 { return pin(a - b); }
fn mul(a: f32, b: f32) -> f32 { return pin(a * b); }
fn add2(a: vec2<f32>, b: vec2<f32>) -> vec2<f32> { return vec2<f32>(add(a.x, b.x), add(a.y, b.y)); }
fn sub2(a: vec2<f32>, b: vec2<f32>) -> vec2<f32> { return vec2<f32>(sub(a.x, b.x), sub(a.y, b.y)); }
fn mul2(a: vec2<f32>, b: vec2<f32>) -> vec2<f32> { return vec2<f32>(mul(a.x, b.x), mul(a.y, b.y)); }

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
fn blur(@builtin(global_invocation_id) id: vec3<u32>,
        @builtin(local_invocation_index) lane: u32) {
    rounding_lane = lane;
    let x = p.band.x + id.x;
    let width = p.extent.x;
    let count = min(p.extent.y, 65535u);
    if id.x >= p.band.y || x >= width || count == 0u { return; }
    var xp = sample_line(x, 0u);
    var yp = mul2(xp, vec2<f32>(p.b.z));
    var yb = yp;
    for (var i = 0u; i < count; i++) {
        let xc = sample_line(x, i);
        let yc = add2(sub2(mul2(vec2<f32>(p.a.x), xc), mul2(vec2<f32>(p.b.x), yp)),
                      sub2(mul2(vec2<f32>(p.a.y), xp), mul2(vec2<f32>(p.b.y), yb)));
        filtered[i * width + x] = yc;
        xp = xc;
        yb = yp;
        yp = yc;
    }
    var xn = sample_line(x, count - 1u);
    var xa = xn;
    var yn = mul2(xn, vec2<f32>(p.b.w));
    var ya = yn;
    for (var i = count; i > 0u; i--) {
        let y = i - 1u;
        let xc = sample_line(x, y);
        let yc = add2(sub2(mul2(vec2<f32>(p.a.w), xa), mul2(vec2<f32>(p.b.y), ya)),
                      sub2(mul2(vec2<f32>(p.a.z), xn), mul2(vec2<f32>(p.b.x), yn)));
        let j = y * width + x;
        filtered[j] = add2(filtered[j], yc);
        xa = xn;
        xn = xc;
        ya = yn;
        yn = yc;
    }
}

var<workgroup> tile: array<array<vec2<f32>, 17>, 16>;

@compute @workgroup_size(16, 16)
fn transpose(@builtin(local_invocation_id) local: vec3<u32>,
             @builtin(workgroup_id) group: vec3<u32>,
             @builtin(local_invocation_index) lane: u32) {
    rounding_lane = lane;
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
    // Match the CPU's IEEE reciprocal. DX12 division is a coarse estimate, so
    // recover the quotient from its fused residual before the chroma mixer.
    var reciprocal = pin(1.0 / d);
    if abs(d) >= 1.17549435e-38 && abs(d) <= 3.40282347e38
        && abs(reciprocal) >= 1.17549435e-38 && abs(reciprocal) <= bitcast<f32>(0x7f7fffffu) {
        reciprocal = pin(fma(pin(fma(-reciprocal, d, 1.0)), reciprocal, reciprocal));
        reciprocal = pin(fma(pin(fma(-reciprocal, d, 1.0)), reciprocal, reciprocal));
    }
    return bitcast<f32>((bitcast<u32>(reciprocal) & 0x7fffffffu) | (bitcast<u32>(x) & 0x80000000u));
}

fn overlay(pixel: vec3<f32>, mask: f32, strength: f32, transform: f32,
           low: f32, high: f32, shift: u32) -> vec3<f32> {
    var a = pixel;
    var remaining = mul(strength, strength);
    let flags = p.band.z;
    for (var i = 0u; i < 4u && remaining > 0.0; i++) {
        let la = select(cpu_clamp(a.x, 0.0, 1.0), a.x, (flags & 8u) != 0u);
        var lb = select(mask, sub(1.0, mask), strength < 0.0);
        if (flags & 8u) != 0u {
            lb = add(mul(mul(sub(mask, 0.5), sign_positive_zero(strength)), sign_positive_zero(sub(1.0, la))), 0.5);
        }
        if p.band.w == 0u { lb = cpu_clamp(lb, 0.0, 1.0); }
        let lref = signed_reference(la);
        let href = signed_reference(sub(1.0, la));
        let opacity = mul(min(remaining, 1.0), transform);
        remaining = sub(remaining, 1.0);
        let mixed = select(mul(mul(2.0, la), lb),
                           sub(1.0, mul(sub(1.0, mul(2.0, sub(la, 0.5))), sub(1.0, lb))), la > 0.5);
        a.x = add(mul(la, sub(1.0, opacity)), mul(mixed, opacity));
        if (flags & (1u << shift)) == 0u { a.x = cpu_clamp(a.x, 0.0, 1.0); }
        let factor = add(mul(a.x, mul(lref, low)), mul(sub(1.0, a.x), mul(href, high)));
        let ab = add2(mul2(a.yz, vec2<f32>(sub(1.0, opacity))),
                      mul2(mul2(a.yz, vec2<f32>(opacity)), vec2<f32>(factor)));
        a.y = select(cpu_clamp(ab.x, -1.0, 1.0), ab.x, (flags & (2u << shift)) != 0u);
        a.z = select(cpu_clamp(ab.y, -1.0, 1.0), ab.y, (flags & (4u << shift)) != 0u);
    }
    return a;
}

@compute @workgroup_size(16, 16)
fn apply(@builtin(global_invocation_id) id: vec3<u32>,
         @builtin(local_invocation_index) lane: u32) {
    rounding_lane = lane;
    let y = p.band.x + id.y;
    if id.x >= p.extent.x || id.y >= p.band.y || y >= p.extent.y { return; }
    let i = y * p.extent.z + id.x;
    let b = blur_result[y * p.extent.x + id.x];
    var a = vec3<f32>(mul(input[i * 4u], 0.01), mul(input[i * 4u + 1u], 0.0078125),
                      mul(input[i * 4u + 2u], 0.0078125));
    var mask = mul(sub(100.0, b.x), 0.01);
    if a.x > 0.0 { a.x = mul(a.x, p.a.z); }
    if mask > 0.0 { mask = mul(mask, p.a.z); }
    let hx = cpu_clamp(add(1.0, mul(mask, p.b.w)), 0.0, 1.0);
    let sx = cpu_clamp(mul(p.b.w, sub(p.a.w, mask)), 0.0, 1.0);
    a = overlay(a, mask, p.a.y, hx, sub(1.0, p.b.y), p.b.y, 3u);
    a = overlay(a, mask, p.a.x, sx, p.b.x, sub(1.0, p.b.x), 0u);
    output[i] = vec4<f32>(mul(a.x, 100.0), mul(a.y, 128.0), mul(a.z, 128.0), b.y);
}
