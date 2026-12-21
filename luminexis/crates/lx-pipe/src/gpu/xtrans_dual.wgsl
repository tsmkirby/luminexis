// GPL-3.0-or-later. X-Trans dual blend from darktable dual.c, basics.c and
// develop/masks/detail.c. The two low-detail buffers cover one band and its halo.
@group(0) @binding(5) var<storage, read_write> response: array<f32>;
@group(0) @binding(6) var<storage, read> dual_params: array<f32>;

@compute @workgroup_size(16, 16)
fn dual_linear(@builtin(global_invocation_id) id: vec3<u32>, @builtin(local_invocation_index) lane: u32) {
    rounding_lane = lane;
    let x = i32(id.x);
    let y = i32(id.y);
    if x >= params[0] || y >= params[4] { return; }
    let p = (y * params[0] + x) * 4;
    var rgb: vec3<f32>;
    if params[7] == 0 {
        rgb = linear_pixel(y + params[3], x);
    } else {
        let pixel = bayer_linear(y + params[3], x, bitcast<u32>(params[7]));
        rgb = vec3<f32>(pixel.r, (pixel.g + pixel.a) * 0.5, pixel.b);
    }
    scratch[p] = rgb.r;
    scratch[p + 1] = rgb.g;
    scratch[p + 2] = rgb.b;
}

fn low_at(p: i32) -> vec3<f32> {
    let base = p * 4;
    return vec3<f32>(bitcast<f32>(lookup[base]), bitcast<f32>(lookup[base + 1]), bitcast<f32>(lookup[base + 2]));
}

fn median_pair(v: ptr<function, array<vec2<f32>, 9>>, a: i32, b: i32) {
    let left = (*v)[a];
    let right = (*v)[b];
    (*v)[a] = min(left, right);
    (*v)[b] = max(left, right);
}

fn smooth_at(x: i32, row: i32) -> vec3<f32> {
    let w = params[0];
    let y = row - params[3];
    let p = y * w + x;
    let center = low_at(p);
    if x <= 0 || x + 1 >= w || row <= 0 || row + 1 >= params[1] || y <= 0 || y + 1 >= params[4] {
        return center;
    }
    var taps: array<vec2<f32>, 9>;
    for (var i = 0; i < 9; i++) {
        let rgb = low_at(p + (i / 3 - 1) * w + i % 3 - 1);
        taps[i] = rgb.rb - vec2<f32>(rgb.g);
    }
    median_pair(&taps, 1, 2);
    median_pair(&taps, 4, 5);
    median_pair(&taps, 7, 8);
    median_pair(&taps, 0, 1);
    median_pair(&taps, 3, 4);
    median_pair(&taps, 6, 7);
    median_pair(&taps, 1, 2);
    median_pair(&taps, 4, 5);
    median_pair(&taps, 7, 8);
    median_pair(&taps, 0, 3);
    median_pair(&taps, 5, 8);
    median_pair(&taps, 4, 7);
    median_pair(&taps, 3, 6);
    median_pair(&taps, 1, 4);
    median_pair(&taps, 2, 5);
    median_pair(&taps, 4, 7);
    median_pair(&taps, 4, 2);
    median_pair(&taps, 6, 4);
    median_pair(&taps, 4, 2);
    return vec3<f32>(max(0.0, taps[4].x + center.g), center.g, max(0.0, taps[4].y + center.g));
}

@compute @workgroup_size(16, 16)
fn dual_smooth(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = i32(id.x);
    let y = i32(id.y);
    if x >= params[0] || y >= params[4] { return; }
    let rgb = smooth_at(x, y + params[3]);
    let p = (y * params[0] + x) * 4;
    scratch[p] = rgb.r;
    scratch[p + 1] = rgb.g;
    scratch[p + 2] = rgb.b;
}

// At zero mask threshold the sigmoid amplifies one-ulp luma differences.
// Correct the device square root by testing the midpoint to its neighbor.
fn intensity_sqrt(value: f32) -> f32 {
    let q = sqrt(value);
    if !(q > 0.0 && q < 3.402823466e38) { return q; }
    let residual = fma(-q, q, value);
    let bits = bitcast<u32>(q);
    let neighbor = bitcast<f32>(select(bits - 1u, bits + 1u, residual > 0.0));
    let step = neighbor - q;
    let distance = fma(-q, step, residual);
    let midpoint = mul(mul(step, step), 0.25);
    let beyond = select((distance < midpoint), (distance > midpoint), residual > 0.0);
    return select(q, neighbor, residual != 0.0 && (beyond || (distance == midpoint && (bits & 1u) != 0u)));
}

fn intensity(p: i32) -> f32 {
    let rgb = output[p].rgb;
    let r = max(0.0, mul(rgb.r, dual_params[1]));
    let g = max(0.0, mul(rgb.g, dual_params[2]));
    let b = max(0.0, mul(rgb.b, dual_params[3]));
    return intensity_sqrt(mul(add(add(r, g), b), 1.0 / 3.0));
}

