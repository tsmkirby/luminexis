//! `process_kept` must equal `process` bit for bit, whatever changed since the last call.

use lx_op_colorequal::{commit_single_thread_reference, process, process_in, process_kept, Params, Work, WORK_REC2020};

fn picture(width: usize, height: usize, seed: u32) -> Vec<f32> {
    let mut state = seed | 1;
    let mut noise = || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state as f32 / u32::MAX as f32
    };
    let mut out = Vec::with_capacity(width * height * 4);
    for y in 0..height {
        for x in 0..width {
            let (u, v) = (x as f32 / width as f32, y as f32 / height as f32);
            let patch = if (x / 9 + y / 7) % 3 == 0 { 0.6 } else { 0.1 };
            // One neutral corner, for pixels without a colour.
            let rgb = if u < 0.2 && v < 0.2 { [0.3; 3] } else { [u + 0.1 * noise(), patch, v * 0.8 + 0.1 * noise()] };
            out.extend(rgb);
            out.push(noise());
        }
    }
    out
}

fn start() -> Params {
    Params {
        threshold: 0.1, smoothing_hue: 1.0, contrast: 0.0, white_level: 1.0, chroma_size: 1.5, param_size: 1.0,
        use_filter: 1, saturation: [1.0; 8], hue: [0.0; 8], brightness: [1.0; 8], hue_shift: 0.0,
    }
}

#[test]
fn kept_work_never_changes_the_picture() {
    let changes: [(&str, fn(&mut Params)); 15] = [
        ("first step", |_| {}),
        ("saturation", |p| p.saturation[0] = 1.4),
        ("hue", |p| p.hue[3] = 25.0),
        ("brightness down", |p| p.brightness[5] = 0.6),
        ("brightness up", |p| p.brightness[1] = 1.5),
        ("brightness higher", |p| p.brightness[1] = 1.9),
        ("hue shift", |p| p.hue_shift = 12.0),
        ("hue smoothing", |p| p.smoothing_hue = 0.4),
        ("threshold", |p| p.threshold = 0.2),
        ("contrast", |p| p.contrast = 0.7),
        ("white level", |p| p.white_level = 0.5),
        ("colour radius", |p| p.chroma_size = 14.0),
        ("effect radius", |p| p.param_size = 22.0),
        ("no filter", |p| p.use_filter = 0),
        ("filter again", |p| p.use_filter = 1),
    ];
    let profile = Some(&WORK_REC2020);
    for (width, height, scale) in [(173usize, 131usize, 1.0f32), (173, 131, 0.25), (64, 3, 1.0), (2, 40, 1.0)] {
        for fast in [false, true] {
            let input = picture(width, height, 7);
            let mut params = start();
            let (mut kept, mut work) = (None, Work::default());
            for (name, change) in changes {
                change(&mut params);
                let data = commit_single_thread_reference(&params, profile);
                // Twice, so that reused work is checked as well as new work.
                for turn in 0..2 {
                    let mut plain = vec![0.0; input.len()];
                    let mut shared = vec![7.0; input.len()];
                    assert!(process(&data, profile, &input, &mut plain, width as i32, height as i32, scale, fast));
                    assert!(process_kept(&data, profile, &input, &mut shared, width as i32, height as i32, scale, fast, &mut kept, &mut work));
                    let mut again = vec![7.0; input.len()];
                    assert!(process_in(&data, profile, &input, &mut again, width as i32, height as i32, scale, fast, &mut work));
                    assert!(plain.iter().zip(&again).all(|(a, b)| a.to_bits() == b.to_bits()), "{name}: used memory, turn {turn}");
                    assert!(plain.iter().zip(&shared).all(|(a, b)| a.to_bits() == b.to_bits()),
                        "{name}, turn {turn}, {width}x{height} at {scale}, fast {fast}");
                }
            }
        }
    }
}

#[test]
fn scratch_is_independent_of_previous_exposures() {
    let profile = Some(&WORK_REC2020);
    let mut params = start();
    params.brightness[5] = 0.8;
    let mut work = Work::default();
    for (w, h) in [(257, 129), (5, 3), (129, 257)] {
        for (seed, scale) in [(7, 0.28), (13, 1.), (19, 0.5)] {
            let input = picture(w, h, seed);
            let data = commit_single_thread_reference(&params, profile);
            let mut fresh = vec![0.; input.len()];
            let mut warm = vec![f32::NAN; input.len()];
            assert!(process(&data, profile, &input, &mut fresh, w as i32, h as i32, scale, false));
            assert!(process_in(&data, profile, &input, &mut warm, w as i32, h as i32, scale, false, &mut work));
            for (a, b) in warm.iter().zip(fresh) { assert_eq!(a.to_bits(), b.to_bits()); }
        }
    }
}

#[test]
fn a_changed_size_or_scale_is_noticed() {
    let profile = Some(&WORK_REC2020);
    let mut params = start();
    params.saturation[2] = 1.6;
    let data = commit_single_thread_reference(&params, profile);
    let input = picture(96, 60, 3);
    let (mut kept, mut work) = (None, Work::default());
    // The same number of pixels in another shape, then another scale.
    for (width, height, scale) in [(96, 60, 1.0), (60, 96, 1.0), (60, 96, 0.4), (96, 60, 0.4)] {
        let mut plain = vec![0.0; input.len()];
        let mut shared = plain.clone();
        assert!(process(&data, profile, &input, &mut plain, width, height, scale, false));
        assert!(process_kept(&data, profile, &input, &mut shared, width, height, scale, false, &mut kept, &mut work));
        assert!(plain.iter().zip(&shared).all(|(a, b)| a.to_bits() == b.to_bits()), "{width}x{height} at {scale}");
    }
}
