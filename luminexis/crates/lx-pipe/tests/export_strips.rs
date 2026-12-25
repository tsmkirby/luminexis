//! An export that nobody observes runs its leading point stages in strips.
//! It must return the bits of the observed, stage-by-stage walk.

use lx_op_finalscale::Roi;
use lx_pipe::raw_input;
use lx_pipe::raw_prefix::{render_export_lab, render_export_lab_stages};
use std::path::Path;

fn own_size(width: u32, height: u32) -> Result<Roi, String> {
    Ok(Roi::new(0, 0, width as i32, height as i32, 1.0))
}

fn half_size(width: u32, height: u32) -> Result<Roi, String> {
    Ok(Roi::new(0, 0, width as i32 / 2, height as i32 / 2, 0.5))
}

#[test]
fn unobserved_exports_match_the_stage_walk() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../bench/work/corpus/d750.nef");
    let source = raw_input::open(&path, 1).expect("open D750");
    let opened = source.history(Default::default()).expect("history");
    // The picture as the app edits it has its own colour balance.
    let mut original = opened.clone();
    original.add_module("colorbalancergb").unwrap();
    original.set_enabled("colorbalancergb", true).unwrap();
    original.set_param("colorbalancergb", "contrast", 0.1).unwrap();
    type Edit = fn(&mut lx_history::History) -> lx_history::Result<()>;
    fn add(h: &mut lx_history::History, module: &str) -> lx_history::Result<()> {
        h.add_module(module)?;
        h.set_enabled(module, true)
    }
    let edits: [(&str, Edit); 9] = [
        ("graded", |_| Ok(())),
        ("exposure and contrast", |h| {
            h.set_param("exposure", "exposure", 1.3)?;
            h.set_param("colorbalancergb", "contrast", 0.3)
        }),
        ("no sigmoid", |h| h.set_enabled("sigmoid", false)),
        ("no channel mixer", |h| h.set_enabled("channelmixerrgb", false)),
        ("no colour balance", |h| h.set_enabled("colorbalancergb", false)),
        ("no exposure", |h| h.set_enabled("exposure", false)),
        ("sharpened", |h| add(h, "sharpen")),
        ("local contrast", |h| add(h, "bilat")),
        ("cropped", |h| {
            add(h, "crop")?;
            h.set_param("crop", "cx", 0.05)?;
            h.set_param("crop", "cw", 0.95)
        }),
    ];
    let mut histories = vec![("as opened", opened)];
    for (name, edit) in edits {
        let mut history = original.clone();
        edit(&mut history).unwrap_or_else(|e| panic!("{name}: {e}"));
        histories.push((name, history));
    }
    for (name, history) in histories {
        for (size, roi) in [("own size", own_size as fn(u32, u32) -> _), ("half size", half_size)] {
            let mut stages = 0;
            let walk = render_export_lab_stages(&source, &history, roi, |_, _| stages += 1).expect(name);
            let strips = render_export_lab(&source, &history, roi).expect(name);
            assert!(stages > 3, "{name}, {size}: the reference walk was not observed");
            assert_eq!((walk.w, walk.h), (strips.w, strips.h), "{name}, {size}");
            let differ = walk.data.iter().zip(&strips.data).filter(|(a, b)| a.to_bits() != b.to_bits()).count();
            assert_eq!(differ, 0, "{name}, {size}: lanes that differ");
        }
    }
}
