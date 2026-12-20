// Each output block has two immutable linear halo rows and columns.
const VNG_BLOCK: i32 = 16;
const HALO: i32 = VNG_BLOCK + 4;
var<workgroup> linear: array<vec4<f32>, 400>;

@compute @workgroup_size(16, 16)
fn vng(@builtin(workgroup_id) block: vec3<u32>, @builtin(local_invocation_index) lane: u32) {
    rounding_lane = lane;
    let first_row = i32(block.y) * VNG_BLOCK + params[2];
    let first_col = i32(block.x) * VNG_BLOCK;
    for (var p = i32(lane); p < HALO * HALO; p += VNG_BLOCK * VNG_BLOCK) {
        let y = first_row + p / HALO - 2;
        let x = first_col + p % HALO - 2;
        if inside(y, x) {
            linear[p] = vec4<f32>(linear_pixel(y, x), 0.0);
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
        output[dst] = center;
        return;
    }
    let phase = (row % 6 * 6 + col % 6) * 2;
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
        output[dst] = center;
        return;
    }
    let threshold = low + high * 0.5;
    let color = fc(row, col);
    let neighbors = array<vec2<i32>, 8>(
        vec2(-1, -1), vec2(0, -1), vec2(1, -1), vec2(1, 0),
        vec2(1, 1), vec2(0, 1), vec2(-1, 1), vec2(-1, 0));
    var sum = vec3<f32>(0.0);
    var count = 0;
    for (var d = 0; d < 8; d++) {
        if gradients[d] > threshold { continue; }
        let n = neighbors[d];
        let delta = n.y * HALO + n.x;
        var pixel = linear[p + delta].rgb;
        if fc(row + n.y, col + n.x) != color && fc(row + 2 * n.y, col + 2 * n.x) == color {
            pixel[color] = (center[color] + linear[p + 2 * delta][color]) * 0.5;
        }
        sum += pixel;
        count++;
    }
    let scale = divide(1.0, f32(count));
    var result = vec3<f32>(0.0);
    for (var c = 0u; c < 3u; c++) {
        result[c] = max(0.0, center[color] + mul(sum[c] - sum[color], scale));
    }
    result[color] = center[color];
    output[dst] = vec4<f32>(result, 0.0);
}
