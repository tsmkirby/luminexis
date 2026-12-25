//! Gate 1 for `lx-op-demosaic-rcd`: committed data, tolerance 0.
//!
//! The capture stores the 152-byte `dt_iop_demosaic_data_t` the module committed.
//! `commit_params` is replayed from the capture's own `params` block and descriptor state and
//! every field is compared bit for bit.

mod common;

use common::*;
use lx_op_demosaic_rcd::*;

/// The sensor facts a capture records. Every capture is a RAW on a Bayer sensor (the
/// synthetic host is a Leica M10 DNG), except the X-Trans-method-on-Bayer cases, which are
/// still Bayer sensors asking for X-Trans methods.
fn commit_ctx(c: &Case) -> CommitCtx {
    CommitCtx {
        image_filters: filters(&c.v["input"]),
        is_4bayer: false,
        true_monochrome: false,
        is_raw: true,
    }
}

#[test]
fn gate1_committed_data_matches_every_fixture() {
    let mut compared = 0usize;
    let mut probe = 0usize;
    let mut report = String::new();

    for p in fixture_files() {
        let v = load(&p);
        let name = stem(&p);
        let Some(hexs) = v["commit_data_hex"].as_str().map(str::to_string) else {
            // The Z 8 High-Efficiency capture is a decode-status probe: no commit payload.
            assert_eq!(v["probe"], "decode_status", "{name}: neither a probe nor committed data");
            probe += 1;
            continue;
        };
        let b = hex(&hexs);
        assert_eq!(b.len(), Data::BYTES, "{name}: commit_data is not 152 bytes");
        let case = Case::open(&p, &hexs, v.clone());
        let mut wanted = case.params();
        // `cs_thrs` is the one history field a capture's `params` block cannot supply when the
        // case does not name it: `reload_defaults` writes `_get_variance_threshold(self)`
        // (DM:1486), a measurement of the image, and `commit_params` then copies it unchanged
        // (DM:1374). The captured blob is therefore the authority for it, and taking it from
        // there keeps this a test of the transform rather than of an invented default.
        if v["params"]["cs_thrs"].as_f64().is_none() {
            wanted.cs_thrs = f32at(&b, 128);
        }
        let (d, _enabled) = commit_params(&wanted, &commit_ctx(&case));

        assert_eq!(d.green_eq, i32at(&b, 0), "{name}: green_eq");
        assert_eq!(d.color_smoothing, i32at(&b, 4), "{name}: color_smoothing");
        assert_eq!(d.demosaicing_method, i32at(&b, 8), "{name}: demosaicing_method");
        assert_eq!(d.lmmse_refine, i32at(&b, 12), "{name}: lmmse_refine");
        assert_eq!(d.median_thrs.to_bits(), f32at(&b, 16).to_bits(), "{name}: median_thrs");
        for r in 0..3 {
            for c in 0..4 {
                let off = 24 + (r * 4 + c) * 8;
                assert_eq!(d.cam_to_rgb[r][c].to_bits(), f64at(&b, off).to_bits(), "{name}: CAM_to_RGB[{r}][{c}]");
            }
        }
        assert_eq!(d.dual_thrs.to_bits(), f32at(&b, 120).to_bits(), "{name}: dual_thrs");
        assert_eq!(d.cs_radius.to_bits(), f32at(&b, 124).to_bits(), "{name}: cs_radius");
        assert_eq!(d.cs_thrs.to_bits(), f32at(&b, 128).to_bits(), "{name}: cs_thrs");
        assert_eq!(d.cs_boost.to_bits(), f32at(&b, 132).to_bits(), "{name}: cs_boost");
        assert_eq!(d.cs_iter, i32at(&b, 136), "{name}: cs_iter");
        assert_eq!(d.cs_center.to_bits(), f32at(&b, 140).to_bits(), "{name}: cs_center");
        assert_eq!(i32::from(d.cs_enabled), i32at(&b, 144), "{name}: cs_enabled");

        // The port's own layout round-trips the captured blob.
        assert_eq!(d.to_bytes(), b.as_slice(), "{name}: 152-byte blob");

        // And the readiness flag the capture recorded.
        if let Some(cl) = v["process_cl_ready"].as_f64() {
            assert_eq!(d.process_cl_ready, cl != 0.0, "{name}: process_cl_ready");
        }

        compared += 1;
        report.push_str(&format!(
            "  {name}: 25 fields exact (method {}, smoothing {}, green_eq {}, cs_iter {})\n",
            d.demosaicing_method, d.color_smoothing, d.green_eq, d.cs_iter
        ));
    }
    assert_eq!(compared, 60, "gate 1 fixture set changed");
    assert_eq!(probe, 1, "the Z 8 decode-status probe count changed");
    println!("gate 1: {compared}/{compared} committed blobs exact at tolerance 0");
    print!("{report}");
}

