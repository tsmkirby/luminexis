//! Replay tools/p623_ashift_oracle.py --corners with LX_THREADS=1 or 8.
use lx_op_ashift::{commit_params, Interpolator, Params, Roi, PARAMS_SIZE};
use std::{fs, path::PathBuf};

fn main() {
    let dir = PathBuf::from(std::env::args_os().nth(1).unwrap());
    let workers = lx_par::threads();
    assert!(matches!(workers, 1 | 8));
    let mut cases = 0;
    let mut worst = [0f32; 4];
    let mut different = [0usize; 4];
    for entry in fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|s| s.to_str()) != Some("in") {
            continue;
        }
        let name = path.file_stem().unwrap().to_str().unwrap();
        let request = fs::read(&path).unwrap();
        let d = commit_params(&Params::from_bytes(&request[..PARAMS_SIZE]).unwrap(), false);
        let (w, h) = if request.get(PARAMS_SIZE + 20) == Some(&1) {
            (63, 81)
        } else {
            (81, 63)
        };
        let full = Roi::new(0, 0, w, h, 1.);
        let warp = d.warp(w, h);
        for (filter, key) in Interpolator::ALL
            .into_iter()
            .zip(["bilinear", "bicubic", "lanczos2", "lanczos3"])
        {
            let bytes = fs::read(dir.join(format!("{name}-{key}.{workers}.out"))).unwrap();
            let (words, tail) = bytes.as_chunks::<4>();
            assert!(tail.is_empty());
            let mut words = words.iter().copied().map(i32::from_le_bytes);
            let enabled = words.next().unwrap() != 0;
            assert_eq!(enabled, warp.is_some() || d.is_neutral(), "{name}");
            for value in [
                d.rotation,
                d.lens_shift_v,
                d.lens_shift_h,
                d.shear,
                d.focal_length,
                d.orthocorrection,
                d.aspect,
            ]
            .into_iter()
            .chain(d.crop)
            {
                assert_eq!(
                    value.to_bits(),
                    words.next().unwrap() as u32,
                    "{name}: committed data"
                );
            }
            let mut roi = || {
                Roi::new(
                    words.next().unwrap(),
                    words.next().unwrap(),
                    words.next().unwrap(),
                    words.next().unwrap(),
                    f32::from_bits(words.next().unwrap() as u32),
                )
            };
            let (output, input, out) = (roi(), roi(), roi());
            assert_eq!(output, warp.map_or(full, |p| p.output()), "{name}");
            assert_eq!(
                input,
                warp.map_or(out, |p| p.modify_roi_in(out, filter)),
                "{name} {key}"
            );
            let mut fwd: Vec<[f32; 2]> = (0..128)
                .map(|i| std::array::from_fn(|c| (((i * 2 + c) * 157 % 997) as f32 - 100.) / 16.))
                .collect();
            let mut back = fwd.clone();
            let rgba: Vec<_> = (0..input.samples() * 4)
                .map(|i| ((i * 3299 % 65521) as f32 - 18034.) / 65536.)
                .collect();
            let mask: Vec<_> = (0..input.samples())
                .map(|i| (i * 11 % 257) as f32 / 256.)
                .collect();
            let mut pixels = vec![0.; out.samples() * 4];
            let mut alpha = vec![0.; out.samples()];
            if let Some(p) = warp {
                p.distort_transform(&mut fwd);
                p.distort_backtransform(&mut back);
                p.process(&rgba, input, &mut pixels, out, filter).unwrap();
                p.distort_mask(&mask, input, &mut alpha, out, filter)
                    .unwrap();
            } else if enabled {
                pixels = rgba;
                alpha = mask;
            }
            let mut errors = [0f32; 4];
            for (j, actual) in [fwd.as_flattened(), back.as_flattened(), &pixels, &alpha]
                .into_iter()
                .enumerate()
            {
                for &v in actual {
                    let expected = f32::from_bits(words.next().unwrap() as u32);
                    let diff = (v - expected).abs();
                    assert!(diff.is_finite());
                    errors[j] = errors[j].max(diff);
                    different[j] += usize::from(v.to_bits() != expected.to_bits());
                }
                worst[j] = worst[j].max(errors[j]);
            }
            assert_eq!(words.next(), None);
            if errors[2] > 1e-5 || errors[3] > 1e-5 || errors[0] >= 0.01 || errors[1] >= 0.01 {
                println!("{name} {key} {errors:?}")
            }
            cases += 1;
        }
    }
    println!("{cases} cases, {workers} workers, forward/back/RGBA/mask max {worst:?}, differing words {different:?}");
    assert_eq!(cases, 96);
    assert!(worst[0] < 0.01 && worst[1] < 0.01 && worst[2] <= 1e-5 && worst[3] <= 1e-5);
}
