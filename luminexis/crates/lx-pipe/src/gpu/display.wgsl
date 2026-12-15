// Display twin of display_ref.rs: linear Rec.2020 -> sRGB u8 with the same 4096-step LUT.
// Matrix coefficients are uploaded so the f32 bits match the CPU literals.
// Output is little-endian RGBA8, alpha 255.

struct DispParams {
    width: u32,
    height: u32,
    m: array<f32, 9>,
    stride: u32,
}

@group(0) @binding(0) var<storage, read> src: array<vec4<f32>>;
@group(0) @binding(1) var<storage, read_write> dst: array<u32>;
@group(0) @binding(2) var<storage, read> lut: array<u32>;
@group(0) @binding(3) var<storage, read> params: DispParams;

fn code_of(l: f32) -> u32 {
    let x = clamp(l, 0.0, 1.0);
    let i = min(u32(x * 4096.0 + 0.5), 4096u);
    return lut[i];
}

@compute @workgroup_size(16, 16, 1)
fn cs(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= params.width || gid.y >= params.height) {
        return;
    }
    let i = gid.y * params.stride + gid.x;
    let o = gid.y * params.width + gid.x;
    let p = src[i];
    let m = params.m;
    let r = (m[0] * p.x + m[1] * p.y) + m[2] * p.z;
    let g = (m[3] * p.x + m[4] * p.y) + m[5] * p.z;
    let b = (m[6] * p.x + m[7] * p.y) + m[8] * p.z;
    dst[o] = code_of(r) | (code_of(g) << 8u) | (code_of(b) << 16u) | (255u << 24u);
}