#[test]
fn every_captured_blob_round_trips_the_ports_layout() {
    let mut n = 0usize;
    for p in fixture_files() {
        let v = load(&p);
        let Some(hexs) = v["commit_data_hex"].as_str() else { continue };
        let b = hex(hexs);
        let d = Data::from_bytes(&b).expect("152 bytes");
        assert_eq!(d.to_bytes(), b.as_slice(), "{}", stem(&p));
        n += 1;
    }
    assert_eq!(n, 60);
    println!("layout: {n} captured blobs round trip through Data");
}

#[test]
fn the_requested_method_reconciles_with_the_sensor() {
    // DM:1381-1402. A Bayer sensor coerces X-Trans methods to RCD (dual preserved), an X-Trans
    // sensor coerces Bayer-family methods to Markesteijn, and history ids 1027/1029 become the
    // generic passthrough methods 3 and 4.
    let bayer = CommitCtx::bayer(0x94949494);
    let xtrans = CommitCtx { image_filters: 9, ..bayer };
    let of = |m: i32, ctx: &CommitCtx| commit_params(&Params { demosaicing_method: m, ..Default::default() }, ctx).0;

    assert_eq!(of(method::MARKESTEIJN, &bayer).demosaicing_method, method::RCD);
    assert_eq!(of(method::MARKEST3_DUAL, &bayer).demosaicing_method, method::RCD_DUAL);
    assert_eq!(of(method::VNG, &bayer).demosaicing_method, method::RCD);
    assert_eq!(of(method::RCD, &bayer).demosaicing_method, method::RCD);
    assert_eq!(of(method::PASSTHROUGH_MONOCHROME, &bayer).demosaicing_method, method::PASSTHROUGH_MONOCHROME);
    assert_eq!(of(method::PASSTHROUGH_COLOR, &bayer).demosaicing_method, method::PASSTHROUGH_COLOR);

    assert_eq!(of(method::PASSTHR_MONOX, &xtrans).demosaicing_method, method::PASSTHROUGH_MONOCHROME);
    assert_eq!(of(method::PASSTHR_COLORX, &xtrans).demosaicing_method, method::PASSTHROUGH_COLOR);
    assert_eq!(of(method::RCD, &xtrans).demosaicing_method, method::MARKESTEIJN);
    assert_eq!(of(method::RCD_DUAL, &xtrans).demosaicing_method, method::MARKEST3_DUAL);
    assert_eq!(of(method::MARKESTEIJN, &xtrans).demosaicing_method, method::MARKESTEIJN);

    // Four-colour Bayer forces VNG4 unless the history asks for a passthrough.
    let b4 = CommitCtx { is_4bayer: true, ..bayer };
    assert_eq!(of(method::RCD, &b4).demosaicing_method, method::VNG4);
    assert_eq!(of(method::PASSTHROUGH_COLOR, &b4).demosaicing_method, method::PASSTHROUGH_COLOR);

    // True monochrome always selects 7, and a non-RAW disables the piece.
    let mono = CommitCtx { true_monochrome: true, ..bayer };
    assert_eq!(of(method::RCD, &mono).demosaicing_method, method::MONO);
    let (_, enabled) = commit_params(&Params::default(), &CommitCtx { is_raw: false, ..bayer });
    assert!(!enabled, "a non-RAW disables the module");
    println!("commit: sensor/method reconciliation matches DM:1364-1402");
}

