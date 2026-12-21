// Each output block has two immutable linear halo rows and columns.
const VNG_BLOCK: i32 = 16;
const HALO: i32 = VNG_BLOCK + 4;
var<workgroup> linear: array<vec4<f32>, 400>;

fn vng_color(row: i32, col: i32, bayer: bool) -> u32 {
    if bayer {
        return bayer_color4(row, col, bitcast<u32>(params[6]));
    }
    return fc(row, col);
}

fn vng_pixel(pixel: vec4<f32>, bayer: bool) -> vec4<f32> {
    if bayer {
        return vec4<f32>(max(vec3<f32>(pixel.r, (pixel.g + pixel.a) * 0.5, pixel.b), vec3<f32>(0.0)), 0.0);
    }
    return vec4<f32>(max(pixel.rgb, vec3<f32>(0.0)), 0.0);
}

@compute @workgroup_size(16, 16)
fn vng(@builtin(workgroup_id) block: vec3<u32>, @builtin(local_invocation_index) lane: u32) {
    rounding_lane = lane;
    let bayer = params[5] != 0;
    let first_row = i32(block.y) * VNG_BLOCK + params[2];
    let first_col = i32(block.x) * VNG_BLOCK;
    for (var p = i32(lane); p < HALO * HALO; p += VNG_BLOCK * VNG_BLOCK) {
        let y = first_row + p / HALO - 2;
        let x = first_col + p % HALO - 2;
        if inside(y, x) {
            if bayer {
                linear[p] = bayer_linear(y, x, bitcast<u32>(params[6]));
            } else {
                linear[p] = vec4<f32>(linear_pixel(y, x), 0.0);
            }
        }
    }
    workgroupBarrier();
    let dy = i32(lane) / VNG_BLOCK;
    let dx = i32(lane) % VNG_BLOCK;
    let row = first_row + dy;
    let col = first_col + dx;
    if !inside(row, col) { return; }
    let p = (dy + 2) * HALO + dx + 2;
    let center = linear[p];
    let dst = row * params[0] + col;
    if row < 2 || col < 2 || row >= params[1] - 2 || col >= params[0] - 2 {
        output[dst] = vng_pixel(center, bayer);
        return;
    }
    let phase = select((row % 6 * 6 + col % 6) * 2, ((row & 7) * 2 + (col & 1)) * 2, bayer);
    var gradients = array<f32, 8>();
    // Terms are packed per phase in the order used by the CPU worker.
    let first = lookup[phase];
    let end = lookup[phase + 1];
    for (var i = first; i < end; i += 4) {
        let c = u32(lookup[i + 2] & 3);
        let weight = f32(lookup[i + 2] >> 2);
        let diff = abs(linear[p + lookup[i]][c] - linear[p + lookup[i + 1]][c]) * weight;
        let dirs = u32(lookup[i + 3]);
        for (var d = 0u; d < 8u; d++) {
            if (dirs & (1u << d)) != 0u { gradients[d] += diff; }
        }
    }
    var low = gradients[0];
    var high = gradients[0];
    for (var d = 1; d < 8; d++) {
        low = min(low, gradients[d]);
        high = max(high, gradients[d]);
    }
    if high == 0.0 {
        output[dst] = vng_pixel(center, bayer);
        return;
    }
    let threshold = low + high * 0.5;
    let color = vng_color(row, col, bayer);
    let neighbors = array<vec2<i32>, 8>(
        vec2(-1, -1), vec2(0, -1), vec2(1, -1), vec2(1, 0),
        vec2(1, 1), vec2(0, 1), vec2(-1, 1), vec2(-1, 0));
    var sum = vec4<f32>(0.0);
    var count = 0;
    for (var d = 0; d < 8; d++) {
        if gradients[d] > threshold { continue; }
        let n = neighbors[d];
        let delta = n.y * HALO + n.x;
        var pixel = linear[p + delta];
        if vng_color(row + n.y, col + n.x, bayer) != color
            && vng_color(row + 2 * n.y, col + 2 * n.x, bayer) == color {
            let average = (center[color] + linear[p + 2 * delta][color]) * 0.5;
            pixel = select(pixel, vec4<f32>(average), vec4<u32>(color) == vec4<u32>(0u, 1u, 2u, 3u));
        }
        sum += pixel;
        count++;
    }
    let scale = divide(1.0, f32(count));
    var result: array<f32, 4>;
    for (var c = 0u; c < select(3u, 4u, bayer); c++) {
        result[c] = center[color] + mul(sum[c] - sum[color], scale);
    }
    result[color] = center[color];
    output[dst] = vng_pixel(vec4<f32>(result[0], result[1], result[2], result[3]), bayer);
}