@compute @workgroup_size(16, 16)
fn dual_scharr(@builtin(global_invocation_id) id: vec3<u32>, @builtin(local_invocation_index) lane: u32) {
    rounding_lane = lane;
    let x = i32(id.x);
    let y = i32(id.y) + params[2];
    let w = params[0];
    if x >= w || y >= params[5] { return; }
    let p = clamp(y, 1, params[1] - 2) * w + clamp(x, 1, w - 2);
    let nw = intensity(p - w - 1);
    let ne = intensity(p - w + 1);
    let sw = intensity(p + w - 1);
    let se = intensity(p + w + 1);
    let gx = add(mul(47.0 / 255.0, sub(add(nw, sw), add(ne, se))),
                 mul(162.0 / 255.0, sub(intensity(p - 1), intensity(p + 1))));
    let gy = add(mul(47.0 / 255.0, sub(add(nw, ne), add(sw, se))),
                 mul(162.0 / 255.0, sub(intensity(p - w), intensity(p + w))));
    let magnitude = sqrt(add(mul(gx, gx), mul(gy, gy)));
    let gradient = clamp(magnitude * (1.0 / 16.0), 0.0, 1.0);
    let exponent = sub(16.0, mul(dual_params[0], gradient));
    let bits = i32(add(f32(0x3f800000), mul(exponent, f32(0x402df854 - 0x3f800000))));
    response[y * w + x] = clamp(divide(1.0, add(1.0, bitcast<f32>(max(bits, 0)))), 0.0, 1.0);
}

fn axis(p: i32, a: i32, w: i32) -> f32 {
    return add(add(response[p - a*w], response[p - a]), add(response[p + a], response[p + a*w]));
}

fn diagonal(p: i32, a: i32, w: i32) -> f32 {
    return add(add(response[p - a*w - a], response[p - a*w + a]), add(response[p + a*w - a], response[p + a*w + a]));
}

fn mixed(p: i32, a: i32, b: i32, w: i32) -> f32 {
    let top = add(add(response[p - a*w - b], response[p - a*w + b]),
                  add(response[p - b*w - a], response[p - b*w + a]));
    let bottom = add(add(response[p + b*w - a], response[p + b*w + a]),
                     add(response[p + a*w - b], response[p + a*w + b]));
    return add(top, bottom);
}

fn coefficient(index: i32) -> f32 { return dual_params[4 + index]; }

fn gaussian(row: i32, x: i32) -> f32 {
    let w = params[0];
    let p = row * w + x;
    if row >= 4 && row + 4 < params[1] && x >= 4 && x + 4 < w {
        let t0 = mul(coefficient(14), mixed(p, 4, 2, w));
        let t1 = mul(coefficient(9), mixed(p, 4, 1, w));
        let t2 = mul(coefficient(4), axis(p, 4, w));
        let t3 = mul(coefficient(18), diagonal(p, 3, w));
        let t4 = mul(coefficient(13), mixed(p, 3, 2, w));
        let t5 = mul(coefficient(8), mixed(p, 3, 1, w));
        let t6 = mul(coefficient(3), axis(p, 3, w));
        let t7 = mul(coefficient(12), diagonal(p, 2, w));
        let t8 = mul(coefficient(7), mixed(p, 2, 1, w));
        let t9 = mul(coefficient(2), axis(p, 2, w));
        let t10 = mul(coefficient(6), diagonal(p, 1, w));
        let t11 = mul(coefficient(1), axis(p, 1, w));
        let t12 = mul(coefficient(0), response[p]);
        return add(add(t10, add(t4, add(t12, add(t2, t6)))),
                   add(add(add(t1, add(t9, t11)), t5), add(t8, add(t0, add(t3, t7)))));
    }
    var sum = 0.0;
    for (var dy = max(-4, -row); dy <= min(4, params[1] - row - 1); dy++) {
        for (var dx = max(-4, -x); dx <= min(4, w - x - 1); dx++) {
            sum = add(sum, mul(response[p + dy*w + dx], coefficient(abs(dy)*5 + abs(dx))));
        }
    }
    return sum;
}

@compute @workgroup_size(16, 16)
fn dual_blend(@builtin(global_invocation_id) id: vec3<u32>, @builtin(local_invocation_index) lane: u32) {
    rounding_lane = lane;
    let x = i32(id.x);
    let row = i32(id.y) + params[2];
    if x >= params[0] || row >= params[5] { return; }
    let p = row * params[0] + x;
    let high = output[p].rgb;
    let blend = clamp(gaussian(row, x), 0.0, 1.0);
    if params[6] != 0 {
        output[p] = vec4<f32>(high, blend);
        return;
    }
    let low = smooth_at(x, row);
    output[p] = vec4<f32>(add(low.r, mul(blend, high.r - low.r)),
                          add(low.g, mul(blend, high.g - low.g)),
                          add(low.b, mul(blend, high.b - low.b)), 0.0);
}
