struct Params {
    image: vec4<u32>,
    shape: vec4<u32>,
    band: vec4<u32>,
    curve: vec4<f32>,
    gains: vec4<f32>,
    rect: vec4<u32>,
}

@group(0) @binding(0) var<storage, read> source: array<vec4<f32>>;
@group(0) @binding(1) var<storage, read> fine: array<f32>;
@group(0) @binding(2) var<storage, read> coarse: array<f32>;
@group(0) @binding(3) var<storage, read> reconstruction: array<f32>;
@group(0) @binding(4) var<storage, read_write> plane: array<f32>;
@group(0) @binding(5) var<storage, read_write> output: array<vec4<f32>>;
@group(0) @binding(6) var<storage, read> params: Params;

// Vulkan passthrough keeps separate rounding with NoContraction. DX12 FXC
// otherwise contracts the pyramid mul/add trees and misses the 1e-5 gate.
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
fn div(a: f32, b: f32) -> f32 { return pin(a / b); }

fn gamma(i: u32) -> f32 {
    return mul(f32(i) + 0.5, 1.0 / 6.0);
}

fn remap(x: f32, center: f32, vector_lane: bool) -> f32 {
    let sigma = params.curve.w;
    let c = sub(x, center);
    let neg_c = sub(center, x);
    var v: f32;
    if c > mul(2.0, sigma) {
        v = add(add(center, sigma), mul(params.curve.y, sub(c, sigma)));
    } else if c < mul(-2.0, sigma) {
        v = add(sub(center, sigma), mul(params.curve.x, add(sigma, c)));
    } else if c > 0.0 {
        let t = clamp(mul(c, params.gains.x), 0.0, 1.0);
        v = add(center, mul(mul(sigma, t), add(mul(t, add(params.curve.y, 1.0)), mul(2.0, sub(1.0, t)))));
    } else {
        let t = clamp(mul(neg_c, params.gains.x), 0.0, 1.0);
        let adjustment = select(mul(mul(2.0, sigma), mul(t, sub(1.0, t))),
                                mul(mul(mul(2.0, sigma), t), sub(1.0, t)), vector_lane);
        v = sub(add(center, mul(mul(-(params.curve.x + 1.0), sigma), mul(t, t))), adjustment);
    }
    let bits = i32(add(mul(params.gains.y, mul(c, neg_c)), 1065353216.0));
    let e = bitcast<f32>(max(0, bits));
    return add(mul(mul(params.curve.z, c), e), v);
}

@compute @workgroup_size(16, 16)
fn prepare(@builtin(global_invocation_id) id: vec3<u32>,
           @builtin(local_invocation_index) lane: u32) {
    rounding_lane = lane;
    let layer = id.x / params.band.z;
    let x = id.x % params.band.z;
    let y = params.band.x + id.y;
    let w = params.image.x;
    let h = params.image.y;
    if x >= w || id.y >= params.band.y || y >= h || layer >= 7u { return; }
    var l = mul(source[y * params.image.z + x].x, 0.01);
    // The one-layer route names its layer here. The seven-layer route starts at 0.
    let level = layer + u32(params.gains.z);
    if level != 0u { l = remap(l, gamma(level - 1u), x < (w & ~3u)); }
    plane[(layer * h + y) * w + x] = l;
}

// Windowed planar path. The first pyramid has already normalized L.
@compute @workgroup_size(16, 16)
fn remap_lightness(@builtin(global_invocation_id) id: vec3<u32>,
                   @builtin(local_invocation_index) lane: u32) {
    rounding_lane = lane;
    let w = params.image.x;
    let y = params.band.x + id.y;
    if id.x >= w || id.y >= params.band.y || y >= params.image.y { return; }
    let i = y * w + id.x;
    plane[i] = remap(fine[i], gamma(u32(params.gains.z) - 1u), id.x < (w & ~3u));
}

fn unpad(i: u32, pad: u32, n: u32) -> u32 {
    return min(max(i, pad) - pad, n - 1u);
}

// The intermediate has one extra column for the odd-width final output tap,
// whose vertical arithmetic is grouped differently by the CPU kernel.
@compute @workgroup_size(16, 16)
fn vertical(@builtin(global_invocation_id) id: vec3<u32>,
            @builtin(local_invocation_index) lane: u32) {
    rounding_lane = lane;
    let layer = id.x / params.band.z;
    let x = id.x % params.band.z;
    let y = params.band.x + id.y;
    let fw = params.shape.x;
    let fh = params.shape.y;
    let ow = params.shape.z;
    let oh = params.shape.w;
    if x > fw || id.y >= params.band.y || y >= oh || layer >= 7u { return; }
    if x == fw && (ow & 1u) == 0u { return; }
    let pad = params.band.w;
    let first = 2u * (clamp(y, 1u, oh - 2u) - 1u);
    let sx = select(x, unpad(2u * (ow - 3u) + 4u, pad, fw), x == fw);
    let slab = layer * fw * fh + sx;
    let a = fine[slab + unpad(first, pad, fh) * fw];
    let b = fine[slab + unpad(first + 1u, pad, fh) * fw];
    let c = fine[slab + unpad(first + 2u, pad, fh) * fw];
    let d = fine[slab + unpad(first + 3u, pad, fh) * fw];
    let e = fine[slab + unpad(first + 4u, pad, fh) * fw];
    let value = select(add(add(add(a, e), mul(2.0, c)), mul(add(add(b, c), d), 4.0)),
                       add(add(a, e), add(mul(4.0, add(b, d)), mul(6.0, c))), x == fw);
    plane[(layer * oh + y) * (fw + 1u) + x] = value;
}

