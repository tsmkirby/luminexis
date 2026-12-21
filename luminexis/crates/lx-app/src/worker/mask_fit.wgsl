// Transitional Fit compositor at the app's existing linear Rec.2020 checkpoint.
// Brush weights follow lx-mask's single additive stroke, and exposure uses the
// committed lx-op-exposure scale followed by the scene normal blend.
@group(0) @binding(0) var<storage, read> p: array<u32>;
@group(0) @binding(1) var<storage, read_write> stroke: array<f32>;
@group(0) @binding(2) var<storage, read> coverage: array<f32>;
@group(0) @binding(3) var<storage, read> input: array<vec4<f32>>;
@group(0) @binding(4) var<storage, read_write> output: array<vec4<f32>>;
@group(0) @binding(5) var<storage, read> lut: array<u32>;
@group(0) @binding(6) var display: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(7) var<storage, read> brush_weights: array<f32>;

@compute @workgroup_size(16, 16)
fn stamp(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= p[4] || id.y >= p[5] { return; }
    let xy = id.xy + vec2<u32>(p[2], p[3]);
    let uv = (vec2<f32>(xy) + 0.5) / vec2<f32>(f32(p[0]), f32(p[1]));
    let a = bitcast<vec2<f32>>(vec2<u32>(p[6], p[7]));
    let b = bitcast<vec2<f32>>(vec2<u32>(p[8], p[9]));
    let delta = b - a;
    let offset = uv - a;
    let length_squared = delta.x * delta.x + delta.y * delta.y;
    var t = 0.0;
    if length_squared > 0.0 {
        t = clamp((offset.x * delta.x + offset.y * delta.y) / length_squared, 0.0, 1.0);
    }
    let d = offset - t * delta;
    let distance = sqrt(d.x * d.x + d.y * d.y) / bitcast<f32>(p[10]);
    let edge = 1.0 - bitcast<f32>(p[11]);
    var eased = select(0.0, 1.0, distance >= 1.0);
    if 1.0 - edge >= 1e-6 {
        let u = clamp((distance - edge) / (1.0 - edge), 0.0, 1.0);
        eased = u * u * (3.0 - 2.0 * u);
    }
    let i = xy.y * p[0] + xy.x;
    stroke[i] = max(stroke[i], (1.0 - eased) * bitcast<f32>(p[12]));
}

@compute @workgroup_size(16, 16)
fn expose(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= p[0] || id.y >= p[1] { return; }
    let i = id.y * p[0] + id.x;
    var w = coverage[i];
    if p[3] != 0u {
        let s = brush_weights[i];
        w = w + s - w * s;
        if p[4] != 0u { w = 1.0 - w; }
        w *= bitcast<f32>(p[5]);
    }
    let a = input[i];
    let b = a.rgb * bitcast<f32>(p[2]);
    output[i] = vec4<f32>(a.rgb * (1.0 - w) + b * w, a.a);
}

fn code(v: f32) -> f32 {
    return f32(lut[min(u32(clamp(v, 0.0, 1.0) * 4096.0 + 0.5), 4096u)]) / 255.0;
}

@compute @workgroup_size(16, 16)
fn present(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= p[0] || id.y >= p[1] { return; }
    let rgb = input[id.y * p[0] + id.x].rgb;
    let r = (1.660491 * rgb.r - 0.5876411 * rgb.g) - 0.0728499 * rgb.b;
    let g = (-0.1245505 * rgb.r + 1.1328999 * rgb.g) - 0.0083494 * rgb.b;
    let b = (-0.0181508 * rgb.r - 0.1005789 * rgb.g) + 1.1187297 * rgb.b;
    textureStore(display, vec2<i32>(id.xy), vec4<f32>(code(r), code(g), code(b), 1.0));
}

@compute @workgroup_size(16, 16)
fn overlay(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= p[0] || id.y >= p[1] { return; }
    let alpha = floor(brush_weights[id.y * p[0] + id.x] * 154.0 + 0.5);
    textureStore(display, vec2<i32>(id.xy), vec4<f32>(239.0, 72.0, 101.0, alpha) / 255.0);
}
