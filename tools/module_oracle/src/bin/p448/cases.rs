//! The three modules' capture paths.
//!
//! Each case in the plan becomes one or more fixtures here; every fixture names the tap
//! it recorded, the request that produced it and the numbers darktable itself returned.
//! Where a stage has no exported entry point the number comes from a transcription in
//! `c/p448_tap_replica.c`, and the fixture *carries the comparison*: the replica's own
//! output is required to equal the module's, so a transcription that drifts cannot
//! silently become the oracle (the `*_equals_module` flags, which `p448 validate` fails on).

use super::*;

/// The fixture directory of a case is written atomically: the capture stages every file
/// under a temporary name and only moves the whole set into place once the case has been
/// recorded. A child that dies partway through a case (darktable's own teardown is not
/// deterministic in a process that has driven several pieces) therefore leaves no
/// half-written case behind, and the driver's retry sees "nothing written" rather than a
/// truncated set that would look complete.
pub struct Cap<'a> {
    pub ext: &'a Ext,
    pub taps: &'a Taps,
    pub id: i32,
    pub module: &'a str,
    pub dir: PathBuf,
    pub stage: PathBuf,
    pub version: i32,
    pub backend: String,
    pub written: usize,
}

impl<'a> Cap<'a> {
    pub fn emit(
        &mut self,
        case: &str,
        tap: &str,
        note: &str,
        wh: (i32, i32),
        extra: String,
        files: Vec<(&str, Vec<u8>)>,
    ) {
        let f = Fix {
            module: self.module.to_string(),
            version: self.version,
            case: case.to_string(),
            tap: tap.to_string(),
            note: note.to_string(),
            backend: self.backend.clone(),
            in_wh: wh,
            out_wh: wh,
            extra,
        };
        write_fix(&self.stage, &f, &files);
        self.written += 1;
    }
    /// Move the staged case files into the fixture directory. Called once, after the
    /// whole case has been recorded.
    pub fn commit(&mut self) {
        let _ = fs::create_dir_all(&self.dir);
        if let Ok(rd) = fs::read_dir(&self.stage) {
            for e in rd.filter_map(|e| e.ok()) {
                let _ = fs::rename(e.path(), self.dir.join(e.file_name()));
            }
        }
    }
}

// ---------------- input patterns ----------------
/// One four-lane Lab pattern at w x h, in the shapes the plans name. Lane 3 is the mask
/// lane; the patterns that set it to a ramp make a module that copies it and a module that
/// overwrites it distinguishable in the output dump.
pub fn pattern(name: &str, w: i32, h: i32) -> (Vec<f32>, String) {
    let wu = w.max(1) as usize;
    let hu = h.max(1) as usize;
    let n = wu * hu;
    let mut px = vec![0f32; n * 4];
    let desc;
    match name {
        "constant" | "flat" => {
            for i in 0..n {
                px[4 * i] = 50.0;
                px[4 * i + 1] = 8.0;
                px[4 * i + 2] = -6.0;
                px[4 * i + 3] = (i % 9) as f32 / 8.0;
            }
            desc = "flat: L 50, a 8, b -6, lane 3 (i%9)/8".to_string();
        }
        "edge and center impulse" | "impulses" | "center/edge/corner impulses"
        | "center and corner impulses" => {
            for i in 0..n {
                px[4 * i] = 42.0;
                px[4 * i + 1] = -4.0;
                px[4 * i + 2] = 3.0;
                px[4 * i + 3] = (i % 9) as f32 / 8.0;
            }
            for (x, y) in [
                (wu / 2, hu / 2),
                (0, 0),
                (wu - 1, 0),
                (0, hu - 1),
                (wu - 1, hu - 1),
                (wu / 4, hu / 3),
            ] {
                if x < wu && y < hu {
                    let o = (y * wu + x) * 4;
                    px[o] = 92.0;
                    px[o + 1] = 100.0;
                    px[o + 2] = -100.0;
                }
            }
            desc = "flat 42/-4/3 with impulses at the centre, the corners and (w/4,h/3)".to_string();
        }
        "ramps" | "axis ramps" => {
            for y in 0..hu {
                for x in 0..wu {
                    let o = (y * wu + x) * 4;
                    px[o] = 100.0 * x as f32 / (wu.max(2) - 1) as f32;
                    px[o + 1] = 128.0 * (2.0 * y as f32 / (hu.max(2) - 1) as f32 - 1.0);
                    px[o + 2] = -64.0 + 128.0 * x as f32 / (wu.max(2) - 1) as f32;
                    px[o + 3] = ((x + 3 * y) % 9) as f32 / 8.0;
                }
            }
            desc = "L ramps along x, a along y, b along x; lane 3 (x+3y)%9/8".to_string();
        }
        "alternating chroma" => {
            for i in 0..n {
                px[4 * i] = 55.0;
                px[4 * i + 1] = if i % 2 == 0 { 60.0 } else { -60.0 };
                px[4 * i + 2] = if i % 2 == 0 { -60.0 } else { 60.0 };
                px[4 * i + 3] = (i % 9) as f32 / 8.0;
            }
            desc = "L 55 with a and b alternating +/-60".to_string();
        }
        "signed and HDR Lab" => {
            for i in 0..n {
                let t = i as f32 / n.max(1) as f32;
                px[4 * i] = -20.0 + 160.0 * t;
                px[4 * i + 1] = -140.0 + 280.0 * t;
                px[4 * i + 2] = 140.0 - 280.0 * t;
                px[4 * i + 3] = (i % 9) as f32 / 8.0;
            }
            desc = "L -20..140, a -140..140, b 140..-140: signed and HDR".to_string();
        }
        "varying lane 3" | "vary lane 3 only" => {
            for i in 0..n {
                px[4 * i] = 61.0;
                px[4 * i + 1] = 2.0;
                px[4 * i + 2] = -3.0;
                px[4 * i + 3] = (i % 17) as f32 / 16.0;
            }
            desc = "constant Lab with lane 3 a 17-step ramp".to_string();
        }
        "hard edge" | "hard vertical/horizontal steps" => {
            for y in 0..hu {
                for x in 0..wu {
                    let o = (y * wu + x) * 4;
                    px[o] = if x < wu / 2 { 22.0 } else { 78.0 };
                    px[o + 1] = if y < hu / 2 { 30.0 } else { -30.0 };
                    px[o + 2] = 0.0;
                    px[o + 3] = ((x + 3 * y) % 9) as f32 / 8.0;
                }
            }
            desc = "L 22/78 split at x=w/2, a +/-30 split at y=h/2".to_string();
        }
        "stripe" => {
            for i in 0..n {
                px[4 * i] = if (i / 3) % 2 == 0 { 30.0 } else { 70.0 };
                px[4 * i + 1] = 10.0;
                px[4 * i + 2] = -10.0;
                px[4 * i + 3] = (i % 9) as f32 / 8.0;
            }
            desc = "L 30/70 in runs of three pixels".to_string();
        }
        "checkerboard" => {
            for y in 0..hu {
                for x in 0..wu {
                    let o = (y * wu + x) * 4;
                    let on = (x + y) % 2 == 0;
                    px[o] = if on { 25.0 } else { 75.0 };
                    px[o + 1] = if on { 40.0 } else { -40.0 };
                    px[o + 2] = if on { -40.0 } else { 40.0 };
                    px[o + 3] = ((x + 3 * y) % 9) as f32 / 8.0;
                }
            }
            desc = "(x+y)%2 selecting L 25/75 and a/b +/-40".to_string();
        }
        "vary L only" => {
            for i in 0..n {
                px[4 * i] = 10.0 + 80.0 * (i % 23) as f32 / 22.0;
                px[4 * i + 1] = 0.0;
                px[4 * i + 2] = 0.0;
                px[4 * i + 3] = (i % 9) as f32 / 8.0;
            }
            desc = "chroma zero, L a 23-step ramp".to_string();
        }
        "vary a/b oppositely" => {
            for i in 0..n {
                let v = -90.0 + 180.0 * (i % 29) as f32 / 28.0;
                px[4 * i] = 50.0;
                px[4 * i + 1] = v;
                px[4 * i + 2] = -v;
                px[4 * i + 3] = (i % 9) as f32 / 8.0;
            }
            desc = "L 50, a = -b over a 29-step ramp".to_string();
        }
        "nonzero lane 3 with distinct output canary" => {
            for i in 0..n {
                px[4 * i] = 45.0 + 30.0 * (i % 13) as f32 / 12.0;
                px[4 * i + 1] = 12.0;
                px[4 * i + 2] = -8.0;
                // zero on purpose: a module that copies lane 3 keeps the zero, one that
                // writes it changes it, and out_values says which happened
                px[4 * i + 3] = 0.0;
            }
            desc = "lane 3 zeroed on purpose so a written lane is distinguishable".to_string();
        }
        other => {
            for i in 0..n {
                px[4 * i] = 50.0;
                px[4 * i + 1] = 8.0;
                px[4 * i + 2] = -6.0;
                px[4 * i + 3] = (i % 9) as f32 / 8.0;
            }
            desc = format!("unknown pattern {other:?}, captured as the flat pattern");
        }
    }
    (px, desc)
}

fn gauss_coeff_json(taps: &Taps, sigma: f32, order: i32) -> String {    let mut c = [0f32; 16];
    unsafe { (taps.g_coeff)(sigma, order, c.as_mut_ptr()) };
    format!(
        "{{\"sigma\": {}, \"alpha\": {}, \"e\": {}, \"e2\": {}, \"a0\": {}, \"a1\": {}, \"a2\": {}, \"a3\": {}, \
         \"b1\": {}, \"b2\": {}, \"coefp\": {}, \"coefn\": {}, \"order2_denominator_zero\": {}, \
         \"order0_denominator_zero\": {}, \"exp_underflowed\": {}}}",
        fbits(c[0]), fbits(c[1]), fbits(c[2]), fbits(c[3]), fbits(c[4]), fbits(c[5]), fbits(c[6]),
        fbits(c[7]), fbits(c[8]), fbits(c[9]), fbits(c[10]), fbits(c[11]),
        c[12] > 0.5, c[13] > 0.5, c[14] > 0.5
    )
}