@compute @workgroup_size(16, 16)
fn horizontal(@builtin(global_invocation_id) id: vec3<u32>,
              @builtin(local_invocation_index) lane: u32) {
    rounding_lane = lane;
    let layer = id.x / params.band.z;
    let x = id.x % params.band.z;
    let y = params.band.x + id.y;
    let fw = params.shape.x;
    let ow = params.shape.z;
    let oh = params.shape.w;
    if x >= ow || id.y >= params.band.y || y >= oh || layer >= 7u { return; }
    let column = clamp(x, 1u, ow - 2u);
    let start = 2u * (column - 1u);
    let pad = params.band.w;
    let row = (layer * oh + y) * (fw + 1u);
    let a = fine[row + unpad(start, pad, fw)];
    let b = fine[row + unpad(start + 1u, pad, fw)];
    let c = fine[row + unpad(start + 2u, pad, fw)];
    let d = fine[row + unpad(start + 3u, pad, fw)];
    let e = fine[row + unpad(start + 4u, pad, fw)];
    var value: f32;
    if column == ow - 2u && (ow & 1u) != 0u {
        value = add(add(add(a, mul(4.0, b)), add(mul(6.0, c), mul(4.0, d))), fine[row + fw]);
    } else if (column & 1u) != 0u {
        value = add(add(mul(4.0, d), mul(6.0, c)), add(add(a, mul(4.0, b)), e));
    } else {
        value = add(add(a, e), add(mul(4.0, add(b, d)), mul(6.0, c)));
    }
    plane[(layer * oh + y) * ow + x] = mul(value, 1.0 / 256.0);
}

fn coarse_load(i: u32, layer: u32) -> f32 {
    if layer == 0u { return reconstruction[i]; }
    return coarse[i + layer * params.shape.z * params.shape.w];
}

fn expand(x: u32, y: u32, layer: u32) -> f32 {
    let w = params.shape.z;
    let at = (y / 2u) * w + x / 2u;
    let c = coarse_load(at, layer);
    let r = coarse_load(at + 1u, layer);
    let b = coarse_load(at + w, layer);
    let br = coarse_load(at + w + 1u, layer);
    let odd_x = (x & 1u) != 0u;
    let odd_y = (y & 1u) != 0u;
    if odd_x && odd_y { return mul(0.25, add(add(b, r), add(c, br))); }
    if odd_x {
        let sum = add(add(coarse_load(at - w, layer), b), add(coarse_load(at - w + 1u, layer), br));
        return mul(pin(fma(6.0, add(c, r), sum)), 1.0 / 16.0);
    }
    if odd_y {
        let sum = add(add(coarse_load(at - 1u, layer), r), add(coarse_load(at + w - 1u, layer), br));
        return mul(pin(fma(6.0, add(c, b), sum)), 1.0 / 16.0);
    }
    let t = coarse_load(at - w, layer);
    let l = coarse_load(at - 1u, layer);
    let center = mul(6.0, add(add(t, l), add(mul(6.0, c), add(b, r))));
    let corners1 = add(coarse_load(at - w - 1u, layer), br);
    let corners2 = add(coarse_load(at - w + 1u, layer), coarse_load(at + w - 1u, layer));
    return mul(add(corners2, add(corners1, center)), 4.0 / 256.0);
}

// The upper of the two remap centres around a lightness.
fn upper_gamma(v: f32) -> u32 {
    if v >= gamma(4u) { return 5u; }
    if v >= gamma(3u) { return 4u; }
    if v >= gamma(2u) { return 3u; }
    if v >= gamma(1u) { return 2u; }
    return 1u;
}

// Weight of the upper centre.
fn gamma_weight(v: f32, hi: u32) -> f32 {
    let lo = hi - 1u;
    let delta = sub(v, gamma(lo));
    let gap = sub(gamma(hi), gamma(lo));
    let q = div(delta, gap);
    return clamp(pin(fma(div(1.0, gap), pin(fma(-gap, q, delta)), q)), 0.0, 1.0);
}

