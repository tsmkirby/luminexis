// SPDX-License-Identifier: GPL-3.0-or-later
// Global adaptive Dehaze. Select the two exact 95th percentiles by radix
// instead of permuting the picture. Ties all contribute, in raster order.
struct Model {
    light: vec3<f32>, minimum: f32,
    inverse: vec3<f32>, count: u32,
    haze: f32, cutoff: f32, prefix: u32, rank: u32,
    bins: array<atomic<u32>, 256>,
}
@group(0) @binding(4) var<storage, read_write> model: Model;
@group(0) @binding(5) var<storage, read_write> flags: array<u32>;
var<workgroup> counts: array<atomic<u32>, 256>;

@compute @workgroup_size(8, 8)
fn dark_horizontal(@builtin(global_invocation_id) p: vec3<u32>) {
    if !inside(p.xy) { return; }
    var dark = 3.4028234663852886e+38;
    let end = min(p.x + params.radius + 1u, params.extent.x);
    for (var x = max(p.x, params.radius) - params.radius; x < end; x++) {
        let rgb = source[p.y * params.extent.x + x].xyz;
        dark = min(dark, min(min(rgb.x, rgb.y), rgb.z));
    }
    destination[index(p.xy)] = vec4<f32>(dark);
}

fn brightness(i: u32) -> f32 {
    let v = source[i].xyz;
    return (v.x + v.y) + v.z;
}

@compute @workgroup_size(256)
fn histogram(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) id: u32) {
    let shift = 24u - (params.mode % 4u) * 8u;
    let mask = ~(0xffffffffu >> (24u - shift));
    let n = params.extent.x * params.extent.y;
    for (var j = 0u; j < 16u; j++) {
        let i = group.x * 4096u + j * 256u + id;
        if i >= n { break; }
        var v = auxiliary[i].x;
        if params.mode >= 4u {
            if v < model.haze { continue; }
            v = brightness(i);
        }
        let bits = bitcast<u32>(v);
        let key = bits ^ select(0x80000000u, 0xffffffffu, (bits >> 31u) != 0u);
        if (key & mask) == model.prefix {
            atomicAdd(&counts[(key >> shift) & 255u], 1u);
        }
    }
    workgroupBarrier();
    let total = atomicLoad(&counts[id]);
    if total != 0u { atomicAdd(&model.bins[id], total); }
}

@compute @workgroup_size(1)
fn percentile() {
    let digit_index = params.mode % 4u;
    if digit_index == 0u {
        var count = 0u;
        for (var i = 0u; i < 256u; i++) { count += atomicLoad(&model.bins[i]); }
        model.rank = u32(f32(count) * 0.95);
    }
    var digit = 0u;
    for (var i = 0u; i < 256u; i++) {
        let count = atomicLoad(&model.bins[i]);
        if model.rank < count { digit = i; break; }
        model.rank -= count;
    }
    for (var i = 0u; i < 256u; i++) { atomicStore(&model.bins[i], 0u); }
    let key = model.prefix | (digit << (24u - digit_index * 8u));
    model.prefix = key;
    if digit_index == 3u {
        let v = bitcast<f32>(key ^ select(0xffffffffu, 0x80000000u, (key >> 31u) != 0u));
        if params.mode == 3u { model.haze = v; } else { model.cutoff = v; }
        model.prefix = 0u;
    }
}

@compute @workgroup_size(128)
fn select_light(@builtin(global_invocation_id) p: vec3<u32>) {
    let n = params.extent.x * params.extent.y;
    if p.x * 32u >= n { return; }
    var bits = 0u;
    for (var j = 0u; j < 32u; j++) {
        let i = p.x * 32u + j;
        if i < n && auxiliary[i].x >= model.haze && brightness(i) >= model.cutoff {
            bits |= 1u << j;
        }
    }
    flags[p.x] = bits;
}

// Keep the reference f32 sum order. Each dispatch consumes at most 64K
// pixels, even in the all-equal case. Skip empty runs 32 pixels at a time.
fn set_minimum() {
    let depth = select(44.36142, -1.125 * log(model.haze), model.haze > 0.0);
    model.minimum = clamp(exp(-params.floor * depth), 1.0 / 1024.0, 1.0);
}

@compute @workgroup_size(1)
fn sum_light() {
    if params.mode == 1u { set_minimum(); return; }
    let end = (params.extent.x * params.extent.y + 31u) / 32u;
    let stop = min(end, params.origin.x + 2048u);
    var sum = model.light;
    var count = model.count;
    for (var i = params.origin.x; i < stop; i++) {
        var bits = flags[i];
        while bits != 0u {
            sum += source[i * 32u + countTrailingZeros(bits)].xyz;
            count++;
            bits &= bits - 1u;
        }
    }
    model.count = count;
    model.light = sum;
    if stop == end {
        let light = sum * div(1.0, f32(max(count, 1u)));
        model.light = light;
        // No usable ambient colour in a black frame. Avoid 0 * infinity.
        model.inverse = vec3<f32>(0.0);
        if all(abs(light) >= vec3<f32>(1.17549435e-38)) {
            model.inverse = vec3<f32>(div(1.0, light.x), div(1.0, light.y), div(1.0, light.z));
        }
        set_minimum();
    }
}
