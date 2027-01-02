// The snapshot is private. Never modify the cached global image.
@group(0) @binding(0) var<storage, read_write> pixels: array<vec4<f32>>;
@group(0) @binding(1) var<storage, read> coverage: array<f32>;
@group(0) @binding(2) var<storage, read> params: array<u32>;

@compute @workgroup_size(16, 16)
fn cs(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= params[0] || id.y >= params[1] { return; }
    let i = id.y * params[0] + id.x;
    let a = pixels[i];
    let b = a.rgb * bitcast<f32>(params[2]);
    let w = coverage[i];
    pixels[i] = vec4<f32>(a.rgb * (1.0 - w) + b * w, a.a);
}