fn collapse(x: u32, y: u32, pad: u32) -> f32 {
    let fw = params.shape.x;
    let fh = params.shape.y;
    let idx = y * fw + x;
    let v = fine[idx];
    let hi = upper_gamma(v);
    let lo = hi - 1u;
    let wx = clamp(x + pad, 1u, ((fw + 2u * pad - 1u) & ~1u) - 1u);
    let wy = clamp(y + pad, 1u, ((fh + 2u * pad - 1u) & ~1u) - 1u);
    let f0 = fine[(lo + 1u) * fw * fh + idx];
    let f1 = fine[(hi + 1u) * fw * fh + idx];
    let l0 = sub(f0, expand(wx, wy, lo + 1u));
    let l1 = sub(f1, expand(wx, wy, hi + 1u));
    let a = gamma_weight(v, hi);
    return add(add(expand(wx, wy, 0u), mul(l0, sub(1.0, a))), mul(l1, a));
}

@compute @workgroup_size(16, 16)
fn collapse_plane(@builtin(global_invocation_id) id: vec3<u32>,
                  @builtin(local_invocation_index) lane: u32) {
    rounding_lane = lane;
    let y = params.band.x + id.y;
    if id.x >= params.shape.x || id.y >= params.band.y || y >= params.shape.y { return; }
    plane[y * params.shape.x + id.x] = collapse(id.x, y, 0u);
}

@compute @workgroup_size(16, 16)
fn collapse_lab(@builtin(global_invocation_id) id: vec3<u32>,
                @builtin(local_invocation_index) lane: u32) {
    rounding_lane = lane;
    let y = params.band.x + id.y;
    if id.x >= params.image.x || id.y >= params.band.y || y >= params.image.y { return; }
    let i = y * params.image.z + id.x;
    output[i] = vec4<f32>(mul(100.0, collapse(id.x, y, params.image.w)), source[i].yzw);
}

// One-layer route for large pictures. It holds a single remap pyramid at a time
// and keeps the two products that collapse() needs, so the sum below runs in
// the same order. Bindings: fine is the original level, coarse the remapped
// level, reconstruction the next coarser remapped level.
@compute @workgroup_size(16, 16)
fn remap_terms(@builtin(global_invocation_id) id: vec3<u32>,
               @builtin(local_invocation_index) lane: u32) {
    rounding_lane = lane;
    let row = params.band.x + id.y;
    if id.x >= params.rect.z || id.y >= params.band.y || row >= params.rect.w { return; }
    let x = params.rect.x + id.x;
    let y = params.rect.y + row;
    let fw = params.shape.x;
    let fh = params.shape.y;
    let idx = y * fw + x;
    let local = row * params.rect.z + id.x;
    let v = fine[idx];
    let hi = upper_gamma(v);
    let center = u32(params.gains.z) - 1u;
    if center != hi && center + 1u != hi { return; }
    let pad = params.band.w;
    let wx = clamp(x + pad, 1u, ((fw + 2u * pad - 1u) & ~1u) - 1u);
    let wy = clamp(y + pad, 1u, ((fh + 2u * pad - 1u) & ~1u) - 1u);
    let l = sub(coarse[idx], expand(wx, wy, 0u));
    let a = gamma_weight(v, hi);
    if center == hi { plane[params.rect.z * params.rect.w + local] = mul(l, a); }
    else { plane[local] = mul(l, sub(1.0, a)); }
}

// Here coarse holds the two products and reconstruction the level below.
fn sum_terms(x: u32, y: u32) -> f32 {
    let fw = params.shape.x;
    let fh = params.shape.y;
    let pad = params.band.w;
    let wx = clamp(x + pad, 1u, ((fw + 2u * pad - 1u) & ~1u) - 1u);
    let wy = clamp(y + pad, 1u, ((fh + 2u * pad - 1u) & ~1u) - 1u);
    let idx = (y - params.rect.y) * params.rect.z + x - params.rect.x;
    return add(add(expand(wx, wy, 0u), coarse[idx]), coarse[params.rect.z * params.rect.w + idx]);
}

@compute @workgroup_size(16, 16)
fn sum_plane(@builtin(global_invocation_id) id: vec3<u32>,
             @builtin(local_invocation_index) lane: u32) {
    rounding_lane = lane;
    let row = params.band.x + id.y;
    if id.x >= params.rect.z || id.y >= params.band.y || row >= params.rect.w { return; }
    let x = params.rect.x + id.x;
    let y = params.rect.y + row;
    plane[y * params.shape.x + x] = sum_terms(x, y);
}

@compute @workgroup_size(16, 16)
fn sum_lab(@builtin(global_invocation_id) id: vec3<u32>,
           @builtin(local_invocation_index) lane: u32) {
    rounding_lane = lane;
    let row = params.band.x + id.y;
    if id.x >= params.rect.z || id.y >= params.band.y || row >= params.rect.w { return; }
    let x = params.rect.x + id.x;
    let y = params.rect.y + row;
    let i = y * params.image.z + x;
    output[row * u32(params.gains.w) + id.x] = vec4<f32>(mul(100.0, sum_terms(x, y)), source[i].yzw);
}