#[test]
fn the_committed_blob_of_every_mismatch_case_follows_the_reconciliation() {
    // The captures that ask for an X-Trans method on a Bayer sensor exercise the coerce:
    // `demosaic-other-method-dispatch` requests 1024, 1025, 1026, 1028 and 3074,
    // `xtrans-passthrough-history` requests 1027 and 1029, and `demosaic-history-migrations`
    // requests 3074 - eight captures in all.
    let mut seen = 0usize;
    for c in cases() {
        let requested = c.params().demosaicing_method;
        let ctx = commit_ctx(&c);
        assert_ne!(ctx.image_filters, 9, "{}: the synthetic host is a Bayer sensor", c.name);
        if requested & XTRANS_BIT != 0 {
            let want = if requested & DUAL_BIT != 0 { method::RCD_DUAL } else { method::RCD };
            assert_eq!(c.data().demosaicing_method, want, "{}: history {requested}", c.name);
            seen += 1;
        }
    }
    assert_eq!(seen, 8, "the Bayer/X-Trans mismatch fixture count changed");
    println!("commit: {seen} Bayer captures with an X-Trans history id commit to RCD");
}

#[test]
fn option_clearing_follows_the_commit_order() {
    let bayer = CommitCtx::bayer(0x94949494);
    // A non-PPG method clears the PPG median threshold.
    let (d, _) = commit_params(&Params { demosaicing_method: method::RCD, median_thrs: 0.7, ..Default::default() }, &bayer);
    assert_eq!(d.median_thrs, 0.0);
    let (d, _) = commit_params(&Params { demosaicing_method: method::PPG, median_thrs: 0.7, ..Default::default() }, &bayer);
    assert_eq!(d.median_thrs, 0.7);

    // Green equilibration survives only on a plain Bayer sensor.
    let (d, _) = commit_params(&Params { green_eq: greeneq::BOTH, ..Default::default() }, &bayer);
    assert_eq!(d.green_eq, greeneq::BOTH);
    let (d, _) = commit_params(
        &Params { green_eq: greeneq::BOTH, demosaicing_method: method::PASSTHROUGH_COLOR, ..Default::default() },
        &bayer,
    );
    assert_eq!(d.green_eq, greeneq::NO);
    let (d, _) = commit_params(&Params { green_eq: 7, ..Default::default() }, &bayer);
    assert_eq!(d.green_eq, greeneq::NO, "out-of-range values are reset");

    // Colour smoothing is cleared for a passthrough, for four-colour Bayer and for dual.
    let (d, _) = commit_params(&Params { color_smoothing: 5, ..Default::default() }, &bayer);
    assert_eq!(d.color_smoothing, 5);
    let (d, _) = commit_params(
        &Params { color_smoothing: 5, demosaicing_method: method::PASSTHROUGH_MONOCHROME, ..Default::default() },
        &bayer,
    );
    assert_eq!(d.color_smoothing, 0);
    let (d, _) = commit_params(
        &Params { color_smoothing: 5, demosaicing_method: method::RCD_DUAL, ..Default::default() },
        &bayer,
    );
    assert_eq!(d.color_smoothing, 0, "dual drops smoothing");

    // The capture iteration transform (DM:1380): `p + (int)(0.000065f * powf(p, 4))`.
    for (requested, want) in [(0, 0), (1, 1), (8, 8), (11, 11), (25, 50)] {
        let (d, _) = commit_params(&Params { cs_iter: requested, ..Default::default() }, &bayer);
        assert_eq!(d.cs_iter, want, "cs_iter {requested}");
    }

    // OpenCL readiness: the four Bayer-ineligible methods are CPU only, and FDC is only
    // reached on an X-Trans sensor (on Bayer the mismatch coerce above replaces it first).
    for m in [method::AMAZE, method::LMMSE, method::AMAZE_DUAL] {
        let (d, _) = commit_params(&Params { demosaicing_method: m, ..Default::default() }, &bayer);
        assert!(!d.process_cl_ready, "method {m} is CPU only");
    }
    let xtrans = CommitCtx { image_filters: 9, ..bayer };
    let (d, _) = commit_params(&Params { demosaicing_method: method::FDC, ..Default::default() }, &xtrans);
    assert_eq!(d.demosaicing_method, method::FDC, "FDC survives on X-Trans");
    assert!(!d.process_cl_ready, "FDC is CPU only");
    let (d, _) = commit_params(&Params::default(), &bayer);
    assert!(d.process_cl_ready);
}

