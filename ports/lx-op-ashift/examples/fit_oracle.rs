//! Compare with tools/p623_ashift_oracle.py --fit-only output.
use lx_op_ashift::{detect, select, Data, Fit, Line};
fn fixture(name: &str) -> Vec<Line> {
    if matches!(name, "guided" | "insufficient") {
        return [
            [36., 33., 26., 122.],
            [144., 26., 166., 120.],
            [36., 33., 144., 26.],
            [26., 122., 166., 120.],
        ]
        .into_iter()
        .take(if name == "guided" { 4 } else { 1 })
        .enumerate()
        .map(|(i, [a, b, c, d])| Line::guide([a, b], [c, d], i < 2).unwrap())
        .collect();
    }
    let mut gray = vec![];
    for y in 0..144i32 {
        for x in 0..192i32 {
            let col = (x + y * (x - 96) / 1024) / 22;
            let row = (y - x / 14) / 19;
            let mut v: f32 = match name {
                "blank" => 0.25,
                "horizon" => {
                    if (y - x / 9) % 23 < 11 {
                        0.125
                    } else {
                        0.875
                    }
                }
                "ambiguous" if x > 37 && x < 151 && y > 26 && y < 109 => {
                    if (x + y * 2) % 19 < 8 {
                        0.1875
                    } else {
                        0.8125
                    }
                }
                _ => {
                    if (col + row) % 2 == 0 {
                        0.125
                    } else {
                        0.875
                    }
                }
            };
            if name == "architecture" {
                v = v.powf(0.45);
            }
            gray.push((0.3 * v + (0.59 * v + 0.11 * v)) as f64 * 256.);
        }
    }
    let mut lines = detect(&gray, 192, 144);
    select(&mut lines, 192, 144);
    lines
}
fn main() {
    let path = std::path::PathBuf::from(std::env::args_os().nth(1).unwrap());
    let data = Data {
        rotation: 0.,
        lens_shift_v: 0.,
        lens_shift_h: 0.,
        shear: 0.,
        focal_length: 28.,
        orthocorrection: 0.,
        aspect: 1.,
        crop: [0., 1., 0., 1.],
    };
    let mut failed = false;
    for name in [
        "guided",
        "insufficient",
        "blank",
        "horizon",
        "architecture",
        "ambiguous",
    ] {
        let bytes = std::fs::read(path.join(format!("fit-{name}.1.out"))).unwrap();
        let words: Vec<_> = bytes
            .chunks_exact(4)
            .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
            .collect();
        let f = |i: usize| f32::from_bits(words[i]);
        let count = words[1] as usize;
        let lines = fixture(name);
        let mut oracle = vec![];
        let mut different = 0;
        let mut selected = 0;
        for i in 0..count {
            let j = 6 + i * 13;
            let ty = words[j + 9];
            let mut l = Line::guide([f(j), f(j + 1)], [f(j + 3), f(j + 4)], ty & 2 != 0).unwrap();
            l.width = f(j + 7);
            l.weight = f(j + 8);
            l.selected = ty & 4 != 0;
            l.relevant = ty & 1 != 0;
            if let Some(other) = lines.get(i) {
                if other.start.map(f32::to_bits) != l.start.map(f32::to_bits)
                    || other.length.to_bits() != words[j + 6]
                    || other.coefficients.map(f32::to_bits)
                        != [words[j + 10], words[j + 11], words[j + 12]]
                    || other.end.map(f32::to_bits) != l.end.map(f32::to_bits)
                    || other.width != l.width
                    || other.weight != l.weight
                {
                    println!("{i} {other:?} vs {l:?}");
                    different += 1;
                }
                if other.selected != l.selected
                    || other.relevant != l.relevant
                    || (l.relevant && other.vertical != l.vertical)
                {
                    selected += 1;
                }
            }
            oracle.push(l);
        }
        println!("{name} {}/{} lines, {different} numerically different, {selected} classification/selection differences",lines.len(),count);
        failed |= lines.len() != count || selected > 0 || different > 0;
        for (idx, mode) in [
            Fit::Level,
            Fit::Verticals,
            Fit::Horizontals,
            Fit::Both,
            Fit::BothShear,
        ]
        .into_iter()
        .enumerate()
        {
            let j = 6 + count * 13 + idx * 6;
            let expected = (words[j + 1] != 0).then(|| [f(j + 2), f(j + 3), f(j + 4), f(j + 5)]);
            for (label, input) in [("captured", &oracle), ("native", &lines)] {
                let result = data
                    .fit(192, 144, input, mode)
                    .map(|d| [d.rotation, d.lens_shift_v, d.lens_shift_h, d.shear]);
                if result.map(|a| a.map(f32::to_bits)) != expected.map(|a| a.map(f32::to_bits)) {
                    println!("{mode:?} {label} {result:?} expected {expected:?}");
                    failed |= match (result, expected) {
                        (Some(a), Some(b)) => {
                            a.into_iter().zip(b).any(|(x, y)| (x - y).abs() > 1e-5)
                        }
                        _ => true,
                    };
                }
            }
        }
    }
    assert!(!failed);
}
