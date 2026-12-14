pub type Rgb = [f32; 3];
pub const M: [[f32; 3]; 3] = [
    // ChromaScope derives this matrix from its rounded sRGB xy primaries and D65 white.
    [0.4124565, 0.3575761, 0.1804375],
    [0.2126728, 0.7151521, 0.0721750],
    [0.0193339, 0.1191920, 0.9503041],
];
const M1: [[f32; 3]; 3] = [
    [0.8189330101, 0.3618667424, -0.1288597137],
    [0.0329845436, 0.9293118715, 0.0361456387],
    [0.0482003018, 0.2643662691, 0.6338517070],
];
const M2: [[f32; 3]; 3] = [
    [0.2104542553, 0.7936177850, -0.0040720468],
    [1.9779984951, -2.4285922050, 0.4505937099],
    [0.0259040371, 0.7827717662, -0.8086757660],
];
fn dot(m: [[f32; 3]; 3], v: Rgb) -> Rgb {
    [0, 1, 2].map(|i| (m[i][0] * v[0] + m[i][1] * v[1]) + m[i][2] * v[2])
}
pub fn srgb_decode(v: Rgb) -> Rgb {
    v.map(|x| {
        let a = x.abs();
        x.signum()
            * if a <= 0.04045 {
                a / 12.92
            } else {
                ((a + 0.055) / 1.055).powf(2.4)
            }
    })
}
pub fn srgb_encode(v: Rgb) -> Rgb {
    v.map(|x| {
        let a = x.abs();
        x.signum()
            * if a <= 0.0031308 {
                a * 12.92
            } else {
                1.055 * a.powf(1.0 / 2.4) - 0.055
            }
    })
}
pub fn linear_to_xyz(v: Rgb) -> Rgb {
    // Derive the same matrix from rounded primaries and D65 as ChromaScope.
    let p = [[0.64/0.33, 0.30/0.60, 0.15/0.06], [1.0,1.0,1.0],
        [(1.0-0.64-0.33)/0.33, (1.0-0.30-0.60)/0.60, (1.0-0.15-0.06)/0.06]];
    let det = p[0][0]*(p[1][1]*p[2][2]-p[1][2]*p[2][1]) - p[0][1]*(p[1][0]*p[2][2]-p[1][2]*p[2][0]) + p[0][2]*(p[1][0]*p[2][1]-p[1][1]*p[2][0]);
    let inv = [
        [(p[1][1]*p[2][2]-p[1][2]*p[2][1])/det, (p[0][2]*p[2][1]-p[0][1]*p[2][2])/det, (p[0][1]*p[1][2]-p[0][2]*p[1][1])/det],
        [(p[1][2]*p[2][0]-p[1][0]*p[2][2])/det, (p[0][0]*p[2][2]-p[0][2]*p[2][0])/det, (p[0][2]*p[1][0]-p[0][0]*p[1][2])/det],
        [(p[1][0]*p[2][1]-p[1][1]*p[2][0])/det, (p[0][1]*p[2][0]-p[0][0]*p[2][1])/det, (p[0][0]*p[1][1]-p[0][1]*p[1][0])/det],
    ];
    let white = [0.95047f64, 1.0, 1.08883];
    let scale: [f64;3] = std::array::from_fn(|i| (0..3).map(|j| inv[i][j]*white[j]).sum());
    let mat: [[f32;3];3] = std::array::from_fn(|i| std::array::from_fn(|j| (p[i][j]*scale[j]) as f32));
    dot(mat, v)
}
pub fn xyz_to_oklab(x: Rgb) -> Rgb {
    let l = dot(M1, x).map(f32::cbrt);
    dot(M2, l)
}
pub fn srgb_to_oklab(v: Rgb) -> Rgb {
    xyz_to_oklab(linear_to_xyz(srgb_decode(v)))
}
pub fn oklab_to_xyz(v: Rgb) -> Rgb {
    // inverse M2 and M1, numerically fixed matrices matching the published transform.
    let l = v[0] + 0.3963377774 * v[1] + 0.2158037573 * v[2];
    let m = v[0] - 0.1055613458 * v[1] - 0.0638541728 * v[2];
    let s = v[0] - 0.0894841775 * v[1] - 1.2914855480 * v[2];
    let l = l * l * l;
    let m = m * m * m;
    let s = s * s * s;
    [
        1.2270138511 * l - 0.5577999807 * m + 0.2812561490 * s,
        -0.0405801784 * l + 1.1122568696 * m - 0.0716766787 * s,
        -0.0763812845 * l - 0.4214819784 * m + 1.5861632204 * s,
    ]
}
pub fn lab_to_lch(v: Rgb) -> Rgb {
    let c = v[1].hypot(v[2]);
    let h = v[2].atan2(v[1]).to_degrees().rem_euclid(360.0);
    [v[0], c, h]
}
