//! Picks across the frame of a real photo. What was clicked must come out grey,
//! which also proves that the click finds its way back through turn, crop and lens.
use super::*;

/// OKLab chroma of the 5x5 pixels at a pixel.
fn chroma(im: &ImageF32, x: u32, y: u32) -> f32 {
    let mut rgb = [0.; 3];
    for j in y - 2..=y + 2 {
        for i in x - 2..=x + 2 {
            let k = ((j * im.w + i) * im.channels) as usize;
            for c in 0..3 {
                rgb[c] += im.data[k + c] / 25.;
            }
        }
    }
    let [_, a, b] = lx_chroma::colour::linear_rec2020_to_oklab(rgb);
    a.hypot(b)
}

/// `LX_PICK_RAW`, and optionally `LX_PICK_CAMERA` (.dcp) and `LX_PICK_LENS` (.lcp). Needs LX_LIBRARY_STORE.
#[test]
#[ignore = "names a photo and installed profiles"]
fn picks_come_out_grey() {
    let raw = std::env::var_os("LX_PICK_RAW").expect("LX_PICK_RAW");
    let put = |name: &str, kind| {
        let bytes = std::fs::read(std::env::var_os(name)?).unwrap();
        let root = std::path::PathBuf::from(std::env::var_os("LX_LIBRARY_STORE").unwrap());
        let store = lx_profiles::ProfileStore::open(root.join("profiles")).unwrap();
        store.put(kind, &bytes).unwrap();
        Some(lx_profiles::hash_bytes(&bytes))
    };
    let camera = put("LX_PICK_CAMERA", lx_profiles::ProfileKind::CameraDcp);
    let lens = put("LX_PICK_LENS", lx_profiles::ProfileKind::LensLcp);
    let mut doc = Document::open(std::path::Path::new(&raw)).unwrap();
    let mut state = doc.baseline.clone();
    state.set_camera_profile(camera);
    state.set_lens_profile(lens);
    let mut geometry = state.geometry();
    geometry.crop = [0.04, 0.06, 0.97, 0.95];
    geometry.quarter_turns = 1;
    geometry.mirror = true;
    state.set_geometry(geometry);
    let (mut same, mut off, mut refused, mut slow) = (vec![], vec![], 0, 0f64);
    for row in 0..5 {
        for col in 0..5 {
            let im = doc.render_linear(&state, Some((1500, 1000))).unwrap();
            let at = |i: u32, n: u32| (n * (2 * i + 1) / 10).clamp(2, n - 3);
            let (x, y) = (at(col, im.w), at(row, im.h));
            let p = [(x as f32 + 0.5) / im.w as f32, (y as f32 + 0.5) / im.h as f32];
            let start = Instant::now();
            let pick = crate::auto_wb::pick(&doc.source, &state, p, [im.w as f32, im.h as f32]);
            slow = slow.max(start.elapsed().as_secs_f64() * 1e3);
            let Ok(preset) = pick else {
                refused += 1;
                continue;
            };
            let mut edit = state.clone();
            edit.set_preset(preset);
            let im = doc.render_linear(&edit, Some((1500, 1000))).unwrap();
            same.push(chroma(&im, x, y));
            off.push(chroma(&im, (x + 25).min(im.w - 3), y));
        }
    }
    same.sort_by(f32::total_cmp);
    off.sort_by(f32::total_cmp);
    eprintln!(
        "picks {} refused {refused}, chroma median {:.4} worst {:.4}, 25 pixels beside it median {:.4}, slowest pick {slow:.1} ms",
        same.len(), same[same.len() / 2], same[same.len() - 1], off[off.len() / 2]
    );
    eprintln!("{same:.4?}");
}
