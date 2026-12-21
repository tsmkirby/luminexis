mod captures;

use captures::{load, Capture, CORPUS, SYNTHETIC};
use lx_op_rotatepixels::{distort_mask, Interpolator};

fn assert_bits(case: &str, kind: &str, actual: &[f32], expected: &[f32]) {
    assert_eq!(actual.len(), expected.len());
    let mut unequal = actual
        .iter()
        .zip(expected)
        .enumerate()
        .filter(|(_, (a, b))| a.to_bits() != b.to_bits());
    if let Some((i, (a, b))) = unequal.next() {
        panic!(
            "{case} {kind}: {} different lanes, first at {i}: {a:?} ({:08x}) != {b:?} ({:08x})",
            1 + unequal.count(),
            a.to_bits(),
            b.to_bits()
        );
    }
}

fn check(capture: Capture) -> (usize, usize) {
    let c = capture;
    let k = c.committed;
    assert_eq!(
        c.defaults.to_bytes(),
        c.oracle_defaults.to_bytes(),
        "{}",
        c.name
    );
    assert_eq!(k.origin, c.oracle_data[..2], "{}", c.name);
    assert_eq!(k.matrix.map(f32::to_bits), c.oracle_data[2..], "{}", c.name);
    assert_eq!(
        [c.default_enabled as u32, k.enabled as u32, 1, 1, 0],
        c.oracle_flags,
        "{}",
        c.name
    );
    assert_eq!(
        k.modify_roi_out(c.full_in, c.iscale, c.filter),
        c.oracle_full_out,
        "{} ROI out",
        c.name
    );
    assert_eq!(
        k.modify_roi_in(c.roi_out, c.full_in, c.iscale, c.filter),
        c.oracle_required,
        "{} ROI in",
        c.name
    );
    let mut points = c.points.clone();
    assert!(k.distort_transform(&mut points, c.full_in.scale, c.iscale));
    assert_bits(
        &c.name,
        "forward",
        points.as_flattened(),
        c.forward.as_flattened(),
    );
    points.copy_from_slice(&c.points);
    assert!(k.distort_backtransform(&mut points, c.full_in.scale, c.iscale));
    assert_bits(
        &c.name,
        "backward",
        points.as_flattened(),
        c.backward.as_flattened(),
    );
    let mut mask = vec![f32::NAN; c.mask.len()];
    distort_mask(&mut mask, c.roi_out).unwrap();
    assert_bits(&c.name, "mask", &mask, &c.mask);

    let mut output = vec![f32::NAN; c.output.len()];
    k.process(
        &c.input,
        &mut output,
        c.roi_in,
        c.roi_out,
        c.iscale,
        c.filter,
    )
    .unwrap();
    assert_bits(&c.name, "raster", &output, &c.output);
    if c.output.len() > 1_000_000 {
        let mut times = Vec::new();
        for _ in 0..7 {
            let start = std::time::Instant::now();
            k.process(
                &c.input,
                &mut output,
                c.roi_in,
                c.roi_out,
                c.iscale,
                c.filter,
            )
            .unwrap();
            times.push(start.elapsed());
        }
        times.sort_unstable();
        println!(
            "{} native CPU median: {:.3} ms",
            c.name,
            times[3].as_secs_f64() * 1e3
        );
    }
    (c.output.len(), c.points.len() * 4)
}

fn workers() -> usize {
    match std::env::var("LX_THREADS").as_deref() {
        Ok("1" | "8") => {
            let workers = std::env::var("LX_THREADS").unwrap().parse().unwrap();
            assert_eq!(lx_par::threads(), workers);
            workers
        }
        _ => 1,
    }
}

#[test]
fn synthetic_callbacks() {
    let mut totals = (0, 0);
    for name in SYNTHETIC {
        for filter in Interpolator::ALL {
            let counts = check(load(name, filter, workers()));
            totals.0 += counts.0;
            totals.1 += counts.1;
        }
    }
    println!(
        "24 captures, {} raster lanes, {} point lanes",
        totals.0, totals.1
    );
}

#[test]
fn finepix_callbacks() {
    let mut totals = (0, 0);
    for name in CORPUS {
        let counts = check(load(name, Interpolator::FRESH_CONFIG, workers()));
        totals.0 += counts.0;
        totals.1 += counts.1;
    }
    println!(
        "2 corpus captures, {} raster lanes, {} point lanes",
        totals.0, totals.1
    );
}
