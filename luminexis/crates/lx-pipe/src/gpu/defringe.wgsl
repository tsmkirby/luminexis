// SPDX-License-Identifier: GPL-3.0-or-later
// GreyCard's ordered defringe neighborhood accumulation, after RawTherapee
// PF_correct_RT by Emil Martinec and Ingo Weyrich.

struct Frame {
    width: u32,
    height: u32,
    reach: u32,
}

@group(0) @binding(0) var<storage, read> frame: Frame;
// Original a/b, reciprocal deviation weight, hue window amount.
@group(0) @binding(1) var<storage, read> pixels: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read_write> chroma: array<vec2<f32>>;

@compute @workgroup_size(16, 8)
fn apply(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= frame.width || id.y >= frame.height {
        return;
    }
    let i = id.y * frame.width + id.x;
    let input = pixels[i];
    if input.w <= 0.0 {
        return;
    }
    let x0 = u32(max(i32(id.x) - i32(frame.reach) + 1, 0));
    let y0 = u32(max(i32(id.y) - i32(frame.reach) + 1, 0));
    let x1 = min(id.x + frame.reach, frame.width);
    let y1 = min(id.y + frame.reach, frame.height);
    var sum = vec2<f32>(0.0);
    var norm = 0.0;
    for (var y = y0; y < y1; y++) {
        for (var x = x0; x < x1; x++) {
            let neighbor = pixels[y * frame.width + x];
            sum += neighbor.z * neighbor.xy;
            norm += neighbor.z;
        }
    }
    let mean = sum / norm;
    if input.w >= 1.0 {
        chroma[i] = mean;
    } else {
        chroma[i] = input.xy + input.w * (mean - input.xy);
    }
}