#[test]
fn legacy_versions_migrate_to_the_captured_v6_layout() {
    // v2: green_eq, median_thrs only (8 bytes). The branch installs PPG, smoothing off and
    // refine 1.
    let mut v2 = [0u8; 8];
    v2[0..4].copy_from_slice(&greeneq::LOCAL.to_le_bytes());
    v2[4..8].copy_from_slice(&0.25f32.to_le_bytes());
    let (p, ver) = legacy_params(&v2, 2).unwrap();
    assert_eq!(ver, 4);
    assert_eq!(p.green_eq, greeneq::LOCAL);
    assert_eq!(p.median_thrs, 0.25);
    assert_eq!(p.color_smoothing, 0);
    assert_eq!(p.demosaicing_method, method::PPG);
    assert_eq!(p.lmmse_refine, 1);
    assert_eq!(p.dual_thrs, 0.20);

    // v3: five fields (20 bytes), copied verbatim, then dual_thrs.
    let mut v3 = [0u8; 20];
    v3[0..4].copy_from_slice(&greeneq::FULL.to_le_bytes());
    v3[4..8].copy_from_slice(&0.5f32.to_le_bytes());
    v3[8..12].copy_from_slice(&2i32.to_le_bytes());
    v3[12..16].copy_from_slice(&method::VNG4.to_le_bytes());
    v3[16..20].copy_from_slice(&3i32.to_le_bytes());
    let (p, ver) = legacy_params(&v3, 3).unwrap();
    assert_eq!(ver, 4);
    assert_eq!(
        (p.green_eq, p.median_thrs, p.color_smoothing, p.demosaicing_method, p.lmmse_refine),
        (greeneq::FULL, 0.5, 2, method::VNG4, 3)
    );
    assert_eq!(p.dual_thrs, 0.20);

    // v4 adds the capture block with cs_iter 0.
    let mut v4 = [0u8; 24];
    v4[0..4].copy_from_slice(&greeneq::BOTH.to_le_bytes());
    v4[4..8].copy_from_slice(&0.125f32.to_le_bytes());
    v4[8..12].copy_from_slice(&4i32.to_le_bytes());
    v4[12..16].copy_from_slice(&method::LMMSE.to_le_bytes());
    v4[16..20].copy_from_slice(&4i32.to_le_bytes());
    v4[20..24].copy_from_slice(&0.75f32.to_le_bytes());
    let (p, ver) = legacy_params(&v4, 4).unwrap();
    assert_eq!(ver, 5);
    assert_eq!(p.dual_thrs, 0.75);
    assert_eq!((p.cs_radius, p.cs_thrs, p.cs_boost, p.cs_iter, p.cs_center), (0.0, 0.4, 0.0, 0, 0.0));

    // v5 -> v6: a positive iteration count enables capture and keeps the count; zero installs
    // 8 and leaves it disabled.
    let mut v5 = [0u8; 44];
    v5[0..4].copy_from_slice(&greeneq::NO.to_le_bytes());
    v5[4..8].copy_from_slice(&0.0f32.to_le_bytes());
    v5[8..12].copy_from_slice(&1i32.to_le_bytes());
    v5[12..16].copy_from_slice(&method::RCD.to_le_bytes());
    v5[16..20].copy_from_slice(&2i32.to_le_bytes());
    v5[20..24].copy_from_slice(&0.3f32.to_le_bytes());
    v5[24..28].copy_from_slice(&1.1f32.to_le_bytes());
    v5[28..32].copy_from_slice(&0.55f32.to_le_bytes());
    v5[32..36].copy_from_slice(&0.2f32.to_le_bytes());
    v5[36..40].copy_from_slice(&6i32.to_le_bytes());
    v5[40..44].copy_from_slice(&0.4f32.to_le_bytes());
    let (p, ver) = legacy_params(&v5, 5).unwrap();
    assert_eq!(ver, 6);
    assert_eq!((p.cs_iter, p.cs_enabled), (6, true));
    assert_eq!((p.cs_radius, p.cs_thrs, p.cs_boost, p.cs_center), (1.1, 0.55, 0.2, 0.4));
    v5[36..40].copy_from_slice(&0i32.to_le_bytes());
    let (p, _) = legacy_params(&v5, 5).unwrap();
    assert_eq!((p.cs_iter, p.cs_enabled), (8, false));

    // An unknown version is refused, and a short blob is not read past its end.
    assert!(legacy_params(&v5, 1).is_none());
    assert!(legacy_params(&v5, 6).is_none());
    assert!(legacy_params(&v5[..30], 5).is_none());
}

