@group(0) @binding(0) var<storage, read> plain: array<vec4<f32>>;
@group(0) @binding(1) var<storage, read> model: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read_write> result: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read> params: vec4<u32>;

@compute @workgroup_size(16,16)
fn cs(@builtin(global_invocation_id) pos: vec3<u32>) {
    if pos.x >= params.x || pos.y >= params.y { return; }
    let i = pos.y * params.x + pos.x;
    let s = bitcast<f32>(params.z);
    let c = bitcast<f32>(params.w);
    let p = plain[i];
    let m = model[i].rgb;
    let d = m - p.rgb;
    let y = (s - c) * (0.2627 * d.r + 0.6780 * d.g + 0.0593 * d.b);
    let rgb = p.rgb + (c * d + vec3<f32>(y));
    result[i] = vec4<f32>(select(rgb, m, s == 1.0 && c == 1.0), p.a);
}
