struct Params {
    extent: vec4<u32>,
    origins: vec2<i32>,
    kind: u32,
    padding: u32,
    matrix: vec4<f32>,
    offset: vec2<f32>,
    padding2: vec2<u32>,
}

@group(0) @binding(0) var<storage, read> src: array<vec4<f32>>;
@group(0) @binding(1) var<storage, read_write> dst: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> p: Params;

const PI = 3.141592653589793;
const PI2 = f32(PI) * f32(PI);

// Preserve the raster address on backends where WGSL may contract products.
const native_rounding = false;
var<workgroup> rounded: array<atomic<u32>, 256>;

fn pin(value: f32, lane: u32) -> f32 {
    if native_rounding {
        return value;
    }
    atomicStore(&rounded[lane], bitcast<u32>(value));
    return bitcast<f32>(atomicLoad(&rounded[lane]));
}

fn sine_parts(arg: f32) -> vec2<f32> {
    let scaled = (f32(PI) - abs(arg)) * (arg * (4.0 / PI2));
    return vec2<f32>(scaled, 0.225 * (abs(scaled) - 1.0) + 1.0);
}

fn tap(t: f32, radius: i32) -> f32 {
    if p.kind == 0u {
        return 1.0 - abs(t);
    }
    if p.kind == 1u {
        let a = abs(t);
        let t2 = t * t;
        let t5 = 5.0 * a;
        if a <= 1.0 {
            return ((3.0 * t2 - t5) * a + 2.0) * 0.5;
        }
        return (a * ((t5 - t2) - 8.0) + 4.0) * 0.5;
    }
    let a = i32(t);
    let width = f32(radius);
    let sign = select(width, -width, (a & 1) != 0);
    let s1 = sine_parts((t - f32(a)) * f32(PI));
    let s2 = sine_parts((t * f32(PI)) * (1.0 / width));
    let num = ((s1.x * s2.x) * s2.y) * (sign * s1.y) + 1e-9;
    let denom = ((t * t) * PI2) + 1e-9;
    return num / denom;
}

struct Kernel {
    weights: array<f32, 6>,
    norm: f32,
}

fn kernel(coord: f32, radius: i32) -> Kernel {
    let phase = coord - f32(i32(floor(coord)) - radius + 1);
    var result: Kernel;
    for (var j = 0; j < 2 * radius; j++) {
        var t = phase - f32(j);
        if j >= 4 {
            t = (phase - f32(j - 4)) - 4.0;
        }
        result.weights[j] = tap(t, radius);
    }
    result.norm = 1.0;
    if p.kind >= 2u {
        result.norm = (result.weights[0] + result.weights[2])
                    + (result.weights[1] + result.weights[3]);
        if radius == 3 {
            result.norm = (result.norm + result.weights[4]) + result.weights[5];
        }
    }
    return result;
}

fn mirror(i: i32, last: i32) -> u32 {
    return u32(clamp(select(select(i, -i, i < 0), last - (i - last), i > last), 0, last));
}

@compute @workgroup_size(16, 16)
fn cs(@builtin(global_invocation_id) id: vec3<u32>, @builtin(local_invocation_index) lane: u32) {
    if id.x >= p.extent.z || id.y >= p.extent.w {
        return;
    }
    let out_index = id.y * p.extent.z + id.x;
    let pos = vec2<f32>(vec2<i32>(id.xy) + p.origins);
    let x = (pin(pos.x * p.matrix.x, lane) - pin(pos.y * p.matrix.y, lane)) + p.offset.x;
    let y = p.offset.y + (pin(pos.y * p.matrix.w, lane) - pin(pos.x * p.matrix.z, lane));
    let base = vec2<i32>(vec2<f32>(x,y));
    if any(base < vec2<i32>(0)) || any(base >= vec2<i32>(p.extent.xy)) {
        dst[out_index] = vec4<f32>(0.0);
        return;
    }
    let radius = select(select(2, 3, p.kind == 3u), 1, p.kind == 0u);
    let kx = kernel(x, radius);
    let ky = kernel(y, radius);
    let first = base - vec2<i32>(radius - 1);
    let n = 2 * radius;
    var pixel = vec4<f32>(0.0);
    for (var i = 0; i < n; i++) {
        let row = mirror(first.y + i, i32(p.extent.y) - 1) * p.extent.x;
        var horizontal = vec4<f32>(0.0);
        for (var j = 0; j < n; j++) {
            let col = mirror(first.x + j, i32(p.extent.x) - 1);
            horizontal += kx.weights[j] * src[row + col];
        }
        pixel += ky.weights[i] * horizontal;
    }
    dst[out_index] = pixel * (1.0 / (kx.norm * ky.norm));
}
