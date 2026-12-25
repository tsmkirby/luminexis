@compute @workgroup_size(16, 16)
fn convert_reference(@builtin(global_invocation_id) id: vec3<u32>) {
    let y = p.band.x + id.y;
    if id.x >= p.image.x || id.y >= p.band.y || y >= p.image.y { return; }
    let i = y * p.image.z + id.x;
    let v = src[i];
    if p.image.w == 0u {
        dst[i] = reference_rgb_to_lab(v, p.rows);
    } else if p.image.w == 2u {
        let fy = hmul(hadd(v.x, 16.0), 1.0 / 116.0);
        dst[i] = vec4<f32>(vec3<f32>(reference_inverse(fy)), v.w);
    } else {
        dst[i] = reference_lab_to_rgb(v, p.rows);
    }
}
