//! ChromaScope's D65 XYZ, OKLab and CIE 1976 Lab transforms.

use std::sync::LazyLock;

pub type Triple = [f32; 3];
type Matrix = [[f64; 3]; 3];

pub const D65: [f64; 3] = [0.95047, 1.0, 1.08883];
pub const CIE_E: f64 = 216.0 / 24389.0;
pub const CIE_K: f64 = 24389.0 / 27.0;

const OK_M1: Matrix = [
    [0.8189330101, 0.3618667424, -0.1288597137],
    [0.0329845436, 0.9293118715, 0.0361456387],
    [0.0482003018, 0.2643662691, 0.6338517070],
];
const OK_M2: Matrix = [
    [0.2104542553, 0.7936177850, -0.0040720468],
    [1.9779984951, -2.4285922050, 0.4505937099],
    [0.0259040371, 0.7827717662, -0.8086757660],
];

static OK_M1_INV: LazyLock<Matrix> = LazyLock::new(|| inverse(OK_M1));
static OK_M2_INV: LazyLock<Matrix> = LazyLock::new(|| inverse(OK_M2));
static SRGB_TO_XYZ: LazyLock<Matrix> =
    LazyLock::new(|| rgb_to_xyz_matrix([[0.64, 0.33], [0.30, 0.60], [0.15, 0.06]], D65));
static XYZ_TO_SRGB: LazyLock<Matrix> = LazyLock::new(|| inverse(*SRGB_TO_XYZ));
// BT.2020 primaries, normalized to the oracle's rounded D65 XYZ.
static REC2020_TO_XYZ: LazyLock<Matrix> =
    LazyLock::new(|| rgb_to_xyz_matrix([[0.708, 0.292], [0.170, 0.797], [0.131, 0.046]], D65));
static XYZ_TO_REC2020: LazyLock<Matrix> = LazyLock::new(|| inverse(*REC2020_TO_XYZ));

fn inverse(m: Matrix) -> Matrix {
    let adj: Matrix = std::array::from_fn(|r| {
        std::array::from_fn(|c| {
            m[(c + 1) % 3][(r + 1) % 3] * m[(c + 2) % 3][(r + 2) % 3]
                - m[(c + 1) % 3][(r + 2) % 3] * m[(c + 2) % 3][(r + 1) % 3]
        })
    });
    let det = m[0][0] * adj[0][0] + m[0][1] * adj[1][0] + m[0][2] * adj[2][0];
    adj.map(|row| row.map(|v| v / det))
}

fn dot64(m: &Matrix, v: [f64; 3]) -> [f64; 3] {
    m.map(|[a, b, c]| a * v[0] + b * v[1] + c * v[2])
}

fn dot32(m: &Matrix, v: Triple) -> Triple {
    m.map(|row| {
        let [a, b, c] = row.map(|x| x as f32);
        // Accumulate in channel order, with the fused adds of the float32 BLAS path.
        c.mul_add(v[2], b.mul_add(v[1], a * v[0]))
    })
}

fn dot32_vector(m: &Matrix, v: Triple) -> Triple {
    // The oracle's vector-matrix path rounds the products before summing.
    m.map(|row| {
        let [a, b, c] = row.map(|x| x as f32);
        a * v[0] + b * v[1] + c * v[2]
    })
}

pub fn rgb_to_xyz_matrix(primaries: [[f64; 2]; 3], white: [f64; 3]) -> [[f64; 3]; 3] {
    let p = [
        primaries.map(|[x, y]| x / y),
        [1.0; 3],
        primaries.map(|[x, y]| (1.0 - x - y) / y),
    ];
    let scale = dot64(&inverse(p), white);
    p.map(|[a, b, c]| [a * scale[0], b * scale[1], c * scale[2]])
}

pub fn srgb_decode(v: f32) -> f32 {
    let a = v.abs();
    let linear = if a <= 0.04045 {
        a / 12.92
    } else {
        ((a + 0.055) / 1.055).powf(2.4)
    };
    linear.copysign(v)
}

pub fn srgb_encode(v: f32) -> f32 {
    let a = v.abs();
    let encoded = if a <= 0.0031308 {
        a * 12.92
    } else {
        1.055 * a.powf((1.0_f64 / 2.4) as f32) - 0.055
    };
    encoded.copysign(v)
}

