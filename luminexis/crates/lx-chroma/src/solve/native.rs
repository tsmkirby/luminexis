//! Display prediction using lx-grade v1's float32 operator and lx-app's
//! CPU display transform. Keep the read-only grader as the parity oracle.
use super::{Crossovers, Grade, MAX_OFFSET, Sample};
use crate::colour::srgb_encode;
use crate::wheel_to_oklab;
use std::sync::LazyLock;

const TO_LMS: [[f32; 3]; 3] = [
    [0.6167389255, 0.3601543979, 0.0230383550],
    [0.2651619013, 0.6358482354, 0.0990090098],
    [0.1001588437, 0.2040016768, 0.6961754436],
];
const TO_LAB: [[f32; 3]; 3] = [
    [0.2104542553, 0.7936177850, -0.0040720468],
    [1.9779984951, -2.4285922050, 0.4505937099],
    [0.0259040371, 0.7827717662, -0.8086757660],
];
const FROM_LAB: [[f32; 3]; 3] = [
    [0.9999999985, 0.3963377922, 0.2158037581],
    [1.0000000089, -0.1055613423, -0.0638541748],
    [1.0000000547, -0.0894841821, -1.2914855379],
];
const TO_REC: [[f32; 3]; 3] = [
    [2.1399652277, -1.2462539288, 0.1064230138],
    [-0.8848439323, 2.1632007850, -0.2783652035],
    [-0.0485894715, -0.4545883337, 1.5026783433],
];
const LMS_TO_SRGB: [[f32; 3]; 3] = [
    [4.0765379653, -3.3070961345, 0.2308224557],
    [-1.2686058017, 2.6097474109, -0.3411636310],
    [-0.0041975494, -0.7035684926, 1.7072056662],
];
const REC_TO_SRGB: [[f32; 3]; 3] = [
    [1.660_491, -0.587_641_1, -0.072_849_9],
    [-0.124_550_5, 1.132_899_9, -0.008_349_4],
    [-0.018_150_8, -0.100_578_9, 1.118_729_7],
];

fn transform(m: [[f32; 3]; 3], v: [f32; 3]) -> [f32; 3] {
    m.map(|r| r[0] * v[0] + r[1] * v[1] + r[2] * v[2])
}

pub(super) fn cube_root(x: f32) -> f32 {
    // The Newton correction in lx-grade is defined for normal cube roots.
    if x == 0. || x.abs() < 1e-30 {
        return x.cbrt();
    }
    let r = x.abs().powf(1. / 3.).copysign(x);
    let square = r * r;
    let error = (-r).mul_add(r, square);
    let residual = (-square).mul_add(r, x) + error * r;
    r + residual / (3. * square)
}

pub(super) fn to_lab(rgb: [f32; 3]) -> [f32; 3] {
    transform(TO_LAB, transform(TO_LMS, rgb).map(cube_root))
}

fn lab_lms(lab: [f32; 3]) -> [f32; 3] {
    transform(FROM_LAB, lab).map(|x| x * x * x)
}

fn compress(lab: [f32; 3]) -> [f32; 3] {
    let [l, a, b] = lab;
    let ray = |s| [l, a * s, b * s];
    let in_gamut = |s| {
        transform(LMS_TO_SRGB, lab_lms(ray(s)))
            .into_iter()
            .all(|x| (0. ..=1.).contains(&x))
    };
    if in_gamut(1.1111111) {
        return lab;
    }
    let (mut low, mut high) = (0., 1.1111111);
    for _ in 0..20 {
        let mid = (low + high) * 0.5;
        if in_gamut(mid) {
            low = mid;
        } else {
            high = mid;
        }
    }
    let knee = 0.9 * low;
    let span = 0.1 * low;
    let excess = 1. - knee;
    ray(knee + span * excess / (span + excess))
}

pub(super) struct DisplayGrade {
    crossovers: Crossovers,
    offsets: [[f32; 2]; 3],
}

impl DisplayGrade {
    pub(super) fn new(grade: Grade) -> Self {
        let offsets = grade.offsets.map(|[x, y]| {
            let hue = y.atan2(x).to_degrees().rem_euclid(360.) as f32;
            let radius = (x.hypot(y) / MAX_OFFSET).min(1.) as f32 * 0.035;
            let (sin, cos) = f64::from(hue).to_radians().sin_cos();
            [radius * cos as f32, radius * sin as f32]
        });
        Self {
            crossovers: Crossovers::new(grade.blending, grade.balance),
            offsets,
        }
    }

    pub(super) fn linear(&self, sample: Sample) -> [f32; 3] {
        let mut lab = sample.lab;
        let w = self.crossovers.at(sample.tone);
        let offset = |i: usize, c: usize| {
            if c == 2 {
                sample.luminance[i]
            } else {
                self.offsets[i][c]
            }
        };
        let [x, y, dl] = std::array::from_fn(|c| {
            w[0] * offset(0, c) + w[1] * offset(1, c) + w[2] * offset(2, c)
        });
        if sample.fade == 0. || [x, y, dl] == [0.; 3] {
            let rgb = sample
                .rgb
                .unwrap_or_else(|| transform(TO_REC, lab_lms(lab)));
            return transform(REC_TO_SRGB, rgb);
        }
        let fade = sample.fade as f32;
        lab[0] = (lab[0] + dl * fade).clamp(0., 1.);
        if x != 0. || y != 0. {
            let x = sample.native_wheel[0] + x * fade;
            let y = sample.native_wheel[1] + y * fade;
            let chroma = x.hypot(y);
            let theta = wheel_to_oklab(f64::from(y.atan2(x).to_degrees())).to_radians();
            lab[1] = chroma * theta.cos() as f32;
            lab[2] = chroma * theta.sin() as f32;
        }
        let compressed = compress(lab);
        lab[1] += (compressed[1] - lab[1]) * fade;
        lab[2] += (compressed[2] - lab[2]) * fade;
        transform(REC_TO_SRGB, transform(TO_REC, lab_lms(lab)))
    }

    pub(super) fn rgb(&self, sample: Sample) -> [u8; 3] {
        static LUT: LazyLock<[u8; 4097]> = LazyLock::new(|| {
            std::array::from_fn(|i| (srgb_encode(i as f32 / 4096.) * 255. + 0.5) as u8)
        });
        self.linear(sample)
            .map(|v| LUT[(v.clamp(0., 1.) * 4096. + 0.5) as usize])
    }
}
