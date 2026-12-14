const M1: [[f64; 3]; 3] = [
    [0.8189330101, 0.3618667424, -0.1288597137],
    [0.0329845436, 0.9293118715, 0.0361456387],
    [0.0482003018, 0.2643662691, 0.6338517070],
];
const M2: [[f64; 3]; 3] = [
    [0.2104542553, 0.7936177850, -0.0040720468],
    [1.9779984951, -2.4285922050, 0.4505937099],
    [0.0259040371, 0.7827717662, -0.8086757660],
];
type Mat = [[f64; 3]; 3];
fn inverse(m: Mat) -> Mat {
    let d = m[0][0]*(m[1][1]*m[2][2]-m[1][2]*m[2][1])
        -m[0][1]*(m[1][0]*m[2][2]-m[1][2]*m[2][0])
        +m[0][2]*(m[1][0]*m[2][1]-m[1][1]*m[2][0]);
    let cof = [
        [m[1][1]*m[2][2]-m[1][2]*m[2][1], m[0][2]*m[2][1]-m[0][1]*m[2][2], m[0][1]*m[1][2]-m[0][2]*m[1][1]],
        [m[1][2]*m[2][0]-m[1][0]*m[2][2], m[0][0]*m[2][2]-m[0][2]*m[2][0], m[0][2]*m[1][0]-m[0][0]*m[1][2]],
        [m[1][0]*m[2][1]-m[1][1]*m[2][0], m[0][1]*m[2][0]-m[0][0]*m[2][1], m[0][0]*m[1][1]-m[0][1]*m[1][0]],
    ];
    cof.map(|r| r.map(|x| x / d))
}
fn mul(a: Mat, b: Mat) -> Mat {
    std::array::from_fn(|i| std::array::from_fn(|j| (0..3).map(|k| a[i][k]*b[k][j]).sum()))
}
fn srgb_matrix() -> Mat {
    // Same rounded xy primaries and D65 white used by chromascope.color.rgb_to_xyz_matrix.
    let p = [[0.64/0.33, 0.30/0.60, 0.15/0.06], [1.0,1.0,1.0],
        [(1.0-0.64-0.33)/0.33, (1.0-0.30-0.60)/0.60, (1.0-0.15-0.06)/0.06]];
    let scale = [0.95047, 1.0, 1.08883];
    let s: [f64; 3] = std::array::from_fn(|i| (0..3).map(|j| inverse(p)[i][j]*scale[j]).sum());
    std::array::from_fn(|i| std::array::from_fn(|j| p[i][j]*s[j]))
}
fn dot(m: Mat, x: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| m[i][0]*x[0]+m[i][1]*x[1]+m[i][2]*x[2])
}
fn decode(v: f64) -> f64 {
    if v <= 0.04045 { v/12.92 } else { ((v+0.055)/1.055).powf(2.4) }
}
fn encode(v: f64) -> f64 {
    if v <= 0.0031308 { v*12.92 } else { 1.055*v.powf(1.0/2.4)-0.055 }
}
fn matrices() -> (Mat, Mat, Mat, Mat) {
    let rgb_to_xyz = srgb_matrix();
    let xyz_to_rgb = inverse(rgb_to_xyz);
    (mul(M1, rgb_to_xyz), M2, inverse(M2), mul(xyz_to_rgb, inverse(M1)))
}

pub fn trilinear(rgb: [f32; 3], lut: &[[[[f32; 3]; 17]; 17]; 17]) -> [f32; 3] {
    let q = rgb.map(|x| (x as f64).clamp(0.0, 1.0) * 16.0);
    let i = q.map(|x| (x.floor() as usize).min(15));
    let t = std::array::from_fn::<_,3,_>(|c| q[c] - i[c] as f64);
    let mut o = [0.0f64;3];
    for r in 0..2 { for g in 0..2 { for b in 0..2 {
        let w = (if r==0 {1.0-t[0]} else {t[0]}) * (if g==0 {1.0-t[1]} else {t[1]}) * (if b==0 {1.0-t[2]} else {t[2]});
        for c in 0..3 { o[c] += lut[i[0]+r][i[1]+g][i[2]+b][c] as f64 * w; }
    }}}
    o.map(|x| x.clamp(0.0,1.0) as f32)
}
pub fn apply(rgb: [f32; 3], graded: [f32; 3], strength: f32, colour_only: bool) -> [f32; 3] {
    if strength <= 0.0 { return rgb; }
    let (lin_to_lms, lms_to_ok, ok_to_lms, lms_to_lin) = matrices();
    let to_ok = |p: [f32;3]| -> [f64;3] {
        let lin = p.map(|v| decode((v as f64).clamp(0.0,1.0)));
        let lms = dot(lin_to_lms, lin).map(f64::cbrt);
        dot(lms_to_ok, lms)
    };
    let a = to_ok(rgb); let mut b = to_ok(graded);
    if colour_only { b[0] = a[0]; }
    let w = (strength as f64).clamp(0.0,1.0);
    let mut lab = std::array::from_fn(|i| a[i]*(1.0-w)+b[i]*w);
    if colour_only { lab[0] = a[0]; }
    let to_linear = |v: [f64;3]| dot(lms_to_lin, dot(ok_to_lms, v).map(|x| x*x*x));
    let inside = |lin: [f64;3]| lin.iter().all(|x| *x >= -1e-7 && *x <= 1.0+1e-7);
    let mut lin = to_linear(lab);
    if !inside(lin) {
        let (mut lo, mut hi) = (0.0,1.0);
        for _ in 0..16 {
            let mid = (lo+hi)*0.5;
            let mut trial = lab; trial[1] *= mid; trial[2] *= mid;
            if inside(to_linear(trial)) { lo=mid; } else { hi=mid; }
        }
        lab[1] *= lo; lab[2] *= lo; lin=to_linear(lab);
    }
    lin.map(|x| encode(x.clamp(0.0,1.0)) as f32)
}
