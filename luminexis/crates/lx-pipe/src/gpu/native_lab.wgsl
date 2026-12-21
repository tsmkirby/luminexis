struct Params {
    image: vec4<u32>,
    band: vec4<u32>,
    rows: array<vec4<f32>, 3>,
}

@group(0) @binding(0) var<storage, read> src: array<vec4<f32>>;
@group(0) @binding(1) var<storage, read_write> dst: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> p: Params;

const white = vec3<f32>(0.9642, 1.0, 0.8249);
const epsilon = 216.0 / 24389.0;
const kappa = 24389.0 / 27.0;

fn transform(v: vec3<f32>) -> vec3<f32> {
    let a = vec3<f32>(p.rows[0].x, p.rows[1].x, p.rows[2].x) * vec3<f32>(v.x);
    let b = vec3<f32>(p.rows[0].y, p.rows[1].y, p.rows[2].y) * vec3<f32>(v.y);
    let c = vec3<f32>(p.rows[0].z, p.rows[1].z, p.rows[2].z) * vec3<f32>(v.z);
    return (a + b) + c;
}

fn lightness(x: f32) -> f32 {
    if x <= epsilon { return (kappa * x + 16.0) * (1.0 / 116.0); }
    let root = pow(x, 1.0 / 3.0);
    return root + (fma(-root * root, root, x) / (3.0 * root * root));
}

fn lab_inverse(x: f32) -> f32 {
    return select((116.0 * x - 16.0) * (1.0 / kappa), x * x * x, x > 6.0 / 29.0);
}

@compute @workgroup_size(16, 16)
fn convert(@builtin(global_invocation_id) id: vec3<u32>) {
    let y = p.band.x + id.y;
    if id.x >= p.image.x || id.y >= p.band.y || y >= p.image.y { return; }
    let i = y * p.image.z + id.x;
    let v = src[i];
    if p.image.w == 0u {
        let xyz = transform(v.xyz) * (vec3<f32>(1.0) / white);
        let f = vec3<f32>(lightness(xyz.x), lightness(xyz.y), lightness(xyz.z));
        dst[i] = vec4<f32>(116.0 * f.y - 16.0, 500.0 * (f.x - f.y), 200.0 * (f.y - f.z), v.w);
    } else {
        let fy = (v.x + 16.0) * (1.0 / 116.0);
        if p.image.w == 2u {
            dst[i] = vec4<f32>(vec3<f32>(lab_inverse(fy)), v.w);
            return;
        }
        let fx = fy + v.y * (1.0 / 500.0);
        let fz = fy - v.z * (1.0 / 200.0);
        let xyz = vec3<f32>(lab_inverse(fx), lab_inverse(fy), lab_inverse(fz)) * white;
        dst[i] = vec4<f32>(transform(xyz), v.w);
    }
}
