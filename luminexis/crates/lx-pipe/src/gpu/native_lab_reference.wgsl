// Included after native_lab.wgsl for the packed linear history path.
fn reference_lightness(x: f32) -> f32 {
    let epsilon = bitcast<f32>(0x3c111aa7u);
    let kappa = bitcast<f32>(0x4461d2f7u);
    if x > epsilon { return cbrt_ucrt(x); }
    return hmul(hadd(hmul(kappa, x), 16.0), 1.0 / 116.0);
}

fn reference_transform(v: vec3<f32>, row: vec4<f32>) -> f32 {
    return hadd(hadd(hmul(row.x, v.x), hmul(row.y, v.y)), hmul(row.z, v.z));
}

fn reference_matrix(v: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(
        reference_transform(v, p.rows[0]),
        reference_transform(v, p.rows[1]),
        reference_transform(v, p.rows[2]),
    );
}

fn reference_inverse(x: f32) -> f32 {
    if x > 6.0 / 29.0 { return hmul(hmul(x, x), x); }
    // Match the reference colorout reciprocal of float-rounded kappa.
    return hmul(hadd(hmul(116.0, x), -16.0), bitcast<f32>(0x3a911aa6u));
}

@compute @workgroup_size(16, 16)
fn convert_reference(@builtin(global_invocation_id) id: vec3<u32>) {
    let y = p.band.x + id.y;
    if id.x >= p.image.x || id.y >= p.band.y || y >= p.image.y { return; }
    let i = y * p.image.z + id.x;
    let v = src[i];
    if p.image.w == 0u {
        let xyz = reference_matrix(v.xyz);
        let fx = reference_lightness(hmul(xyz.x, bitcast<f32>(0x3f84c0a6u)));
        let fy = reference_lightness(xyz.y);
        let fz = reference_lightness(hmul(xyz.z, bitcast<f32>(0x3f9b2b9bu)));
        dst[i] = vec4<f32>(
            hsub(hmul(116.0, fy), 16.0),
            hmul(500.0, hsub(fx, fy)),
            hmul(-200.0, hsub(fz, fy)),
            0.0,
        );
    } else {
        let fy = hmul(hadd(v.x, 16.0), 1.0 / 116.0);
        if p.image.w == 2u {
            dst[i] = vec4<f32>(vec3<f32>(reference_inverse(fy)), v.w);
            return;
        }
        let fx = hadd(hmul(v.y, 1.0 / 500.0), fy);
        let fz = hadd(hmul(v.z, -1.0 / 200.0), fy);
        let xyz = vec3<f32>(
            hmul(white.x, reference_inverse(fx)),
            reference_inverse(fy),
            hmul(white.z, reference_inverse(fz)),
        );
        dst[i] = vec4<f32>(reference_matrix(xyz), v.w);
    }
}
