use lx_op_bilat::{process, Mode, Params};
use std::{fs, path::Path};

fn floats(path: &Path) -> Vec<f32> {
    let bytes = fs::read(path).unwrap();
    assert_eq!(bytes.len() % 4, 0);
    bytes
        .chunks_exact(4)
        .map(|b| f32::from_le_bytes(b.try_into().unwrap()))
        .collect()
}

#[test]
fn shipped_pixels_bit_exact() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/oracle");
    let cases = fs::read_to_string(root.join("cases.txt"))
        .expect("run cref/build.py, cref/capture.py and cref/photo.py first");
    let mut failures = Vec::new();
    let mut count = 0;
    for line in cases.lines() {
        let mut words = line.split_whitespace();
        let name = words.next().unwrap();
        let w = words.next().unwrap().parse().unwrap();
        let h = words.next().unwrap().parse().unwrap();
        let mode = match words.next().unwrap() {
            "0" => Mode::Bilateral,
            "1" => Mode::LocalLaplacian,
            _ => panic!("unknown mode"),
        };
        let args: Vec<f32> = words.map(|v| v.parse().unwrap()).collect();
        let p = Params {
            mode,
            sigma_r: args[0],
            sigma_s: args[1],
            detail: args[2],
            midtone: args[3],
        };
        let input = floats(&root.join(format!("{name}.in.f32")));
        let want = floats(&root.join(format!("{name}.out.f32")));
        let mut got = vec![-123.0; input.len()];
        process(&input, &mut got, w, h, &p, args[4], args[5]);
        assert_eq!(got.len(), want.len());
        let mut mismatches = 0;
        let mut first = None;
        for (i, (&g, &r)) in got.iter().zip(&want).enumerate() {
            if g.to_bits() != r.to_bits() {
                mismatches += 1;
                first.get_or_insert((i, g.to_bits(), r.to_bits()));
            }
        }
        if mismatches > 0 {
            failures.push(format!(
                "{name}: {mismatches}/{} differing lanes, first {first:x?}",
                got.len()
            ));
        }
        count += 1;
    }
    assert_eq!(count, 34);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