/// The shipped Gaussian at this sigma and order with its vertical pass captured, under the
/// bounds the module would pass. Returns (vertical, final, allocation-failed).
fn gauss_run(
    taps: &Taps,
    px: &[f32],
    w: i32,
    h: i32,
    sigma: f32,
    order: i32,
    unbound: bool,
) -> (Vec<f32>, Vec<f32>, bool) {
    let n = px.len();
    let mut vert = vec![0f32; n];
    let mut out = vec![0f32; n];
    let (gmax, gmin) = if unbound {
        ([f32::MAX; 4], [-f32::MAX; 4])
    } else {
        ([100.0f32, 128.0, 128.0, 1.0], [0.0f32, -128.0, -128.0, 0.0])
    };
    let rc = unsafe {
        (taps.g_run)(
            px.as_ptr(),
            w,
            h,
            gmax.as_ptr(),
            gmin.as_ptr(),
            sigma,
            order,
            vert.as_mut_ptr(),
            out.as_mut_ptr(),
        )
    };
    if rc == 1 {
        (vec![], vec![], true)
    } else {
        (vert, out, false)
    }
}

// ---------------- shadhi ----------------
/// The v1..v5 blob layouts the plan's `versions` names, packed little-endian. A negative
/// radius is what makes v1..v4 migrate to BILATERAL, which is the behaviour the plan asks
/// to see; the distinct values in every other field prove each migration copies what the
/// dossier says it copies.
fn shadhi_blob(ver: i32, radius: f32) -> Option<Vec<u8>> {
    let order = 1.0; // GAUSSIAN_ONE: proves the order is carried, not defaulted
    let shadows = 40.0;
    let r1 = 5.0; // v1..v3's whitepoint slot
    let highlights = -60.0;
    let r2 = 0.5;
    let compress = 20.0;
    let scc = 90.0;
    let hcc = 10.0;
    let flags = 127i32;
    let low = 0.001;
    let algo = 1i32;
    let mut b = vec![];
    match ver {
        1 => b.extend(f32v(&[order, radius as f64, shadows, r1, highlights, r2, compress])),
        2 => b.extend(f32v(&[order, radius as f64, shadows, r1, highlights, r2, compress, scc, hcc])),
        3 | 4 | 5 => {
            b.extend(f32v(&[order, radius as f64, shadows, r1, highlights, r2, compress, scc, hcc]));
            b.extend(i32le(flags));
            if ver >= 4 {
                b.extend(f32v(&[low]));
            }
            if ver >= 5 {
                b.extend(i32le(algo));
            }
        }
        _ => return None,
    }
    Some(b)
}

