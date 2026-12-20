struct Params {
    image: vec4<u32>,
    shape: vec4<u32>,
    band: vec4<u32>,
    curve: vec4<f32>,
    gains: vec4<f32>,
}

@group(0) @binding(0) var<storage, read> source: array<vec4<f32>>;
@group(0) @binding(1) var<storage, read> fine: array<f32>;
@group(0) @binding(2) var<storage, read> coarse: array<f32>;
@group(0) @binding(3) var<storage, read> reconstruction: array<f32>;
@group(0) @binding(4) var<storage, read_write> plane: array<f32>;
@group(0) @binding(5) var<storage, read_write> output: array<vec4<f32>>;
@group(0) @binding(6) var<storage, read> params: Params;

fn gamma(i: u32) -> f32 {
    return (f32(i) + 0.5) * (1.0 / 6.0);
}

fn remap(x: f32, center: f32, vector_lane: bool) -> f32 {
    let sigma = params.curve.w;
    let c = x - center;
    let neg_c = center - x;
    var v: f32;
    if c > 2.0 * sigma {
        v = (center + sigma) + params.curve.y * (c - sigma);
    } else if c < -2.0 * sigma {
        v = (center - sigma) + params.curve.x * (sigma + c);
    } else if c > 0.0 {
        let t = clamp(c * params.gains.x, 0.0, 1.0);
        v = center + (sigma * t) * (t * (params.curve.y + 1.0) + 2.0 * (1.0 - t));
    } else {
        let t = clamp(neg_c * params.gains.x, 0.0, 1.0);
        let adjustment = select((2.0 * sigma) * (t * (1.0 - t)),
                                ((2.0 * sigma) * t) * (1.0 - t), vector_lane);
        v = (center + (-(params.curve.x + 1.0) * sigma) * (t * t)) - adjustment;
    }
    let bits = i32(params.gains.y * (c * neg_c) + 1065353216.0);
    let e = bitcast<f32>(max(0, bits));
    return (params.curve.z * c) * e + v;
}

@compute @workgroup_size(16, 16)
fn prepare(@builtin(global_invocation_id) id: vec3<u32>) {
    let layer = id.x / params.band.z;
    let x = id.x % params.band.z;
    let y = params.band.x + id.y;
    let w = params.image.x;
    let h = params.image.y;
    if x >= w || id.y >= params.band.y || y >= h || layer >= 7u { return; }
    var l = source[y * params.image.z + x].x * 0.01;
    if layer != 0u { l = remap(l, gamma(layer - 1u), x < (w & ~3u)); }
    plane[(layer * h + y) * w + x] = l;
}

fn unpad(i: u32, pad: u32, n: u32) -> u32 {
    return min(max(i, pad) - pad, n - 1u);
}

// The intermediate has one extra column for the odd-width final output tap,
// whose vertical arithmetic is grouped differently by the CPU kernel.
@compute @workgroup_size(16, 16)
fn vertical(@builtin(global_invocation_id) id: vec3<u32>) {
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
    let value = select(((a + e) + 2.0 * c) + ((b + c) + d) * 4.0,
                       (a + e) + (4.0 * (b + d) + 6.0 * c), x == fw);
    plane[(layer * oh + y) * (fw + 1u) + x] = value;
}

@compute @workgroup_size(16, 16)
fn horizontal(@builtin(global_invocation_id) id: vec3<u32>) {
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
        value = ((a + 4.0 * b) + (6.0 * c + 4.0 * d)) + fine[row + fw];
    } else if (column & 1u) != 0u {
        value = (4.0 * d + 6.0 * c) + ((a + 4.0 * b) + e);
    } else {
        value = (a + e) + (4.0 * (b + d) + 6.0 * c);
    }
    plane[(layer * oh + y) * ow + x] = value * (1.0 / 256.0);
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
    if odd_x && odd_y { return 0.25 * ((b + r) + (c + br)); }
    if odd_x {
        let sum = (coarse_load(at - w, layer) + b) + (coarse_load(at - w + 1u, layer) + br);
        return fma(6.0, c + r, sum) * (1.0 / 16.0);
    }
    if odd_y {
        let sum = (coarse_load(at - 1u, layer) + r) + (coarse_load(at + w - 1u, layer) + br);
        return fma(6.0, c + b, sum) * (1.0 / 16.0);
    }
    let t = coarse_load(at - w, layer);
    let l = coarse_load(at - 1u, layer);
    let center = 6.0 * ((t + l) + (6.0 * c + (b + r)));
    let corners1 = coarse_load(at - w - 1u, layer) + br;
    let corners2 = coarse_load(at - w + 1u, layer) + coarse_load(at + w - 1u, layer);
    return (corners2 + (corners1 + center)) * (4.0 / 256.0);
}

fn collapse(x: u32, y: u32, pad: u32) -> f32 {
    let fw = params.shape.x;
    let fh = params.shape.y;
    let idx = y * fw + x;
    let v = fine[idx];
    var hi = 1u;
    if v >= gamma(4u) { hi = 5u; }
    else if v >= gamma(3u) { hi = 4u; }
    else if v >= gamma(2u) { hi = 3u; }
    else if v >= gamma(1u) { hi = 2u; }
    let lo = hi - 1u;
    let wx = clamp(x + pad, 1u, ((fw + 2u * pad - 1u) & ~1u) - 1u);
    let wy = clamp(y + pad, 1u, ((fh + 2u * pad - 1u) & ~1u) - 1u);
    let f0 = fine[(lo + 1u) * fw * fh + idx];
    let f1 = fine[(hi + 1u) * fw * fh + idx];
    let l0 = f0 - expand(wx, wy, lo + 1u);
    let l1 = f1 - expand(wx, wy, hi + 1u);
    let delta = v - gamma(lo);
    let gap = gamma(hi) - gamma(lo);
    let q = delta / gap;
    let a = clamp(fma(1.0 / gap, fma(-gap, q, delta), q), 0.0, 1.0);
    return (expand(wx, wy, 0u) + l0 * (1.0 - a)) + l1 * a;
}

@compute @workgroup_size(16, 16)
fn collapse_plane(@builtin(global_invocation_id) id: vec3<u32>) {
    let y = params.band.x + id.y;
    if id.x >= params.shape.x || id.y >= params.band.y || y >= params.shape.y { return; }
    plane[y * params.shape.x + id.x] = collapse(id.x, y, 0u);
}

@compute @workgroup_size(16, 16)
fn collapse_lab(@builtin(global_invocation_id) id: vec3<u32>) {
    let y = params.band.x + id.y;
    if id.x >= params.image.x || id.y >= params.band.y || y >= params.image.y { return; }
    let i = y * params.image.z + id.x;
    output[i] = vec4<f32>(100.0 * collapse(id.x, y, params.image.w), source[i].yzw);
}
