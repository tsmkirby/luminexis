//! Gate 1 for `lx-op-highlights`: committed data, tolerance 0.
//!
//! The capture stores the 48-byte history blob the module committed. `commit_params` is
//! replayed from the fixture's own params and descriptor state (mosaic or linear, RAW or
//! not, four-Bayer, full pipe) and every field is compared bit for bit.

mod common;

use common::*;
use lx_op_highlights::*;

#[test]
fn gate1_committed_data_matches_every_fixture() {
    let mut compared = 0usize;
    let mut probes = 0usize;
    let mut report = String::new();

    for p in fixture_files() {
        let v = load(&p);
        let name = stem(&p);
        let Some(hexs) = v["commit_data_hex"].as_str() else {
            assert!(v.get("probe").is_some(), "{name}: neither a probe nor committed data");
            probes += 1;
            continue;
        };
        let b = hex(hexs);
        assert_eq!(b.len(), Params::BYTES, "{name}: commit_data is not 48 bytes");

        // The params the history carried. A capture that lists only `mode` relies on the
        // introspection defaults for the other eleven fields, which is exactly what
        // `dt_iop_highlights_params_t` ships.
        let mut wanted = Params::default();
        if let Some(pr) = v.get("params") {
            if let Some(m) = pr["mode"].as_i64() {
                wanted.mode = m as i32;
            }
            if let Some(x) = pr["blendL"].as_f64() {
                wanted.blend_l = x as f32;
            }
            if let Some(x) = pr["blendC"].as_f64() {
                wanted.blend_c = x as f32;
            }
            if let Some(x) = pr["strength"].as_f64() {
                wanted.strength = x as f32;
            }
            if let Some(x) = pr["clip"].as_f64() {
                wanted.clip = x as f32;
            }
            if let Some(x) = pr["noise_level"].as_f64() {
                wanted.noise_level = x as f32;
            }
            if let Some(x) = pr["iterations"].as_i64() {
                wanted.iterations = x as i32;
            }
            if let Some(x) = pr["scales"].as_i64() {
                wanted.scales = x as i32;
            }
            if let Some(x) = pr["candidating"].as_f64() {
                wanted.candidating = x as f32;
            }
            if let Some(x) = pr["combine"].as_f64() {
                wanted.combine = x as f32;
            }
            if let Some(x) = pr["recovery"].as_i64() {
                wanted.recovery = x as i32;
            }
            if let Some(x) = pr["solid_color"].as_f64() {
                wanted.solid_color = x as f32;
            }
        }

        // The commits were captured through the pipe, so every image is a supported RAW on
        // a full pipe; the two flags that could rewrite the mode are read from the
        // descriptor the capture recorded rather than assumed.
        let raw_ok = v["raw"]["rawprepare_supported"].as_f64().map(|x| x != 0.0).unwrap_or(true);
        let cctx = CommitCtx {
            rawprepare_supported: raw_ok,
            is_4bayer: false,
            linear: filters(&v["input"]) == 0,
            full_pipe: true,
            clipped_mask_display: false,
        };
        let (d, flags) = commit_params(&wanted, &cctx);

        assert_eq!(d.mode(), i32at(&b, 0), "{name}: mode");
        assert_eq!(d.params.blend_l.to_bits(), f32at(&b, 4).to_bits(), "{name}: blendL");
        assert_eq!(d.params.blend_c.to_bits(), f32at(&b, 8).to_bits(), "{name}: blendC");
        assert_eq!(d.params.strength.to_bits(), f32at(&b, 12).to_bits(), "{name}: strength");
        assert_eq!(d.params.clip.to_bits(), f32at(&b, 16).to_bits(), "{name}: clip");
        assert_eq!(d.params.noise_level.to_bits(), f32at(&b, 20).to_bits(), "{name}: noise_level");
        assert_eq!(d.params.iterations, i32at(&b, 24), "{name}: iterations");
        assert_eq!(d.params.scales, i32at(&b, 28), "{name}: scales");
        assert_eq!(d.params.candidating.to_bits(), f32at(&b, 32).to_bits(), "{name}: candidating");
        assert_eq!(d.params.combine.to_bits(), f32at(&b, 36).to_bits(), "{name}: combine");
        assert_eq!(d.params.recovery, i32at(&b, 40), "{name}: recovery");
        assert_eq!(d.params.solid_color.to_bits(), f32at(&b, 44).to_bits(), "{name}: solid_color");

        // The capture also records the two readiness flags commit_params sets.
        let cl = v["process_cl_ready"].as_f64().map(|x| x != 0.0);
        if let Some(cl) = cl {
            assert_eq!(flags.process_cl_ready, cl, "{name}: process_cl_ready");
        }
        // And the port's own layout round-trips the captured blob.
        assert_eq!(d.to_bytes(), b.as_slice(), "{name}: 48-byte blob");

        compared += 1;
        report.push_str(&format!(
            "  {name}: 12 fields + readiness exact (mode {m}, cl_ready {cl})\n",
            m = d.mode(),
            cl = flags.process_cl_ready
        ));
    }
    assert_eq!(compared, 77, "gate 1 fixture set changed");
    assert_eq!(probes, 1, "the Z8 decode-status probe count changed");
    println!("gate 1: {compared}/{compared} committed blobs exact at tolerance 0");
    print!("{report}");
}

#[test]
fn every_captured_blob_round_trips_the_ports_layout() {
    // Independent of the params JSON: the captured bytes must decode to params that encode
    // back to the same twelve words, for every fixture including any probe.
    let mut n = 0usize;
    for p in fixture_files() {
        let v = load(&p);
        let Some(hexs) = v["commit_data_hex"].as_str() else { continue };
        let b = hex(hexs);
        let params = Params::from_bytes(&b).expect("48 bytes");
        assert_eq!(params.to_bytes(), b.as_slice(), "{}", stem(&p));
        n += 1;
    }
    assert_eq!(n, 77);
    println!("layout: {n} captured blobs round trip through Params");
}
