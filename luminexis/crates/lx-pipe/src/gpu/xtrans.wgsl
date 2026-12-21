// Shared X-Trans sampling and linear border, following darktable vng.c.
@group(0) @binding(0) var<storage, read> mosaic: array<f32>;
@group(0) @binding(1) var<storage, read_write> output: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> params: array<i32>;
@group(0) @binding(3) var<storage, read_write> scratch: array<f32>;
@group(0) @binding(4) var<storage, read> lookup: array<i32>;

// The precise Vulkan path decorates arithmetic with NoContraction. WGSL
// alone permits FMA, which can change a direction choice near a tie.
const native_rounding = false;
var<workgroup> rounding: array<atomic<u32>, 256>;
var<private> rounding_lane: u32;

fn pin(v: f32) -> f32 {
    if native_rounding { return v; }
    atomicStore(&rounding[rounding_lane], bitcast<u32>(v));
    return bitcast<f32>(atomicLoad(&rounding[rounding_lane]));
}

fn mul(a: f32, b: f32) -> f32 {
    return pin(a * b);
}

fn add(a: f32, b: f32) -> f32 { return pin(a + b); }
fn sub(a: f32, b: f32) -> f32 { return pin(a - b); }

fn fc(row: i32, col: i32) -> u32 {
    return u32(params[8 + (row + 600) % 6 * 6 + (col + 600) % 6]);
}

fn inside(y: i32, x: i32) -> bool {
    return y >= 0 && y < params[1] && x >= 0 && x < params[0];
}

fn sample(y: i32, x: i32) -> f32 {
    return max(0.0, mosaic[y * params[0] + x]);
}

// Match scalar division when the device implements it via a rounded reciprocal.
fn divide(a: f32, b: f32) -> f32 {
    let q = pin(a / b);
    if b == 0.0 { return q; }
    return fma(pin(fma(-q, b, a)), 1.0 / b, q);
}

fn linear_pixel(row: i32, col: i32) -> vec3<f32> {
    let edge = row == 0 || col == 0 || row == params[1] - 1 || col == params[0] - 1;
    let color = fc(row, col);
    var sum: array<f32, 3>;
    var count: array<i32, 3>;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            if !inside(row + y, col + x) { continue; }
            let c = fc(row + y, col + x);
            if !edge && c == color { continue; }
            let weight = select(1 << (u32(y == 0) + u32(x == 0)), 1, edge);
            sum[c] += sample(row + y, col + x) * f32(weight);
            count[c] += weight;
        }
    }
    let center = sample(row, col);
    var result = array<f32, 3>(center, center, center);
    for (var c = 0u; c < 3u; c++) {
        if c != color && (!edge || count[c] != 0) {
            result[c] = max(0.0, divide(sum[c], f32(count[c])));
        }
    }
    return vec3<f32>(result[0], result[1], result[2]);
}

@compute @workgroup_size(16, 16)
fn border(@builtin(global_invocation_id) id: vec3<u32>, @builtin(local_invocation_index) lane: u32) {
    rounding_lane = lane;
    let row = i32(id.y) + params[2];
    let col = i32(id.x);
    let pad = params[3];
    if inside(row, col) &&
       (row < pad || col < pad || row >= params[1] - pad || col >= params[0] - pad) {
        output[row * params[0] + col] = vec4<f32>(linear_pixel(row, col), 0.0);
    }
}

fn bayer_color4(row: i32, col: i32, filters4: u32) -> u32 {
    let shift = 2 * (((row * 2) & 14) + (col & 1));
    return (filters4 >> u32(shift)) & 3u;
}

fn bayer_linear(row: i32, col: i32, filters4: u32) -> vec4<f32> {
    let edge = row == 0 || col == 0 || row == params[1] - 1 || col == params[0] - 1;
    let color = bayer_color4(row, col, filters4);
    var sum: array<f32, 4>;
    var count: array<i32, 4>;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            if !inside(row + y, col + x) { continue; }
            let c = bayer_color4(row + y, col + x, filters4);
            if c == color { continue; }
            let weight = select(1 << (u32(y == 0) + u32(x == 0)), 1, edge);
            sum[c] = add(sum[c], mul(sample(row + y, col + x), f32(weight)));
            count[c] += weight;
        }
    }
    let center = sample(row, col);
    var result = array<f32, 4>(center, center, center, center);
    for (var c = 0u; c < 4u; c++) {
        if count[c] != 0 {
            result[c] = divide(sum[c], f32(count[c]));
        }
    }
    return vec4<f32>(result[0], result[1], result[2], result[3]);
}
