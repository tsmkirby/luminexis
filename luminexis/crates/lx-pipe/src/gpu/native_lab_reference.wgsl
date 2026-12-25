// Reference colour math shared by native history and export finalscale.
fn reference_lightness(x: f32) -> f32 {
    let epsilon = bitcast<f32>(0x3c111aa7u);
    let kappa = bitcast<f32>(0x4461d2f7u);
    if x > epsilon { return cbrt_ucrt(x); }
    return hmul(hadd(hmul(kappa, x), 16.0), 1.0 / 116.0);
}

fn reference_transform(v: vec3<f32>, row: vec4<f32>) -> f32 {
    return hadd(hadd(hmul(row.x, v.x), hmul(row.y, v.y)), hmul(row.z, v.z));
}

fn reference_matrix(v: vec3<f32>, rows: array<vec4<f32>, 3>) -> vec3<f32> {
    return vec3<f32>(
        reference_transform(v, rows[0]),
        reference_transform(v, rows[1]),
        reference_transform(v, rows[2]),
    );
}

fn reference_inverse(x: f32) -> f32 {
    if x > 6.0 / 29.0 { return hmul(hmul(x, x), x); }
    // Match the reference colorout reciprocal of float-rounded kappa.
    return hmul(hadd(hmul(116.0, x), -16.0), bitcast<f32>(0x3a911aa6u));
}

fn reference_rgb_to_lab(v: vec4<f32>, rows: array<vec4<f32>, 3>) -> vec4<f32> {
    let xyz = reference_matrix(v.xyz, rows);
    let fx = reference_lightness(hmul(xyz.x, bitcast<f32>(0x3f84c0a6u)));
    let fy = reference_lightness(xyz.y);
    let fz = reference_lightness(hmul(xyz.z, bitcast<f32>(0x3f9b2b9bu)));
    return vec4<f32>(hsub(hmul(116.0, fy), 16.0), hmul(500.0, hsub(fx, fy)),
        hmul(-200.0, hsub(fz, fy)), 0.0);
}

fn reference_lab_to_rgb(v: vec4<f32>, rows: array<vec4<f32>, 3>) -> vec4<f32> {
    let fy = hmul(hadd(v.x, 16.0), 1.0 / 116.0);
    let fx = hadd(hmul(v.y, 1.0 / 500.0), fy);
    let fz = hadd(hmul(v.z, -1.0 / 200.0), fy);
    let xyz = vec3<f32>(hmul(0.9642, reference_inverse(fx)), reference_inverse(fy),
        hmul(0.8249, reference_inverse(fz)));
    return vec4<f32>(reference_matrix(xyz, rows), v.w);
}