pub fn capture_shadhi(cap: &mut Cap, c: &Case) -> Result<(), String> {
    let ext = cap.ext;
    let id = cap.id;
    let taps = cap.taps;
    let req = apply_scalars(ext, id, "shadhi", c)?;
    let cfg8 = frame(8, 4, 1.0, 1.0);

    match c.name.as_str() {
        "history-and-piece" => {
            let mut mig = vec![];
            let mut all: Vec<i64> = c.ints("versions");
            all.extend(c.ints("migrationReject"));
            for ver in all {
                let ver = ver as i32;
                let Some(blob) = shadhi_blob(ver, -100.0) else {
                    mig.push(format!(
                        "{{\"history_version\": {ver}, \"packable\": false, \"reason\": \"shadhi's legacy_params has no layout for this version, so there is no blob to pack and the callback rejects it through the framework\"}}"
                    ));
                    continue;
                };
                let mut out = vec![0u8; 4096];
                let mut info = [0f32; 4];
                let cm = cs("shadhi");
                let rc = unsafe {
                    (ext.legacy)(cm.as_ptr() as *const u8, blob.as_ptr(), blob.len() as i32, ver,
                                 out.as_mut_ptr(), out.len() as i32, info.as_mut_ptr())
                };
                if rc != 0 {
                    return Err(format!("legacy shadhi v{ver}: {}", last_error(ext)));
                }
                let (ret, nver, nsize) = (info[0] as i32, info[1] as i32, info[2] as i32);
                let migrated: Vec<u8> =
                    if ret == 0 && nsize > 0 { out[..nsize as usize].to_vec() } else { vec![] };
                let mut piece = "\"piece\": null".to_string();
                if !migrated.is_empty() {
                    let cm = cs("shadhi");
                    let rc = unsafe {
                        (ext.set_blob)(id, cm.as_ptr() as *const u8, migrated.as_ptr(), migrated.len() as i32)
                    };
                    if rc != 0 {
                        return Err(format!("install migrated v{ver}: {}", last_error(ext)));
                    }
                    piece = piece_json(ext, id, "shadhi", &cfg8)?;
                    // the migrated blob is also run: the conversion is the oracle, and the
                    // output proves the converted struct commits the way the legacy intent
                    // says. It gets its own fixture, so every file that carries a pixel
                    // buffer is a pixel fixture and nothing else.
                    let (px, _d) = pattern("ramps", 8, 4);
                    let o = run_process(ext, id, "shadhi", &px, 8, 4, 1.0, 1.0)?;
                    cap.emit(
                        &format!("history-and-piece__migrated-v{ver}"),
                        "the migrated v5 blob committed and run: process() on the converted params",
                        &c.note,
                        (8, 4),
                        format!(
                            "{{\"history_version\": {ver}, \"packed_size\": {}, \"packed_hex\": {}, \"return\": {ret}, \"new_version\": {nver}, \"new_size\": {nsize}, \"migrated_hex\": {}, {piece}, \
                             \"migrated_params\": {}}}",
                            blob.len(), quote(&hex(&blob)), quote(&hex(&migrated)),
                            params_json(&migrated, &[])
                        ),
                        vec![
                            ("in.f32", bytes_of(&px)),
                            ("out.f32", bytes_of(&o)),
                            ("migrated.bin", migrated.clone()),
                        ],
                    );
                }
                mig.push(format!(
                    "{{\"history_version\": {ver}, \"packed_size\": {}, \"packed_hex\": {}, \"return\": {ret}, \"new_version\": {nver}, \"new_size\": {nsize}, \"migrated_hex\": {}, {piece}}}",
                    blob.len(), quote(&hex(&blob)), quote(&hex(&migrated))
                ));
            }
            // the radius variants, on v4: that version preserves the whitepoint slot and the
            // low approximation, so the migration's radius handling is the only variable
            let mut rad = vec![];
            for &r in c.floats("radiusVariants").iter() {
                let Some(blob) = shadhi_blob(4, r) else { continue };
                let mut out = vec![0u8; 4096];
                let mut info = [0f32; 4];
                let cm = cs("shadhi");
                let rc = unsafe {
                    (ext.legacy)(cm.as_ptr() as *const u8, blob.as_ptr(), blob.len() as i32, 4,
                                 out.as_mut_ptr(), out.len() as i32, info.as_mut_ptr())
                };
                if rc != 0 || info[0] as i32 != 0 {
                    rad.push(format!(
                        "{{\"radius_in\": {}, \"legacy_return\": {}, \"error\": {}}}",
                        fbits(r), info[0] as i32, quote(&last_error(ext))
                    ));
                    continue;
                }
                let n = info[2] as i32;
                let cm = cs("shadhi");
                if unsafe { (ext.set_blob)(id, cm.as_ptr() as *const u8, out.as_ptr(), n) } != 0 {
                    return Err(format!("install radius {r}: {}", last_error(ext)));
                }
                let mut v = [0f32; 13];
                if unsafe { (ext.shadhi_piece)(id, &cfg8, v.as_mut_ptr(), 13) } != 0 {
                    return Err(format!("radius {r} piece: {}", last_error(ext)));
                }
                rad.push(format!(
                    "{{\"radius_in\": {}, \"radius_out\": {}, \"shadhi_algo\": {}, \"note\": {}}}",
                    fbits(r), fbits(v[1]), v[10] as i32,
                    quote("fabs((double)radius) is stored and `radius < 0` selects bilateral, so both signed zeros select gaussian (shadhi.c:196-197)")
                ));
            }
            let piece = piece_json(ext, id, "shadhi", &cfg8)?;
            cap.emit(
                "history-and-piece",
                "the module's own legacy_params() on the packed v1..v5 blobs, the radius sign variants, and the piece each migration commits",
                &c.note,
                (8, 4),
                format!(
                    "{{\"migrations\": [{}], \"radius_variants\": [{}], {piece}, \"history\": {}, \
                     \"size_table\": \"v1 28, v2 36, v3 40, v4 44, v5 48 bytes; each migration returns 0 with v5/48\", \
                     \"params\": {}, \
                     \"migration_fixtures\": \"each migrated blob also has its own fixture (history-and-piece__migrated-vN) carrying the blob, its input and the output it commits to, so a fixture that carries pixels carries nothing else\"}}",
                    mig.join(", "), rad.join(", "), history_json(ext, id, "shadhi"),
                    params_json(&read_params(ext, id, "shadhi"), &req)
                ),
                vec![],
            );
        }

        "recursive-gaussian" => {
            let flag = c.ints("flags").first().copied().unwrap_or(127);
            let mut n = 0usize;
            'outer: for &(w, h) in c.pairs("dimensions").iter().take(4) {
                for pname in c.strs("patterns").iter().take(2) {
                    let (px, pdesc) = pattern(pname, w, h);
                    for &r in c.floats("radius").iter().take(3) {
                        for &o in c.ints("orders").iter().take(3) {
                            set_param(ext, id, "shadhi", "order", o as f64)?;
                            set_param(ext, id, "shadhi", "radius", r as f64)?;
                            set_param(ext, id, "shadhi", "shadhi_algo", 0.0)?;
                            set_param(ext, id, "shadhi", "flags", flag as f64)?;
                            let cfg = frame(w, h, 1.0, 1.0);
                            let commit = do_commit(ext, id, "shadhi", &cfg)?;
                            let out = run_process(ext, id, "shadhi", &px, w, h, 1.0, 1.0)?;
                            let piece = piece_json(ext, id, "shadhi", &cfg)?;
                            let sigma = f32::max(0.1, r);
                            let coef = gauss_coeff_json(taps, sigma, o as i32);
                            let (vert, gblur, failed) =
                                gauss_run(taps, &px, w, h, sigma, o as i32, (flag & 64) != 0);
                            let roi = do_roi(ext, id, "shadhi", &cfg, 0)?;
                            cap.emit(
                                &format!("recursive-gaussian__{}_r{}_order{}", tag_of(pname), scale_tag(r), o),
                                "module process() with the shipped recursive Gaussian's coefficients and vertical pass",
                                &c.note,
                                (w, h),
                                format!(
                                    "{{\"pattern\": {}, \"sigma\": {}, \"order\": {}, \"flags\": {flag}, \"gaussian_allocation_failed\": {failed}, \
                                     \"coefficients\": {coef}, {piece}, \"roi\": {}, \"tiling\": {}, \
                                     \"commit\": {{\"enabled\": {}, \"process_cl_ready\": {}, \"colors\": {}, \"in_cst\": {}, \"out_cst\": {}}}, \
                                     \"lane3_note\": \"the Gaussian route's lane 3 comes from the blur itself, so out.f32 lane 3 is the blurred lane 3, while the mixing loop writes only L, a and b (shadhi.c:489)\"}}",
                                    quote(&pdesc), fbits(sigma), o, roi_json(&roi),
                                    tiling_json(ext, id, "shadhi", &cfg), commit.enabled,
                                    commit.cl_ready, commit.colors, commit.in_cst, commit.out_cst
                                ),
                                vec![
                                    ("in.f32", bytes_of(&px)),
                                    ("out.f32", bytes_of(&out)),
                                    ("gauss.vert.f32", bytes_of(&vert)),
                                    ("gauss.blur.f32", bytes_of(&gblur)),
                                ],
                            );
                            n += 1;
                            if n >= 12 {
                                break 'outer;
                            }
                        }
                    }
                }
            }
            // the ROI scale axis: sigma is radius * roi_in.scale / iscale
            for &rs in c.floats("roiScales").iter().take(4) {
                for &isc in c.floats("iscales").iter().take(2) {
                    let (w, h) = (33, 17);
                    let (px, pdesc) = pattern("ramps", w, h);
                    set_param(ext, id, "shadhi", "order", 0.0)?;
                    set_param(ext, id, "shadhi", "radius", 100.0)?;
                    set_param(ext, id, "shadhi", "shadhi_algo", 0.0)?;
                    set_param(ext, id, "shadhi", "flags", flag as f64)?;
                    let cfg = frame(w, h, rs, isc);
                    let out = run_process(ext, id, "shadhi", &px, w, h, rs, isc)?;
                    let sigma = 100.0 * rs / isc;
                    let coef = gauss_coeff_json(taps, sigma, 0);
                    let (vert, gblur, _) = gauss_run(taps, &px, w, h, sigma, 0, (flag & 64) != 0);
                    let roi = do_roi(ext, id, "shadhi", &cfg, 0)?;
                    cap.emit(
                        &format!("recursive-gaussian__roi{}_iscale{}", scale_tag(rs), scale_tag(isc)),
                        "module process() at a ROI scale, with the sigma that scale produces and the shipped blur at that sigma",
                        &c.note,
                        (w, h),
                        format!(
                            "{{\"pattern\": {}, \"roi_scale\": {}, \"iscale\": {}, \"sigma\": {}, \"coefficients\": {coef}, \"roi\": {}, \
                             \"sigma_rule\": \"sigma is radius * roi_in.scale / iscale, with radius first clamped to at least 0.1 (shadhi.c:354-355)\"}}",
                            quote(&pdesc), fbits(rs), fbits(isc), fbits(sigma), roi_json(&roi)
                        ),
                        vec![
                            ("in.f32", bytes_of(&px)),
                            ("out.f32", bytes_of(&out)),
                            ("gauss.vert.f32", bytes_of(&vert)),
                            ("gauss.blur.f32", bytes_of(&gblur)),
                        ],
                    );
                }
            }
        }

        "bilateral-base" => {
            let pats = c.strs("patterns");
            // The three extents the run can present. (1,9) is included: the module's own
            // grid clamps to at least four cells on each axis and the shipped line passes
            // stay inside the slice buffer there, which was measured before this case was
            // made a fixture - the earlier crash at this extent was the harness's own
            // piece-buffer over-read, not the module's indexing.
            let dims = [(33i32, 17i32), (8, 8), (1, 9)];
            for (di, &(w, h)) in dims.iter().enumerate() {
                let pname = pats.get(di % pats.len().max(1)).cloned().unwrap_or_else(|| "ramps".into());
                let (px, pdesc) = pattern(&pname, w, h);
                for &r in c.floats("radius").iter().take(3) {
                    set_param(ext, id, "shadhi", "shadhi_algo", 1.0)?;
                    set_param(ext, id, "shadhi", "radius", r as f64)?;
                    let cfg = frame(w, h, 1.0, 1.0);
                    let commit = do_commit(ext, id, "shadhi", &cfg)?;
                    let out = run_process(ext, id, "shadhi", &px, w, h, 1.0, 1.0)?;
                    let piece = piece_json(ext, id, "shadhi", &cfg)?;
                    let sigma = f32::max(0.1, r);
                    let mut gi = [0f32; 16];
                    unsafe { (taps.grid)(w, h, sigma, 100.0, gi.as_mut_ptr(), 16) };
                    let cells = gi[11].max(1.0) as usize;
                    let mut gs = vec![0f32; cells];
                    let mut gx = vec![0f32; cells];
                    let mut gy = vec![0f32; cells];
                    let mut gz = vec![0f32; cells];
                    let mut si = [0f32; 16];
                    let rc = unsafe {
                        (taps.b_stages)(
                            px.as_ptr(), w, h, sigma, 100.0, gs.as_mut_ptr(), gx.as_mut_ptr(),
                            gy.as_mut_ptr(), gz.as_mut_ptr(), cells, si.as_mut_ptr(), 16,
                        )
                    };
                    let mut files: Vec<(&str, Vec<u8>)> =
                        vec![("in.f32", bytes_of(&px)), ("out.f32", bytes_of(&out))];
                    let grid = if rc == 0 && si[0] > 1.5 {
                        files.push(("grid.splat.f32", bytes_of(&gs)));
                        files.push(("grid.x.f32", bytes_of(&gx)));
                        files.push(("grid.y.f32", bytes_of(&gy)));
                        files.push(("grid.z.f32", bytes_of(&gz)));
                        format!(
                            "{{\"size_xyz\": [{}, {}, {}], \"cells\": {cells}, \"cells_with_slices\": {}, \"sigma_s\": {}, \"sigma_s_inv\": {}, \"sigma_r\": {}, \"sigma_r_inv\": {}, \"slices\": {}, \"sliceheight\": {}, \"slicerows\": {}}}",
                            gi[0] as i32, gi[1] as i32, gi[2] as i32, gi[12] as usize,
                            fbits(gi[6]), fbits(gi[7]), fbits(gi[9]), fbits(gi[10]),
                            gi[13] as i32, gi[14] as i32, gi[15] as i32
                        )
                    } else {
                        format!(
                            "{{\"stage_status\": {rc}, \"size_xyz\": [{}, {}, {}]}}",
                            gi[0] as i32, gi[1] as i32, gi[2] as i32
                        )
                    };
                    cap.emit(
                        &format!("bilateral-base__r{}_{}x{}", scale_tag(r), w, h),
                        "module process() with the bilateral base layer, plus the grid after splat, X, Y and the Z derivative",
                        &c.note,
                        (w, h),
                        format!(
                            "{{\"pattern\": {}, \"requested_sigma_s\": {}, \"fixed_sigma_r\": 100, \"detail\": -1, \"grid\": {grid}, {piece}, \
                             \"commit\": {{\"enabled\": {}, \"process_cl_ready\": {}, \"tiling\": {}}}, \
                             \"mask_note\": \"flag bit 128 changes the mixing only, and only in this algorithm (shadhi.c:366-367); the base layer itself is untouched, which the grid dumps show\"}}",
                            quote(&pdesc), fbits(sigma), commit.enabled, commit.cl_ready,
                            tiling_json(ext, id, "shadhi", &cfg)
                        ),
                        files,
                    );
                }
            }
        }

        "compression-overlay" => {
            let (w, h) = (33, 17);
            let (px, pdesc) = pattern("signed and HDR Lab", w, h);
            let sliders = c.floats("highlightAndShadowSlider");
            let wps = c.floats("whitepoint");
            let comps = c.floats("compress");
            let low = c.floats("low_approximation").first().copied().unwrap_or(1e-6);
            let mut n = 0usize;
            'outer: for &algo in c.ints("algorithms").iter().take(2) {
                for &s in sliders.iter() {
                    for &wp in wps.iter().take(2) {
                        for &comp in comps.iter().take(2) {
                            set_param(ext, id, "shadhi", "shadhi_algo", algo as f64)?;
                            set_param(ext, id, "shadhi", "shadows", s as f64)?;
                            set_param(ext, id, "shadhi", "highlights", s as f64)?;
                            set_param(ext, id, "shadhi", "whitepoint", wp as f64)?;
                            set_param(ext, id, "shadhi", "compress", comp as f64)?;
                            set_param(ext, id, "shadhi", "low_approximation", low as f64)?;
                            set_param(ext, id, "shadhi", "flags", 127.0)?;
                            let cfg = frame(w, h, 1.0, 1.0);
                            let commit = do_commit(ext, id, "shadhi", &cfg)?;
                            let out = run_process(ext, id, "shadhi", &px, w, h, 1.0, 1.0)?;
                            let piece = piece_json(ext, id, "shadhi", &cfg)?;
                            // the blur the module itself used, then the mixing replica on it:
                            // the replica must equal the module bit for bit, which is what
                            // proves the transcribed loop
                            let blur = if algo == 0 {
                                gauss_run(taps, &px, w, h, 100.0, 0, true).1
                            } else {
                                let mut b = vec![0f32; px.len()];
                                let mut si = [0f32; 4];
                                unsafe {
                                    (taps.b_shipped)(
                                        px.as_ptr(), w, h, 100.0, 100.0, -1.0, std::ptr::null_mut(),
                                        b.as_mut_ptr(), 0, si.as_mut_ptr(), 4,
                                    )
                                };
                                b
                            };
                            if blur.is_empty() {
                                return Err("the blur tap failed for a compression-overlay case".into());
                            }
                            let params = [
                                rd_f32(&commit.bytes, 4),
                                rd_f32(&commit.bytes, 8),
                                rd_f32(&commit.bytes, 12),
                                rd_f32(&commit.bytes, 16),
                                rd_f32(&commit.bytes, 20),
                                rd_f32(&commit.bytes, 24),
                                rd_f32(&commit.bytes, 28),
                                rd_u32(&commit.bytes, 32) as f32,
                                rd_f32(&commit.bytes, 36),
                                rd_i32(&commit.bytes, 40) as f32,
                            ];
                            let probe: Vec<i32> = vec![0, 1, w / 2, w * h / 2, w * h - 1];
                            let mut mixp = vec![0f32; px.len()];
                            let mut trace = vec![0f32; probe.len() * 8 * 12];
                            let mut mi = [0f32; 12];
                            let rc = unsafe {
                                (taps.mix)(
                                    px.as_ptr(), blur.as_ptr(), w, h, params.as_ptr(),
                                    mixp.as_mut_ptr(), probe.as_ptr(), probe.len() as i32,
                                    trace.as_mut_ptr(), mi.as_mut_ptr(), 12,
                                )
                            };
                            let mut same = rc == 0;
                            if rc == 0 {
                                for i in 0..out.len() {
                                    if out[i].to_bits() != mixp[i].to_bits() {
                                        same = false;
                                        break;
                                    }
                                }
                            }
                            let trace_rows: Vec<String> = probe
                                .iter()
                                .enumerate()
                                .map(|(pi, p)| {
                                    let chunks: Vec<String> = (0..8)
                                        .filter_map(|k| {
                                            let b = pi * 96 + k * 12;
                                            if trace[b + 6] == 0.0 && trace[b + 3] == 0.0 {
                                                return None;
                                            }
                                            Some(format!(
                                                "{{\"pass\": \"{}\", \"chunk\": {}, \"la\": {}, \"lb\": {}, \"lref\": {}, \"href\": {}, \"chunk_value\": {}, \"optrans\": {}, \"la_before_overlay\": {}, \"la_after_clamp\": {}, \"chroma_factor\": {}, \"a_after_chroma\": {}}}",
                                                if trace[b] < 0.5 { "highlights" } else { "shadows" },
                                                trace[b + 1] as i32,
                                                fbits(trace[b + 2]), fbits(trace[b + 3]),
                                                fbits(trace[b + 4]), fbits(trace[b + 5]),
                                                fbits(trace[b + 6]), fbits(trace[b + 7]),
                                                fbits(trace[b + 8]), fbits(trace[b + 9]),
                                                fbits(trace[b + 10]), fbits(trace[b + 11])
                                            ))
                                        })
                                        .collect();
                                    format!("{{\"pixel\": {p}, \"chunks\": [{}]}}", chunks.join(", "))
                                })
                                .collect();
                            cap.emit(
                                &format!("compression-overlay__algo{algo}_slider{}_wp{}_comp{}",
                                         scale_tag(s), scale_tag(wp), scale_tag(comp)),
                                "module process() with the mixing loop's per-chunk intermediates; the replica is required to equal the module",
                                &c.note,
                                (w, h),
                                format!(
                                    "{{\"pattern\": {}, \"algorithm\": {algo}, \"slider\": {}, \"whitepoint\": {}, \"compress\": {}, \
                                     \"replica_equals_module\": {same}, \"replica_rc\": {rc}, \
                                     \"derived\": {{\"shadows\": {}, \"highlights\": {}, \"whitepoint\": {}, \"compress\": {}, \"shadows_ccorrect\": {}, \"highlights_ccorrect\": {}, \"unbound_mask\": {}, \"flags\": {}}}, \
                                     {piece}, \"trace\": [{}], \
                                     \"shadow_flag_note\": \"the shadow pass reads the *highlight* L bit, as the source does (shadhi.c:461)\"}}",
                                    quote(&pdesc), fbits(s), fbits(wp), fbits(comp),
                                    fbits(mi[1]), fbits(mi[2]), fbits(mi[3]), fbits(mi[4]),
                                    fbits(mi[5]), fbits(mi[6]), mi[7] as i32,
                                    rd_u32(&commit.bytes, 32), trace_rows.join(", ")
                                ),
                                vec![
                                    ("in.f32", bytes_of(&px)),
                                    ("out.f32", bytes_of(&out)),
                                    ("blur.f32", bytes_of(&blur)),
                                ],
                            );
                            n += 1;
                            if n >= 20 {
                                break 'outer;
                            }
                        }
                    }
                }
            }
            // the flag matrix: every low-six-bit combination, each its own capture. Both
            // strengths are at full magnitude, so four chunks run per pass and every unbound
            // bit is observable.
            for flags in 0u32..64 {
                set_param(ext, id, "shadhi", "shadhi_algo", 0.0)?;
                set_param(ext, id, "shadhi", "flags", flags as f64)?;
                set_param(ext, id, "shadhi", "shadows", 100.0)?;
                set_param(ext, id, "shadhi", "highlights", -100.0)?;
                let cfg = frame(w, h, 1.0, 1.0);
                let commit = do_commit(ext, id, "shadhi", &cfg)?;
                let out = run_process(ext, id, "shadhi", &px, w, h, 1.0, 1.0)?;
                cap.emit(
                    &format!("compression-overlay__flags{flags:02}"),
                    "the flag matrix: one capture per low-six-bit combination, module process() only",
                    &c.note,
                    (w, h),
                    format!(
                        "{{\"flags\": {flags}, \"committed_flags\": {}, \"bits\": {{\"shadows_l\": {}, \"shadows_a\": {}, \"shadows_b\": {}, \"highlights_l\": {}, \"highlights_a\": {}, \"highlights_b\": {}}}, \"pattern\": {}}}",
                        rd_u32(&commit.bytes, 32),
                        flags & 1 != 0, flags & 2 != 0, flags & 4 != 0,
                        flags & 8 != 0, flags & 16 != 0, flags & 32 != 0,
                        quote(&pdesc)
                    ),
                    vec![("in.f32", bytes_of(&px)), ("out.f32", bytes_of(&out))],
                );
            }
        }

        "roi-device-and-tiling" => {
            let (w, h) = (33, 17);
            let (px, pdesc) = pattern("hard edge", w, h);
            for &algo in c.ints("algorithms").iter().take(2) {
                set_param(ext, id, "shadhi", "shadhi_algo", algo as f64)?;
                for &rs in c.floats("roiScales").iter() {
                    for &isc in c.floats("iscales").iter().take(2) {
                        let cfg = frame(w, h, rs, isc);
                        let roi = do_roi(ext, id, "shadhi", &cfg, 0)?;
                        let tiling = tiling_json(ext, id, "shadhi", &cfg);
                        let out = run_process(ext, id, "shadhi", &px, w, h, rs, isc)?;
                        let piece = piece_json(ext, id, "shadhi", &cfg)?;
                        let lane3: Vec<String> = (0..(w * h) as usize)
                            .step_by(((w * h) / 8).max(1) as usize)
                            .map(|i| format!("{{\"px\": {i}, \"lane3\": {}}}", fbits(out[4 * i + 3])))
                            .collect();
                        let sigma = f32::max(0.1, 100.0) * rs / isc;
                        cap.emit(
                            &format!("roi-device-and-tiling__algo{algo}_roi{}_iscale{}",
                                     scale_tag(rs), scale_tag(isc)),
                            "the module's ROI callbacks and tiling_callback, then process() at that ROI scale",
                            &c.note,
                            (w, h),
                            format!(
                                "{{\"pattern\": {}, \"algorithm\": {algo}, \"roi\": {}, \"tiling\": {tiling}, \
                                 \"overlap_note\": \"overlap is ceilf(4*sigma) for both algorithms, before any grid adjustment (shadhi.c:620)\", \
                                 \"sigma_at_this_scale\": {}, \"lane3_samples\": [{}], {piece}}}",
                                quote(&pdesc), roi_json(&roi), fbits(sigma), lane3.join(", ")
                            ),
                            vec![("in.f32", bytes_of(&px)), ("out.f32", bytes_of(&out))],
                        );
                    }
                }
            }
            // the halo axis: the same rectangle from halo-padded runs, full frame as oracle
            for halo in [0i32, 4, 8] {
                let (fw, fh) = (33, 17);
                let (full, _) = pattern("hard edge", fw, fh);
                let (tx, ty, tw, th) = (10i32, 6i32, 12i32, 8i32);
                // the halo window is a rectangle, so its extent is measured from its own
                // origin: a height of ty+th+halo would run past the frame whenever the
                // origin is not zero
                let hx = (tx - halo).max(0);
                let hy = (ty - halo).max(0);
                let hw = (tx + tw + halo).min(fw) - hx;
                let hh = (ty + th + halo).min(fh) - hy;
                let mut buf = vec![0f32; (hw * hh * 4) as usize];
                for j in 0..hh {
                    for i in 0..hw {
                        let s = (((hy + j) * fw) + hx + i) as usize * 4;
                        let d = ((j * hw) + i) as usize * 4;
                        buf[d..d + 4].copy_from_slice(&full[s..s + 4]);
                    }
                }
                set_param(ext, id, "shadhi", "shadhi_algo", 0.0)?;
                let fout = run_process(ext, id, "shadhi", &full, fw, fh, 1.0, 1.0)?;
                let tout = run_process(ext, id, "shadhi", &buf, hw, hh, 1.0, 1.0)?;
                let mut worst = 0f32;
                let mut same = true;
                for j in 0..th {
                    for i in 0..tw {
                        let a = ((ty + j) * fw + tx + i) as usize * 4;
                        let b = ((ty - hy + j) * hw + (tx - hx + i)) as usize * 4;
                        for ch in 0..3 {
                            let d = (tout[b + ch] - fout[a + ch]).abs();
                            if d > worst {
                                worst = d;
                            }
                            if tout[b + ch].to_bits() != fout[a + ch].to_bits() {
                                same = false;
                            }
                        }
                    }
                }
                cap.emit(
                    &format!("roi-device-and-tiling__halo{halo}"),
                    "the same output rectangle from a halo-padded run, with the full-frame output as the oracle",
                    &c.note,
                    (hw, hh),
                    format!(
                        "{{\"halo\": {halo}, \"input_wh\": [{hw}, {hh}], \"tile\": {{\"x\": {tx}, \"y\": {ty}, \"w\": {tw}, \"h\": {th}}}, \
                         \"max_abs\": {}, \"rgb_bitwise_equal\": {same}, \
                         \"note\": \"the recursive Gaussian re-seeds its IIR state at the boundary of the buffer it is given (gaussian.c:373-410), so a padded run is not the full frame's result; this is the measured difference, not a tolerance\"}}",
                        fbits(worst)
                    ),
                    vec![
                        ("in.f32", bytes_of(&buf)),
                        ("out.f32", bytes_of(&tout)),
                        ("full.f32", bytes_of(&fout)),
                    ],
                );
            }
            // lane 3 after the module, and the device readiness the commit derives
            set_param(ext, id, "shadhi", "shadhi_algo", 1.0)?;
            let cfg = frame(17, 9, 1.0, 1.0);
            let commit = do_commit(ext, id, "shadhi", &cfg)?;
            cap.emit(
                "roi-device-and-tiling__device",
                "what commit makes of the device readiness flag for the bilateral algorithm, with the runtime's own state",
                &c.note,
                (17, 9),
                format!(
                    "{{\"algorithm\": 1, \"process_cl_ready\": {}, \"tiling\": {}, \"device\": {}, \"opencl\": {}, \
                     \"note\": \"the bilateral algorithm clears CL readiness when the device avoids 32-bit atomics (shadhi.c:642-646); the runtime state is recorded so a CPU-only capture can never be mistaken for a device one\", \
                     \"skipped_reason\": {}}}",
                    commit.cl_ready,
                    tiling_json(ext, id, "shadhi", &cfg),
                    quote(&device_string(ext)),
                    opencl_json(ext),
                    quote(if opencl_state(ext).2 == 0 {
                        "no OpenCL device was visible in this process, so the device half of this case could not be captured; the CPU record of the flags and the runtime state is what is here"
                    } else {
                        "the device half runs in the opencl pass, in its own process with the runtime up"
                    })
                ),
                vec![],
            );
        }

        "isolated-input-and-failures" => {
            let (w, h) = (8, 4);
            let (px, _) = pattern("ramps", w, h);
            // every probe records the module's output on the probe's own input, so a
            // fixture that has a buffer always has a descriptor for it
            let baseline = run_process(ext, id, "shadhi", &px, w, h, 1.0, 1.0)?;
            let mut summary = vec![];
            for probe in c.strs("probes") {
                let status: String;
                let mut extra = String::new();
                let mut out = baseline.clone();
                let mut pin = px.clone();
                if probe.contains("nonfinite") {
                    pin[0] = f32::NAN;
                    pin[4] = f32::INFINITY;
                    pin[8] = f32::NEG_INFINITY;
                    pin[12] = -0.0;
                    match run_process(ext, id, "shadhi", &pin, w, h, 1.0, 1.0) {
                        Ok(o) => {
                            out = o;
                            status = "ran with NaN, +Inf, -Inf and -0 in the first four pixels".into();
                            extra = format!("\"output_values\": {}", classify(&out));
                        }
                        Err(e) => {
                            status = format!("process failed: {e}");
                            out = baseline.clone();
                            pin = px.clone();
                        }
                    }
                } else if probe.contains("ROI scale") {
                    let mut rows = vec![];
                    for s in [0.0f32, f32::NAN, f32::INFINITY, -1.0] {
                        let cfg = frame(w, h, s, 1.0);
                        match do_roi(ext, id, "shadhi", &cfg, 0) {
                            Ok(i) => rows.push(format!("{{\"scale\": {}, \"roi\": {}}}", fbits(s), roi_json(&i))),
                            Err(e) => rows.push(format!("{{\"scale\": {}, \"error\": {}}}", fbits(s), quote(&e))),
                        }
                    }
                    status = "the ROI callbacks at 0, NaN, +Inf and -1".into();
                    extra = format!("\"roi_at_scales\": [{}]", rows.join(", "));
                } else if probe.contains("sigma") {
                    let mut rows = vec![];
                    for s in [f32::MAX, 1.0e30f32, -1.0f32, f32::NAN] {
                        let _ = set_param(ext, id, "shadhi", "radius", s as f64);
                        let cfg = frame(w, h, 1.0, 1.0);
                        match do_commit(ext, id, "shadhi", &cfg) {
                            Ok(cm) => {
                                let sigma = f32::max(0.1, s);
                                rows.push(format!(
                                    "{{\"radius_in\": {}, \"committed_radius\": {}, \"sigma_used\": {}, \"coefficients\": {}}}",
                                    fbits(s), fbits(rd_f32(&cm.bytes, 4)), fbits(sigma),
                                    gauss_coeff_json(taps, sigma, 0)
                                ));
                            }
                            Err(e) => rows.push(format!("{{\"radius_in\": {}, \"error\": {}}}", fbits(s), quote(&e))),
                        }
                    }
                    status = "radius at f32::MAX, 1e30, -1 and NaN: the clamps and the coefficients they produce".into();
                    extra = format!("\"sigma_probes\": [{}]", rows.join(", "));
                } else if probe.contains("missing fourth input lane") {
                    // the module's own format guard needs a descriptor whose channel count
                    // is three; the direct path presents the piece's own, so the guard is
                    // recorded through the module's status text and the probe is marked as
                    // not reachable rather than approximated
                    status = format!(
                        "probe {probe:?} needs a three-channel input descriptor, which the direct path cannot present: it hands the module the piece's own channels (four for this module), so the guard's copy branch is unreachable here. The dossier's description of that branch stands on the source; it is not captured"
                    );
                } else {
                    status = format!("probe {probe:?} cannot be driven on a caller buffer through this harness; recorded as not captured rather than approximated");
                }
                summary.push(format!("{{\"probe\": {}, \"status\": {}}}", quote(&probe), quote(&status)));
                let extra = if extra.is_empty() {
                    format!("\"output_values\": {}", classify(&out))
                } else {
                    format!("{extra}, \"output_values\": {}", classify(&out))
                };
                cap.emit(
                    &format!("isolated-input-and-failures__{}", tag_of(&probe)),
                    "one probe in its own process, with the module's own status and output as the record",
                    &c.note,
                    (w, h),
                    format!("{{\"probe\": {}, \"status\": {}, {extra}}}", quote(&probe), quote(&status)),
                    vec![("in.f32", bytes_of(&pin)), ("out.f32", bytes_of(&out))],
                );
            }
            cap.emit(
                "isolated-input-and-failures__summary",
                "the probe list with each probe's own status",
                &c.note,
                (w, h),
                format!("{{\"probes\": [{}]}}", summary.join(", ")),
                vec![],
            );
        }

        other => return Err(format!("case {other} has no capture path in p448")),
    }
    Ok(())
}