#[test]
fn d750_fit_roi_uses_shipped_reciprocal_rounding() {
    let fit = Roi {
        x: 0,
        y: 0,
        width: 2785,
        height: 1861,
        scale: f32::from_bits(0x3eec_6480),
    };
    assert_eq!(modify_roi_in(&fit), Roi::new(0, 0, 6031, 4030));
}

#[test]
fn roi_and_tiling_follow_the_source() {
    // modify_roi_out resets the origin (DM:496-505).
    let out = Roi { x: 37, y: 41, width: 640, height: 480, scale: 0.5 };
    assert_eq!(modify_roi_out(&out), Roi { x: 0, y: 0, width: 640, height: 480, scale: 0.5 });

    // modify_roi_in inverse-scales with a truncating conversion and floors the size at 8
    // (DM:507-521).
    let r = modify_roi_in(&out);
    assert_eq!((r.x, r.y, r.width, r.height, r.scale), (74, 82, 1280, 960, 1.0));
    let tiny = modify_roi_in(&Roi { x: -1, y: -2, width: 4, height: 4, scale: 1.0 });
    assert_eq!(tiny, Roi::new(0, 0, 8, 8));

    // RCD's tiling budget: 2 f32 planes per pixel on the CPU and border 10 (DM:570-574), the
    // strip height snapped down to a multiple of 2, and `valid_rows = tile_height - 2*border`
    // (DM:628-633).
    let (w, h) = (640i64, 400i64);
    let psize = 4 * w * h; // `sizeof(float) * width * height`
    let per_row = 2 * 4 * w; // `perpix * sizeof(float) * width`
    assert!(tiling_requirements(method::RCD, false, false, false, true, false, w, h, 1 << 30, 0x94949494).is_none());
    // `max_rows = avail / per_row / 4`, so this budget yields exactly 50 rows.
    let avail = per_row * 4 * 50;
    let t = tiling_requirements(method::RCD, false, false, false, true, false, w, h, avail, 0x94949494).unwrap();
    assert_eq!((t.perpix, t.border), (2, 10));
    assert_eq!(t.tile_height, 50);
    assert_eq!(t.valid_rows, 50 - 2 * 10);
    assert_eq!(t.num_tiles, (h as i32 + 30 - 1) / 30);
    // A non-direct pipe additionally holds a temporary four-lane output, charged before the row
    // count (`avail -= psize * 4`, DM:547-548): the same rows need that much more memory, and
    // the same memory yields fewer rows.
    let direct50 = t.tile_height;
    let indirect = tiling_requirements(method::RCD, false, false, false, false, false, w, h, avail, 0x94949494);
    assert!(indirect.is_none_or(|i| i.tile_height < direct50), "an indirect pipe starts from less");
    let t = tiling_requirements(method::RCD, false, false, false, false, false, w, h, avail + psize * 4, 0x94949494).unwrap();
    assert_eq!(t.tile_height, direct50, "the temporary output costs four planes");
    // Capture sharpening raises the floor to 6 planes and border 18 (DM:611-615).
    let big = per_row * 4 * 200;
    let t = tiling_requirements(method::RCD, false, false, false, true, true, w, h, big, 0x94949494).unwrap();
    assert_eq!((t.perpix, t.border), (6, 18));
    assert_eq!(t.valid_rows, t.tile_height - 36);
    // X-Trans snaps the strip to a multiple of six (DM:629-630).
    let t = tiling_requirements(method::MARKESTEIJN, false, false, false, true, false, w, h, big, 9).unwrap();
    assert_eq!(t.tile_height % 6, 0);
}

