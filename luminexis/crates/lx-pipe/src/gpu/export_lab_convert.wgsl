struct ExportLabParams {
    image: vec4<u32>, // columns, rows, physical row stride, first row
    mode: vec4<u32>, // 0: RGB round trip, 1: Lab to RGB, 2: RGB to Lab
    to_xyz: array<vec4<f32>, 3>,
    to_rgb: array<vec4<f32>, 3>,
}

@group(0) @binding(0) var<storage, read_write> pixels: array<vec4<f32>>;
@group(0) @binding(1) var<storage, read> params: ExportLabParams;

@compute @workgroup_size(16, 16)
fn convert_export_lab(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= params.image.x || id.y >= params.image.y { return; }
    let i = (id.y + params.image.w) * params.image.z + id.x;
    let v = pixels[i];
    switch params.mode.x {
        case 0u: {
            pixels[i] = reference_lab_to_rgb(reference_rgb_to_lab(v, params.to_xyz), params.to_rgb);
        }
        case 1u: { pixels[i] = reference_lab_to_rgb(v, params.to_rgb); }
        default: { pixels[i] = reference_rgb_to_lab(v, params.to_xyz); }
    }
}