pub fn linear_srgb_to_xyz(rgb: Triple) -> Triple {
    dot32(&SRGB_TO_XYZ, rgb)
}

pub(crate) fn wheel_srgb_to_oklab(rgb: Triple) -> Triple {
    let linear = rgb.map(|v| f64::from(srgb_decode(v)));
    let xyz = dot64(&SRGB_TO_XYZ, linear).map(|v| v as f32);
    xyz_to_oklab(xyz)
}

pub(crate) fn anchor_srgb_to_oklab(rgb: Triple) -> Triple {
    let xyz = dot32_vector(&SRGB_TO_XYZ, rgb.map(srgb_decode));
    let lms = dot32_vector(&OK_M1, xyz).map(f32::cbrt);
    dot32_vector(&OK_M2, lms)
}

pub fn xyz_to_linear_srgb(xyz: Triple) -> Triple {
    dot32(&XYZ_TO_SRGB, xyz)
}

pub(crate) fn xyz_to_linear_srgb_f64(xyz: Triple) -> [f64; 3] {
    dot64(&XYZ_TO_SRGB, xyz.map(f64::from))
}

pub fn linear_rec2020_to_xyz(rgb: Triple) -> Triple {
    dot32(&REC2020_TO_XYZ, rgb)
}

pub fn xyz_to_linear_rec2020(xyz: Triple) -> Triple {
    dot32(&XYZ_TO_REC2020, xyz)
}

pub fn xyz_to_oklab(xyz: Triple) -> Triple {
    let lms = dot32(&OK_M1, xyz).map(f32::cbrt);
    dot32(&OK_M2, lms)
}

pub fn oklab_to_xyz(lab: [f64; 3]) -> Triple {
    let lms = dot64(&OK_M2_INV, lab).map(|v| v.powi(3));
    dot64(&OK_M1_INV, lms).map(|v| v as f32)
}

pub fn linear_rec2020_to_oklab(rgb: Triple) -> Triple {
    xyz_to_oklab(linear_rec2020_to_xyz(rgb))
}

pub fn oklab_to_linear_rec2020(lab: [f64; 3]) -> Triple {
    xyz_to_linear_rec2020(oklab_to_xyz(lab))
}

pub(crate) fn hue_deg(a: f32, b: f32) -> f32 {
    // NumPy rounds pi to float32 before dividing, and then multiplies in float32.
    (b.atan2(a) * (180.0_f32 / std::f32::consts::PI)).rem_euclid(360.0)
}

pub(crate) fn chroma(a: f32, b: f32) -> f32 {
    let (a, b) = (f64::from(a), f64::from(b));
    // The wider intermediate covers the whole float32 range, including subnormals.
    (a * a + b * b).sqrt() as f32
}

pub fn lab_to_lch([l, a, b]: Triple) -> Triple {
    let h = hue_deg(a, b);
    [l, chroma(a, b), if h >= 360.0 { h - 360.0 } else { h }]
}

fn lab_f(t: f32) -> f32 {
    if t > CIE_E as f32 {
        t.cbrt()
    } else {
        (CIE_K as f32 * t + 16.0) / 116.0
    }
}

pub fn xyz_to_cielab(xyz: Triple, white: [f64; 3]) -> Triple {
    let [x, y, z] = std::array::from_fn(|i| lab_f(xyz[i] / white[i] as f32));
    [116.0 * y - 16.0, 500.0 * (x - y), 200.0 * (y - z)]
}

pub fn y_to_lstar(y: f32) -> f32 {
    if y > CIE_E as f32 {
        116.0 * y.cbrt() - 16.0
    } else {
        CIE_K as f32 * y
    }
}

pub fn circular_mean_deg(samples: impl IntoIterator<Item = (f64, f64)>) -> (Option<f64>, f64) {
    let (mut s, mut c, mut total) = (0.0, 0.0, 0.0);
    for (hue, weight) in samples {
        let (sin, cos) = hue.to_radians().sin_cos();
        s += weight * sin;
        c += weight * cos;
        total += weight;
    }
    if total <= 0.0 {
        (None, 0.0)
    } else {
        let (s, c) = (s / total, c / total);
        (Some(s.atan2(c).to_degrees().rem_euclid(360.0)), s.hypot(c))
    }
}