/// `_demosaic_full` (DM:273-289), including the thumbnail quality gate DM:281-282.
#[test]
fn the_full_scale_decision_follows_the_pipe_type() {
    let ctx = Ctx::full(0x94949494);
    let unit = Roi::new(0, 0, 640, 480);
    let half = Roi { scale: 0.5, ..unit };
    let just_over = Roi { scale: 0.5001, ..unit };
    // Full pipe: always the full algorithm.
    assert!(demosaic_full(&ctx, false, false, &half));
    // Preview: strictly above 0.5 on Bayer, 0.667 on X-Trans (DM:284-285).
    let preview = Ctx { preview_pipe: true, full_pipe: false, ..ctx };
    assert!(!demosaic_full(&preview, false, false, &half));
    assert!(demosaic_full(&preview, false, false, &just_over));
    let xt = Ctx { filters: 9, ..preview };
    assert!(!demosaic_full(&xt, false, false, &Roi { scale: 0.666, ..unit }));
    assert!(demosaic_full(&xt, false, false, &Roi { scale: 0.668, ..unit }));
    // A thumbnail takes the quality gate's answer (DM:281-282), independent of scale.
    let thumb = Ctx { thumb_pipe: true, fast_pipe: true, full_pipe: false, thumb_high_quality: false, ..ctx };
    assert!(!demosaic_full(&thumb, false, false, &unit));
    assert!(demosaic_full(&Ctx { thumb_high_quality: true, ..thumb }, false, false, &unit));
    // Four-colour Bayer, true monochrome and a detail-mask request force the full path
    // (DM:278-280) even at a scale the preview gate would reject.
    assert!(demosaic_full(&preview, true, false, &half));
    assert!(demosaic_full(&preview, false, true, &half));
    assert!(demosaic_full(&Ctx { want_detail_mask: true, ..preview }, false, false, &half));
}

#[test]
fn the_dispatcher_reaches_the_fallbacks_the_captures_show() {
    // (DM:672-674) below 16 pixels the RCD request falls back to VNG4.
    let d = Data::from_bytes(&Data::default().to_bytes()).unwrap();
    let ctx = Ctx::full(0x94949494);
    let img = ImgFacts::default();
    let roi = Roi::new(0, 0, 15, 209);
    let input = vec![0.1f32; 15 * 209];
    let mut out = vec![0f32; 15 * 209 * 4];
    let outcome = process(&d, &ctx, &img, &roi, &input, &roi, &mut out).unwrap();
    assert_eq!(outcome, Outcome { method: method::VNG4, approximate_zoom: false, camera_rgb: true });
    let mut vng = vec![0.0; out.len()];
    lx_op_demosaic_xtrans::vng_bayer(&mut vng, &input, 15, 209, ctx.filters, false);
    assert!(out.iter().zip(vng).all(|(a, b)| a.to_bits() == b.to_bits()));

    // A scaled output takes `clip_and_zoom_roi`, which is not ported.
    let roi_out = Roi { scale: 0.5, ..roi };
    assert_eq!(process(&d, &ctx, &img, &roi, &input, &roi_out, &mut out), Err(Error::NotPorted("clip_and_zoom_roi for a scaled output")));

    // And a preview at scale 0.5 for a Bayer sensor is not a full demosaic (DM:284-285).
    let preview = Ctx { preview_pipe: true, full_pipe: false, ..ctx };
    let half = Roi { scale: 0.5, ..Roi::new(0, 0, 7, 104) };
    let flat = vec![0.125f32; roi.samples()];
    let outcome = process(&d, &preview, &img, &roi, &flat, &half, &mut out).unwrap();
    assert_eq!(outcome, Outcome { method: method::VNG4, approximate_zoom: true, camera_rgb: true });
    assert_eq!(<[f32; 4]>::try_from(&out[..4]).unwrap().map(f32::to_bits),
        [0.125f32, 0.125, 0.125, 0.0].map(f32::to_bits));
    // At scale 1 the same preview does take the full algorithm.
    let mut big_out = vec![0f32; 32 * 32 * 4];
    let big = Roi::new(0, 0, 32, 32);
    let big_in = vec![0.1f32; 32 * 32];
    assert!(process(&d, &preview, &img, &big, &big_in, &big, &mut big_out).is_ok());
    print!("");
}


