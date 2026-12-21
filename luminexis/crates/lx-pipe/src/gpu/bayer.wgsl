// Full-size passthrough and CPU-compatible Bayer preview sampling.
// See darktable demosaic_other.cl, demosaic_ppg.cl and imageop_math.c.
struct Params {
    width: u32,
    height: u32,
    output_width: u32,
    output_height: u32,
    filters: u32,
    mode: u32,
    footprint: f32,
    samples: u32,
}
@group(0) @binding(0) var<storage, read> raw: array<f32>;
@group(0) @binding(1) var<storage, read_write> rgba: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> p: Params;
const native_rounding = false;
var<workgroup> positions: array<atomic<u32>, 256>;

fn color(x: u32, y: u32) -> u32 {
    return (p.filters >> (2u * (((y * 2u) & 14u) + (x & 1u)))) & 3u;
}

fn sample_at(x: u32, y: u32, step: u32) -> vec3<f32> {
    let i = y * p.width + x;
    if step == 1u {
        return vec3<f32>(raw[i]);
    }
    return vec3<f32>(raw[i], raw[i + 1u] + raw[i + p.width], raw[i + p.width + 1u]);
}

struct Axis {
    start: u32,
    last: u32,
    fraction: f32,
    complete: bool,
}

fn axis(index: u32, extent: u32, phase: u32, step: u32, lane: u32) -> Axis {
    var position = f32(index) * p.footprint;
    // Align and subtract from the same rounded position on WGSL-only devices.
    if !native_rounding {
        atomicStore(&positions[lane], bitcast<u32>(position));
        position = bitcast<f32>(atomicLoad(&positions[lane]));
    }
    let mask = ~(step - 1u);
    let aligned = u32(position) & mask;
    let start = min(aligned, (extent - 3u * step) & mask) + phase;
    let end = start + step * p.samples;
    let last = min(end, ((extent - 3u * step + 1u) & mask) + phase);
    return Axis(start, last, (position - f32(aligned)) / f32(step), last == end);
}

fn divisor(a: Axis) -> f32 {
    if a.complete {
        return f32(p.samples + 1u);
    }
    return f32((a.last - a.start) / 2u + 1u) - a.fraction;
}

fn preview(index: vec2<u32>, lane: u32) -> vec3<f32> {
    let step = select(2u, 1u, p.mode == 2u);
    var phase = vec2<u32>(0u);
    if step == 2u {
        phase.x = select(0u, 1u, color(1u, 0u) != 1u);
        if color(phase.x, 0u) != 0u {
            phase = vec2<u32>(phase.x ^ 1u, 1u);
        }
    }
    let x = axis(index.x, p.width, phase.x, step, lane);
    let y = axis(index.y, p.height, phase.y, step, lane);
    let left = 1.0 - x.fraction;
    let top = 1.0 - y.fraction;
    var sum = (left * top) * sample_at(x.start, y.start, step);
    for (var j = y.start + step; j <= y.last; j += step) {
        sum += left * sample_at(x.start, j, step);
    }
    for (var i = x.start + step; i <= x.last; i += step) {
        sum += top * sample_at(i, y.start, step);
    }
    for (var j = y.start + step; j <= y.last; j += step) {
        for (var i = x.start + step; i <= x.last; i += step) {
            sum += sample_at(i, j, step);
        }
    }
    let right = x.last + step;
    let bottom = y.last + step;
    if x.complete {
        for (var j = y.start + step; j <= y.last; j += step) {
            sum += x.fraction * sample_at(right, j, step);
        }
        sum += (x.fraction * top) * sample_at(right, y.start, step);
    }
    if y.complete {
        for (var i = x.start + step; i <= x.last; i += step) {
            sum += y.fraction * sample_at(i, bottom, step);
        }
        sum += (left * y.fraction) * sample_at(x.start, bottom, step);
    }
    if x.complete && y.complete {
        sum += (x.fraction * y.fraction) * sample_at(right, bottom, step);
    }
    let weight = divisor(x) * divisor(y);
    if step == 1u && weight == 0.0 {
        return vec3<f32>(0.0);
    }
    let green = select(0.5, 1.0, step == 1u);
    return (max(sum, vec3<f32>(0.0)) / weight) * vec3<f32>(1.0, green, 1.0);
}

@compute @workgroup_size(16, 16)
fn main(@builtin(global_invocation_id) id: vec3<u32>, @builtin(local_invocation_index) lane: u32) {
    if id.x >= p.output_width || id.y >= p.output_height {
        return;
    }
    var rgb: vec3<f32>;
    if p.mode >= 2u {
        rgb = preview(id.xy, lane);
    } else {
        let v = raw[id.y * p.width + id.x];
        if p.mode == 0u {
            rgb = vec3<f32>(v);
        } else {
            let c = color(id.x, id.y);
            rgb = select(vec3<f32>(0.0), vec3<f32>(v), vec3<u32>(c) == vec3<u32>(0u, 1u, 2u));
        }
    }
    rgba[id.y * p.output_width + id.x] = vec4<f32>(rgb, 0.0);
}
