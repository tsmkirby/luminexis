// Exposure twin of the CPU port: (x - black) * scale on every lane, alpha included.
// `black` and `scale` are the CPU `black_scale` pair, so the f64 reciprocal stays off the device.

struct ExpParams {
    black: f32,
    scale: f32,
    width: u32,
    height: u32,
    stride: u32,
    pad: u32,
}

@group(0) @binding(0) var<storage, read> src: array<vec4<f32>>;
@group(0) @binding(1) var<storage, read_write> dst: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> params: ExpParams;

@compute @workgroup_size(16, 16, 1)
fn cs(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= params.width || gid.y >= params.height) {
        return;
    }
    let i = gid.y * params.stride + gid.x;
    let p = src[i];
    let black = params.black;
    let scale = params.scale;
    dst[i] = vec4<f32>(
        (p.x - black) * scale,
        (p.y - black) * scale,
        (p.z - black) * scale,
        (p.w - black) * scale,
    );
}