// ---------------- bilat ----------------
fn bilat_blob(ver: i32, mode: u32) -> Option<Vec<u8>> {
    let (sr, ss, det) = (0.5f64, 50.0f64, 0.25f64);
    let mut b = vec![];
    match ver {
        1 => b.extend(f32v(&[sr, ss, det])),
        2 => {
            b.extend(i32le(mode as i32));
            b.extend(f32v(&[sr, ss, det]));
        }
        3 => {
            b.extend(i32le(mode as i32));
            b.extend(f32v(&[sr, ss, det, 0.5]));
        }
        _ => return None,
    }
    Some(b)
}

pub fn capture_bilat(cap: &mut Cap, c: &Case) -> Result<(), String> {
    let ext = cap.ext;
    let id = cap.id;
    let taps = cap.taps;
    let req = apply_scalars(ext, id, "bilat", c)?;

    match c.name.as_str() {
        "history-and-commit" => {
            let mut mig = vec![];
            for ver in [1i32, 2, 3, 0, 4] {
                let Some(blob) = bilat_blob(ver, 1) else {
                    mig.push(format!(
                        "{{\"history_version\": {ver}, \"packable\": false, \"reason\": \"bilat's legacy_params has no layout for this version (v1 is 12 bytes, v2 16, v3 20), so the framework drops the row\"}}"
                    ));
                    continue;
                };
                let mut out = vec![0u8; 256];
                let mut info = [0f32; 4];
                let cm = cs("bilat");
                let rc = unsafe {
                    (ext.legacy)(cm.as_ptr() as *const u8, blob.as_ptr(), blob.len() as i32, ver,
                                 out.as_mut_ptr(), out.len() as i32, info.as_mut_ptr())
                };
                if rc != 0 {
                    return Err(format!("legacy bilat v{ver}: {}", last_error(ext)));
                }
                let (ret, nver, nsize) = (info[0] as i32, info[1] as i32, info[2] as i32);
                let migrated: Vec<u8> =
                    if ret == 0 && nsize > 0 { out[..nsize as usize].to_vec() } else { vec![] };
                let mut piece = "\"piece\": null".to_string();
                if !migrated.is_empty() {
                    let cm = cs("bilat");
                    let rc = unsafe {
                        (ext.set_blob)(id, cm.as_ptr() as *const u8, migrated.as_ptr(), migrated.len() as i32)
                    };
                    if rc != 0 {
                        return Err(format!("install migrated bilat v{ver}: {}", last_error(ext)));
                    }
                    piece = piece_json(ext, id, "bilat", &frame(16, 8, 1.0, 1.0))?;
                    // the migrated blob is run in its own fixture, so the conversion is
                    // proved by the pixels it commits to rather than by the bytes alone
                    let (px, _d) = pattern("ramps", 16, 8);
                    let o = run_process(ext, id, "bilat", &px, 16, 8, 1.0, 1.0)?;
                    cap.emit(
                        &format!("history-and-commit__migrated-v{ver}"),
                        "the migrated v3 blob committed and run: process() on the converted params",
                        &c.note,
                        (16, 8),
                        format!(
                            "{{\"history_version\": {ver}, \"packed_size\": {}, \"packed_hex\": {}, \"return\": {ret}, \"new_version\": {nver}, \"new_size\": {nsize}, {piece}}}",
                            blob.len(), quote(&hex(&blob))
                        ),
                        vec![
                            ("in.f32", bytes_of(&px)),
                            ("out.f32", bytes_of(&o)),
                            ("migrated.bin", migrated.clone()),
                        ],
                    );
                }
                mig.push(format!(
                    "{{\"history_version\": {ver}, \"packed_size\": {}, \"packed_hex\": {}, \"return\": {ret}, \"new_version\": {nver}, \"new_size\": {nsize}, \"migrated_hex\": {}, {piece}}}",
                    blob.len(), quote(&hex(&blob)), quote(&hex(&migrated))
                ));
            }
            // v1 forces mode 0 and v2 retains its own: both are visible in the piece
            let mut mode_rows = vec![];
            for m in c.ints("modes") {
                for ver in [1i32, 2] {
                    let Some(blob) = bilat_blob(ver, m as u32) else { continue };
                    let mut out = vec![0u8; 256];
                    let mut info = [0f32; 4];
                    let cm = cs("bilat");
                    let rc = unsafe {
                        (ext.legacy)(cm.as_ptr() as *const u8, blob.as_ptr(), blob.len() as i32, ver,
                                     out.as_mut_ptr(), out.len() as i32, info.as_mut_ptr())
                    };
                    if rc != 0 || info[0] as i32 != 0 {
                        continue;
                    }
                    let n = info[2] as i32;
                    let cfg = frame(16, 8, 1.0, 1.0);
                    let cm = cs("bilat");
                    if unsafe { (ext.set_blob)(id, cm.as_ptr() as *const u8, out.as_ptr(), n) } != 0 {
                        return Err(format!("install mode {m} v{ver}: {}", last_error(ext)));
                    }
                    let commit = do_commit(ext, id, "bilat", &cfg)?;
                    let mut v = [0f32; 7];
                    unsafe { (ext.bilat_piece)(id, &cfg, v.as_mut_ptr(), 7) };
                    mode_rows.push(format!(
                        "{{\"packed_mode\": {m}, \"source_version\": {ver}, \"committed_mode\": {}, \"midtone\": {}, \"process_cl_ready\": {}, \"process_tiling_ready\": {}, \"note\": \"v1 forces mode 0 and both versions set midtone to 0.2f (bilat.c:126-172)\"}}",
                        v[0] as i32, fbits(v[4]), commit.cl_ready, v[6] > 0.5
                    ));
                }
            }
            let mut preset_rows = vec![];
            for name in c.strs("presets") {
                let mut blob = vec![0u8; 20];
                let mut info = [0f32; 3];
                let cm = cs("bilat");
                let cn = cs(&name);
                let rc = unsafe {
                    (ext.preset)(cm.as_ptr() as *const u8, cn.as_ptr() as *const u8, blob.as_mut_ptr(),
                                 20, info.as_mut_ptr(), 3)
                };
                if rc < 0 {
                    preset_rows.push(format!(
                        "{{\"preset\": {}, \"found\": false, \"reason\": {}}}",
                        quote(&name), quote(&last_error(ext))
                    ));
                    continue;
                }
                preset_rows.push(format!(
                    "{{\"preset\": {}, \"found\": true, \"enabled\": {}, \"op_version\": {}, \"mode\": {}, \"sigma_r\": {}, \"sigma_s\": {}, \"detail\": {}, \"midtone\": {}, \"params_hex\": {}}}",
                    quote(&name), info[1] > 0.5, info[2] as i32,
                    rd_i32(&blob, 0), fbits(rd_f32(&blob, 4)), fbits(rd_f32(&blob, 8)),
                    fbits(rd_f32(&blob, 12)), fbits(rd_f32(&blob, 16)), quote(&hex(&blob))
                ));
            }
            let piece = piece_json(ext, id, "bilat", &frame(16, 8, 1.0, 1.0))?;
            cap.emit(
                "history-and-commit",
                "the module's own legacy_params() on the packed v1/v2 blobs, the mode retention rule, and the built-in presets read from the preset table",
                &c.note,
                (16, 8),
                format!(
                    "{{\"migrations\": [{}], \"mode_retention\": [{}], {piece}, \
                     \"presets_in_table\": {}, \"built_in_presets\": [{}], \"history\": {}, \"params\": {}, \
                     \"migration_fixtures\": \"each migrated blob also has its own fixture (history-and-commit__migrated-vN) carrying the blob, its input and the output it commits to\"}}",
                    mig.join(", "), mode_rows.join(", "),
                    quote(&preset_list(ext, "bilat")), preset_rows.join(", "),
                    history_json(ext, id, "bilat"),
                    params_json(&read_params(ext, id, "bilat"), &req)
                ),
                vec![],
            );
        }

        "grid-sizing-ties-and-limits" => {
            let sig_s = c.floats("sigma_s");
            let sig_r = c.floats("sigma_r");
            let dims = c.pairs("dimensions");
            let mut rows = vec![];
            for &(w, h) in dims.iter() {
                for &ss in sig_s.iter() {
                    for &sr in sig_r.iter() {
                        let mut gi = [0f32; 16];
                        let rc = unsafe { (taps.grid)(w, h, ss, sr, gi.as_mut_ptr(), 16) };
                        if rc != 0 {
                            rows.push(format!(
                                "{{\"wh\": [{w}, {h}], \"sigma_s\": {}, \"sigma_r\": {}, \"grid_tap_rc\": {rc}}}",
                                fbits(ss), fbits(sr)
                            ));
                            continue;
                        }
                        rows.push(format!(
                            "{{\"wh\": [{w}, {h}], \"sigma_s\": {}, \"sigma_r\": {}, \"size_xyz\": [{}, {}, {}], \"sigma_s_effective\": {}, \"sigma_s_inv\": {}, \"sigma_r_effective\": {}, \"sigma_r_inv\": {}, \"cells\": {}}}",
                            fbits(ss), fbits(sr), gi[0] as i32, gi[1] as i32, gi[2] as i32,
                            fbits(gi[6]), fbits(gi[7]), fbits(gi[9]), fbits(gi[10]), gi[11] as usize
                        ));
                    }
                }
            }
            let mut mod_rows = vec![];
            for &(w, h) in dims.iter().take(3) {
                let ss = sig_s.first().copied().unwrap_or(2.0);
                let sr = sig_r.first().copied().unwrap_or(20.0);
                set_param(ext, id, "bilat", "mode", 0.0)?;
                set_param(ext, id, "bilat", "sigma_s", ss as f64)?;
                set_param(ext, id, "bilat", "sigma_r", sr as f64)?;
                let cfg = frame(w, h, 1.0, 1.0);
                let commit = do_commit(ext, id, "bilat", &cfg)?;
                let mut v = [0f32; 7];
                unsafe { (ext.bilat_piece)(id, &cfg, v.as_mut_ptr(), 7) };
                mod_rows.push(format!(
                    "{{\"wh\": [{w}, {h}], \"sigma_s_requested\": {}, \"sigma_s_committed\": {}, \"process_cl_ready\": {}, \"tiling\": {}}}",
                    fbits(ss), fbits(v[2]), commit.cl_ready, tiling_json(ext, id, "bilat", &cfg)
                ));
            }
            cap.emit(
                "grid-sizing-ties-and-limits",
                "the shipped grid geometry at every requested sigma pair and extent, plus the module's own tiling at the same numbers",
                &c.note,
                (33, 17),
                format!(
                    "{{\"grid_geometry\": [{}], \"module_tiling\": [{}], \
                     \"rule\": \"sigma_s is raised to 0.5 first; x0/y0 are roundf(extent/sigma_s) clamped to [4,3000] and z0 is roundf(100/sigma_r) clamped to [4,50]; the effective sigmas are max(height/_y, width/_x) and 100/_z, the cached reciprocals are 1 over those, and each final extent is ceilf(extent*recip)+1. A zero range sigma reaches the float-to-int conversion before any clamp, which is why it is reported as a refusal rather than a grid (bilateral.c:46-83)\"}}",
                    rows.join(", "), mod_rows.join(", ")
                ),
                vec![],
            );
        }

        "splat-blur-slice" => {
            let (w, h) = (33, 17);
            for pname in c.strs("patterns").iter().take(4) {
                let (px, pdesc) = pattern(pname, w, h);
                for &d in c.floats("detail").iter().take(3) {
                    set_param(ext, id, "bilat", "mode", 0.0)?;
                    set_param(ext, id, "bilat", "sigma_s", 8.0)?;
                    set_param(ext, id, "bilat", "sigma_r", 20.0)?;
                    set_param(ext, id, "bilat", "detail", d as f64)?;
                    let cfg = frame(w, h, 1.0, 1.0);
                    let commit = do_commit(ext, id, "bilat", &cfg)?;
                    let out = run_process(ext, id, "bilat", &px, w, h, 1.0, 1.0)?;
                    let piece = piece_json(ext, id, "bilat", &cfg)?;
                    let mut gi = [0f32; 16];
                    unsafe { (taps.grid)(w, h, 8.0, 20.0, gi.as_mut_ptr(), 16) };
                    let cells = gi[11].max(1.0) as usize;
                    let mut gs = vec![0f32; cells];
                    let mut gx = vec![0f32; cells];
                    let mut gy = vec![0f32; cells];
                    let mut gz = vec![0f32; cells];
                    let mut si = [0f32; 16];
                    let rc = unsafe {
                        (taps.b_stages)(
                            px.as_ptr(), w, h, 8.0, 20.0, gs.as_mut_ptr(), gx.as_mut_ptr(),
                            gy.as_mut_ptr(), gz.as_mut_ptr(), cells, si.as_mut_ptr(), 16,
                        )
                    };
                    let mut files: Vec<(&str, Vec<u8>)> =
                        vec![("in.f32", bytes_of(&px)), ("out.f32", bytes_of(&out))];
                    let grid = if rc == 0 && si[0] > 1.5 {
                        files.push(("grid.splat.f32", bytes_of(&gs)));
                        files.push(("grid.x.f32", bytes_of(&gx)));
                        files.push(("grid.y.f32", bytes_of(&gy)));
                        files.push(("grid.z.f32", bytes_of(&gz)));
                        format!(
                            "{{\"size_xyz\": [{}, {}, {}], \"cells\": {cells}, \"sigma_s\": {}, \"sigma_r\": {}}}",
                            si[1] as i32, si[2] as i32, si[3] as i32, fbits(si[5]), fbits(si[6])
                        )
                    } else {
                        format!("{{\"stage_status\": {rc}}}")
                    };
                    cap.emit(
                        &format!("splat-blur-slice__{}_detail{}", tag_of(pname), scale_tag(d)),
                        "module process() plus the grid after splat, X, Y and the Z derivative",
                        &c.note,
                        (w, h),
                        format!(
                            "{{\"pattern\": {}, \"detail\": {}, \"grid\": {grid}, {piece}, \"commit\": {{\"enabled\": {}, \"process_cl_ready\": {}}}, \
                             \"slice_note\": \"detail 0 still clamps a negative L to zero and -1 is the base layer shadhi reuses; the slice has no weight division (bilateral.c:398-438). The a, b and lane-3 lanes are copied from the input\"}}",
                            quote(&pdesc), fbits(d), commit.enabled, commit.cl_ready
                        ),
                        files,
                    );
                }
            }
        }

        "local-laplacian-pyramid" => {
            let pats = c.strs("patterns");
            let mut n = 0usize;
            for &(w, h) in c.pairs("dimensions").iter() {
                for &mid in c.floats("midtone").iter().take(2) {
                    let pname = pats.get(n % pats.len().max(1)).cloned().unwrap_or_else(|| "flat".into());
                    let (px, pdesc) = pattern(&pname, w, h);
                    set_param(ext, id, "bilat", "mode", 1.0)?;
                    set_param(ext, id, "bilat", "midtone", mid as f64)?;
                    set_param(ext, id, "bilat", "sigma_s", 0.5)?;
                    set_param(ext, id, "bilat", "sigma_r", 3.0)?;
                    set_param(ext, id, "bilat", "detail", 0.25)?;
                    let cfg = frame(w, h, 1.0, 1.0);
                    let commit = do_commit(ext, id, "bilat", &cfg)?;
                    let out = run_process(ext, id, "bilat", &px, w, h, 1.0, 1.0)?;
                    let piece = piece_json(ext, id, "bilat", &cfg)?;
                    let tiling = tiling_json(ext, id, "bilat", &cfg);
                    let mut li = [0f32; 40];
                    unsafe { (taps.ll_info)(w, h, li.as_mut_ptr(), 40) };
                    let levels = li[0].max(0.0) as usize;
                    let supp = li[2].max(0.0) as i32;
                    let (pw, ph) = (w + 2 * supp, h + 2 * supp);
                    let mut need = 0usize;
                    {
                        let (mut a, mut b) = (pw.max(0), ph.max(0));
                        for _ in 0..levels {
                            need += (a as usize) * (b as usize);
                            a = (a - 1) / 2 + 1;
                            b = (b - 1) / 2 + 1;
                        }
                    }
                    let mut pad = vec![0f32; (pw.max(0) * ph.max(0)) as usize];
                    let mut lv = vec![0f32; need.max(1)];
                    let mut lout = vec![0f32; px.len()];
                    let mut mi = [0f32; 40];
                    let rc = unsafe {
                        (taps.ll_taps)(
                            px.as_ptr(), w, h, mid, 0.5, 3.0, 0.25, lout.as_mut_ptr(),
                            pad.as_mut_ptr(), lv.as_mut_ptr(), need.max(1), mi.as_mut_ptr(), 40,
                        )
                    };
                    let mut files: Vec<(&str, Vec<u8>)> =
                        vec![("in.f32", bytes_of(&px)), ("out.f32", bytes_of(&out))];
                    let ll = if rc == 0 && mi[0] > 0.5 {
                        files.push(("ll.padded.f32", bytes_of(&pad)));
                        files.push(("ll.levels.f32", bytes_of(&lv)));
                        files.push(("ll.out.f32", bytes_of(&lout)));
                        let mut same = true;
                        for i in 0..out.len() {
                            if out[i].to_bits() != lout[i].to_bits() {
                                same = false;
                                break;
                            }
                        }
                        let mut mem = [0f64; 2];
                        unsafe { (taps.ll_mem)(w, h, mem.as_mut_ptr(), 2) };
                        let cells: Vec<String> = (0..levels)
                            .map(|l| format!("{}", mi.get(6 + l).copied().unwrap_or(0.0) as usize))
                            .collect();
                        format!(
                            "{{\"num_levels\": {}, \"max_supp\": {}, \"padded_wh\": [{}, {}], \"level_cells\": [{}], \"helper_equals_module\": {same}, \"memory_use\": {:.0}, \"singlebuffer\": {:.0}}}",
                            mi[2] as i32, mi[3] as i32, mi[4] as i32, mi[5] as i32,
                            cells.join(", "), mem[0], mem[1]
                        )
                    } else {
                        format!("{{\"stage_status\": {rc}, \"num_levels\": {}}}", mi[2] as i32)
                    };
                    cap.emit(
                        &format!("local-laplacian-pyramid__{}x{}_midtone{}", w, h, scale_tag(mid)),
                        "module process(), plus the shipped helper's retained padded input and reconstructed pyramid levels",
                        &c.note,
                        (w, h),
                        format!(
                            "{{\"pattern\": {}, \"midtone\": {}, \"pyramid\": {ll}, {piece}, \
                             \"commit\": {{\"enabled\": {}, \"process_cl_ready\": {}, \"process_tiling_ready\": {}}}, \"tiling\": {tiling}, \
                             \"hazard_note\": \"a min dimension of 2 or 3 reaches padded[last-1] and dl(...,last-1) in the base reduction, whose negative index is undefined in C (locallaplacian.c:438-441); those are exactly the extents this plan lists\"}}",
                            quote(&pdesc), fbits(mid), commit.enabled, commit.cl_ready,
                            commit.tiling_ready
                        ),
                        files,
                    );
                    n += 1;
                }
            }
        }

        "tile-and-scale" => {
            let (w, h) = (33, 17);
            let (px, pdesc) = pattern("hard edge", w, h);
            for mode in c.ints("modes").iter().take(2) {
                set_param(ext, id, "bilat", "mode", *mode as f64)?;
                for &rs in c.floats("roiScales").iter().take(3) {
                    for &isc in c.floats("iscales").iter().take(2) {
                        let cfg = frame(w, h, rs, isc);
                        let roi = do_roi(ext, id, "bilat", &cfg, 0)?;
                        let out = run_process(ext, id, "bilat", &px, w, h, rs, isc)?;
                        let piece = piece_json(ext, id, "bilat", &cfg)?;
                        let sigma_s = 8.0 / f32::max(isc / rs, 1.0);
                        let mut gi = [0f32; 16];
                        unsafe { (taps.grid)(w, h, sigma_s, 20.0, gi.as_mut_ptr(), 16) };
                        cap.emit(
                            &format!("tile-and-scale__mode{mode}_roi{}_iscale{}",
                                     scale_tag(rs), scale_tag(isc)),
                            "the module's ROI callbacks and tiling at this scale, then process()",
                            &c.note,
                            (w, h),
                            format!(
                                "{{\"pattern\": {}, \"mode\": {mode}, \"roi\": {}, \"tiling\": {tiling}, {piece}, \
                                 \"sigma_s_at_this_scale\": {}, \"grid\": {{\"size_xyz\": [{}, {}, {}]}}, \
                                 \"scale_rule\": \"sigma_s is divided by fmaxf(iscale/roi.scale, 1) so a magnified ROI does not amplify noise, and sigma_r is unchanged (bilat.c:339-342)\"}}",
                                quote(&pdesc), roi_json(&roi), fbits(sigma_s),
                                gi[0] as i32, gi[1] as i32, gi[2] as i32,
                                tiling = tiling_json(ext, id, "bilat", &cfg)
                            ),
                            vec![("in.f32", bytes_of(&px)), ("out.f32", bytes_of(&out))],
                        );
                    }
                }
            }
            for halo in [0i32, 2, 4] {
                let (tx, ty, tw, th) = (10i32, 6i32, 12i32, 8i32);
                let hx = (tx - halo).max(0);
                let hy = (ty - halo).max(0);
                let hw = (tx + tw + halo).min(w);
                let hh = (ty + th + halo).min(h);
                let mut buf = vec![0f32; (hw * hh * 4) as usize];
                for j in 0..hh {
                    for i in 0..hw {
                        let s = (((hy + j) * w) + hx + i) as usize * 4;
                        let d = ((j * hw) + i) as usize * 4;
                        buf[d..d + 4].copy_from_slice(&px[s..s + 4]);
                    }
                }
                set_param(ext, id, "bilat", "mode", 0.0)?;
                let fout = run_process(ext, id, "bilat", &px, w, h, 1.0, 1.0)?;
                let tout = run_process(ext, id, "bilat", &buf, hw, hh, 1.0, 1.0)?;
                let mut worst = 0f32;
                let mut same = true;
                for j in 0..th {
                    for i in 0..tw {
                        let a = ((ty + j) * w + tx + i) as usize * 4;
                        let b = ((ty - hy + j) * hw + (tx - hx + i)) as usize * 4;
                        for ch in 0..3 {
                            let d = (tout[b + ch] - fout[a + ch]).abs();
                            if d > worst {
                                worst = d;
                            }
                            if tout[b + ch].to_bits() != fout[a + ch].to_bits() {
                                same = false;
                            }
                        }
                    }
                }
                cap.emit(
                    &format!("tile-and-scale__halo{halo}"),
                    "the same rectangle from a halo-padded run, with the full-frame output as the oracle",
                    &c.note,
                    (hw, hh),
                    format!(
                        "{{\"halo\": {halo}, \"input_wh\": [{hw}, {hh}], \"tile\": {{\"x\": {tx}, \"y\": {ty}, \"w\": {tw}, \"h\": {th}}}, \"max_abs\": {}, \"rgb_bitwise_equal\": {same}, \
                         \"note\": \"a tile restarts x/y at zero and recomputes the effective sigma from its own extent, so the grid phase and the sigma both move (bilat.md §Tiling); this is the measured difference\"}}",
                        fbits(worst)
                    ),
                    vec![
                        ("in.f32", bytes_of(&buf)),
                        ("out.f32", bytes_of(&tout)),
                        ("full.f32", bytes_of(&fout)),
                    ],
                );
            }
        }

        "device-path-and-fallback" => {
            let mut rows = vec![];
            for mode in c.ints("modes").iter().take(2) {
                set_param(ext, id, "bilat", "mode", *mode as f64)?;
                let cfg = frame(17, 9, 1.0, 1.0);
                let commit = do_commit(ext, id, "bilat", &cfg)?;
                rows.push(format!(
                    "{{\"mode\": {mode}, \"process_cl_ready\": {}, \"process_tiling_ready\": {}, \
                     \"note\": \"mode 0 clears CL readiness when the device avoids 32-bit atomics and mode 1 disables tiling in commit (bilat.c:298-308)\"}}",
                    commit.cl_ready, commit.tiling_ready
                ));
            }
            cap.emit(
                "device-path-and-fallback",
                "what commit makes of the device and tiling readiness flags, with the runtime's own state",
                &c.note,
                (17, 9),
                format!(
                    "{{\"opencl\": {}, \"device\": {}, \"per_mode\": [{}], \"conditions\": {}, \"skipped_reason\": {}}}",
                    opencl_json(ext),
                    quote(&device_string(ext)),
                    rows.join(", "),
                    quote("atomics allowed and avoided, a local group area below 256, odd rounded device extents and allocation or kernel errors are the device-path conditions; this CPU capture records the flags the commit derives and the runtime's own device list"),
                    quote(if opencl_state(ext).2 == 0 {
                        "no OpenCL device was visible in this process, so the device half of this case could not be captured; what is here is the CPU record of the flags and the runtime state"
                    } else {
                        "the device half runs in the opencl pass, each case in its own process with the runtime up"
                    })
                ),
                vec![],
            );
        }

        "isolated-boundaries" => {
            let mut summary = vec![];
            for mode in c.ints("modes").iter().take(3) {
                set_param(ext, id, "bilat", "mode", *mode as f64)?;
                let (w, h) = (4, 4);
                let (px, _) = pattern("flat", w, h);
                let cfg = frame(w, h, 1.0, 1.0);
                let commit = do_commit(ext, id, "bilat", &cfg)?;
                let (status, out) = match run_process(ext, id, "bilat", &px, w, h, 1.0, 1.0) {
                    Ok(o) => ("ran".to_string(), o),
                    Err(e) => (format!("process failed: {e}"), vec![7.5f32; px.len()]),
                };
                summary.push(format!(
                    "{{\"mode\": {mode}, \"status\": {}, \"process_cl_ready\": {}, \"process_tiling_ready\": {}}}",
                    quote(&status), commit.cl_ready, commit.tiling_ready
                ));
                cap.emit(
                    &format!("isolated-boundaries__mode{mode}"),
                    "one mode at 4x4, with the module's own status and output as the record",
                    &c.note,
                    (w, h),
                    format!(
                        "{{\"mode\": {mode}, \"status\": {}, \"output_values\": {}, \"canary_note\": \"the output buffer starts at 7.5, so a lane still holding it is a lane the module never wrote\"}}",
                        quote(&status), classify(&out)
                    ),
                    vec![("in.f32", bytes_of(&px)), ("out.f32", bytes_of(&out))],
                );
            }
            // the parameters the dossier calls undefined, each its own guarded run
            for (label, ss, sr, mid, mode) in [
                ("range-sigma-zero", 2.0f32, 0.0f32, 0.5f32, 0.0f32),
                ("range-sigma-negative", 2.0, -1.0, 0.5, 0.0),
                ("midtone-zero", 0.5, 3.0, 0.0, 1.0),
                ("midtone-negative", 0.5, 3.0, -0.5, 1.0),
            ] {
                set_param(ext, id, "bilat", "mode", mode as f64)?;
                set_param(ext, id, "bilat", "sigma_s", ss as f64)?;
                set_param(ext, id, "bilat", "sigma_r", sr as f64)?;
                set_param(ext, id, "bilat", "midtone", mid as f64)?;
                let (w, h) = (4, 4);
                let (px, _) = pattern("flat", w, h);
                let mut gi = [0f32; 16];
                let grid_rc = unsafe { (taps.grid)(w, h, ss, sr, gi.as_mut_ptr(), 16) };
                let (status, out) = match run_process(ext, id, "bilat", &px, w, h, 1.0, 1.0) {
                    Ok(o) => ("ran".to_string(), o),
                    Err(e) => (format!("process failed: {e}"), vec![7.5f32; px.len()]),
                };
                summary.push(format!(
                    "{{\"probe\": {label:?}, \"sigma_s\": {}, \"sigma_r\": {}, \"midtone\": {}, \"grid_tap_rc\": {grid_rc}, \"size_xyz\": [{}, {}, {}], \"status\": {}}}",
                    fbits(ss), fbits(sr), fbits(mid), gi[0] as i32, gi[1] as i32, gi[2] as i32,
                    quote(&status)
                ));
                cap.emit(
                    &format!("isolated-boundaries__{label}"),
                    "a parameter value the dossier calls undefined, recorded through the module's own commit and process",
                    &c.note,
                    (w, h),
                    format!(
                        "{{\"probe\": {label:?}, \"sigma_s\": {}, \"sigma_r\": {}, \"midtone\": {}, \"status\": {}, \"output_values\": {}}}",
                        fbits(ss), fbits(sr), fbits(mid), quote(&status), classify(&out)
                    ),
                    vec![("in.f32", bytes_of(&px)), ("out.f32", bytes_of(&out))],
                );
            }
            cap.emit(
                "isolated-boundaries__summary",
                "the isolated probes with their own statuses",
                &c.note,
                (4, 4),
                format!("{{\"rows\": [{}]}}", summary.join(", ")),
                vec![],
            );
        }

        "helper-preview-modes" => {
            let (w, h) = (31, 17);
            let (px, pdesc) = pattern("ramps", w, h);
            let mut li = [0f32; 40];
            unsafe { (taps.ll_info)(w, h, li.as_mut_ptr(), 40) };
            let supp = li[2].max(0.0) as i32;
            let (pw, ph) = (w + 2 * supp, h + 2 * supp);
            let levels = li[0].max(0.0) as usize;
            let mut need = 0usize;
            {
                let (mut a, mut b) = (pw.max(0), ph.max(0));
                for _ in 0..levels {
                    need += (a as usize) * (b as usize);
                    a = (a - 1) / 2 + 1;
                    b = (b - 1) / 2 + 1;
                }
            }
            let mut pad = vec![0f32; (pw.max(0) * ph.max(0)) as usize];
            let mut lv = vec![0f32; need.max(1)];
            let mut out = vec![0f32; px.len()];
            let mut mi = [0f32; 40];
            let rc = unsafe {
                (taps.ll_taps)(
                    px.as_ptr(), w, h, 0.5, 0.5, 3.0, 0.25, out.as_mut_ptr(), pad.as_mut_ptr(),
                    lv.as_mut_ptr(), need.max(1), mi.as_mut_ptr(), 40,
                )
            };
            let mut files: Vec<(&str, Vec<u8>)> = vec![("in.f32", bytes_of(&px))];
            if rc == 0 {
                files.push(("out.f32", bytes_of(&out)));
                files.push(("ll.padded.f32", bytes_of(&pad)));
                files.push(("ll.levels.f32", bytes_of(&lv)));
            }
            cap.emit(
                "helper-preview-modes",
                "the shared helper's mode-1 boundary struct, the only boundary mode reachable without a live preview",
                &c.note,
                (w, h),
                format!(
                    "{{\"pattern\": {}, \"helper_rc\": {rc}, \"num_levels\": {}, \"max_supp\": {}, \"padded_wh\": [{}, {}], \
                     \"boundary_modes\": \"0 regular, 1 retain the preview's padded input and reconstructed pyramid, 2 use the preview for out-of-ROI padding and coarse reconstruction; bilat passes null, so modes 1 and 2 sit outside its dispatch path (bilat.md §Preview state)\", \
                     \"mode2_reason\": \"mode 2 needs a preview pipeline's roi and buf rects plus its retained output pyramid, and a standalone capture has no preview pipeline, so it is recorded as not captured rather than approximated\"}}",
                    quote(&pdesc), mi[2] as i32, mi[3] as i32, mi[4] as i32, mi[5] as i32
                ),
                files,
            );
        }

        other => return Err(format!("case {other} has no capture path in p448")),
    }
    Ok(())
}
