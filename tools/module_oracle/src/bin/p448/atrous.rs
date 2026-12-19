//! The atrous (contrast equalizer) capture paths, split out of `cases.rs` so each
//! module's plans stay readable in one place.

use super::cases::*;
use super::*;

struct Curves {
    x: [[f32; 6]; 5],
    y: [[f32; 6]; 5],
}

fn default_curves() -> Curves {
    let mut x = [[0f32; 6]; 5];
    let mut y = [[0.5f32; 6]; 5];
    for ch in 0..5 {
        for k in 0..6 {
            x[ch][k] = k as f32 / 5.0;
        }
    }
    for k in 0..6 {
        y[3][k] = 0.0;
        y[4][k] = 0.0;
    }
    Curves { x, y }
}

/// The params struct as atrous declares it: int32 octaves, x[5][6], y[5][6], mix. The
/// per-field setter cannot address a float[5][6] member, so the whole struct is packed and
/// handed to the module's own blob setter.
fn pack_atrous(c: &Curves, mixv: f32, octaves: i32) -> Vec<u8> {
    let mut b = vec![];
    b.extend(i32le(octaves));
    for ch in 0..5 {
        for k in 0..6 {
            b.extend(c.x[ch][k].to_le_bytes());
        }
    }
    for ch in 0..5 {
        for k in 0..6 {
            b.extend(c.y[ch][k].to_le_bytes());
        }
    }
    b.extend(mixv.to_le_bytes());
    b
}

fn flat_anchors(c: &Curves) -> Vec<f32> {
    let mut a = vec![0f32; 60];
    for ch in 0..5 {
        for k in 0..6 {
            a[(ch * 6 + k) * 2] = c.x[ch][k];
            a[(ch * 6 + k) * 2 + 1] = c.y[ch][k];
        }
    }
    a
}

pub fn capture_atrous(cap: &mut Cap, c: &Case) -> Result<(), String> {
    let ext = cap.ext;
    let id = cap.id;
    let taps = cap.taps;
    let _req = apply_scalars(ext, id, "atrous", c)?;
    let dfl = default_curves();
    let dfl_anchors = flat_anchors(&dfl);

    match c.name.as_str() {
        "history-defaults-and-presets" => {
            let mut mig = vec![];
            for ver in c.ints("versions").iter().chain(c.ints("migrationReject").iter()) {
                let ver = *ver as i32;
                let blob = match ver {
                    1 => {
                        let mut b = vec![];
                        b.extend(i32le(6));
                        for ch in 0..5 {
                            for k in 0..6 {
                                b.extend(dfl.x[ch][k].to_le_bytes());
                            }
                        }
                        for ch in 0..5 {
                            for k in 0..6 {
                                b.extend(dfl.y[ch][k].to_le_bytes());
                            }
                        }
                        Some(b)
                    }
                    // v2 is the same blob with the mix appended; the plan names only v1 as a
                    // version to pack, so v2 is packed here to show the size the migration
                    // produces rather than as a separate history version
                    2 => Some(pack_atrous(&dfl, 1.0, 6)),
                    _ => None,
                };
                let Some(blob) = blob else {
                    mig.push(format!(
                        "{{\"history_version\": {ver}, \"packable\": false, \"reason\": \"atrous' introspection declares v2 and its legacy_params accepts only v1 (atrous.c:156-193), so this version has no packed layout and the framework drops the row\"}}"
                    ));
                    continue;
                };
                let mut out = vec![0u8; 1024];
                let mut info = [0f32; 4];
                let cm = cs("atrous");
                let rc = unsafe {
                    (ext.legacy)(cm.as_ptr() as *const u8, blob.as_ptr(), blob.len() as i32, ver,
                                 out.as_mut_ptr(), out.len() as i32, info.as_mut_ptr())
                };
                if rc != 0 {
                    return Err(format!("legacy atrous v{ver}: {}", last_error(ext)));
                }
                let (ret, nver, nsize) = (info[0] as i32, info[1] as i32, info[2] as i32);
                let migrated: Vec<u8> =
                    if ret == 0 && nsize > 0 { out[..nsize as usize].to_vec() } else { vec![] };
                let mut piece = "\"piece\": null".to_string();
                if !migrated.is_empty() {
                    let cm = cs("atrous");
                    let rc = unsafe {
                        (ext.set_blob)(id, cm.as_ptr() as *const u8, migrated.as_ptr(), migrated.len() as i32)
                    };
                    if rc != 0 {
                        return Err(format!("install migrated atrous v{ver}: {}", last_error(ext)));
                    }
                    piece = piece_json(ext, id, "atrous", &frame(33, 17, 1.0, 1.0))?;
                    // the migrated blob is run in its own fixture: the conversion is the
                    // oracle and the output proves the converted curves are the ones the
                    // legacy intent describes
                    let (px, _d) = pattern("ramps", 33, 17);
                    let o = run_process(ext, id, "atrous", &px, 33, 17, 1.0, 1.0)?;
                    cap.emit(
                        &format!("history-defaults-and-presets__migrated-v{ver}"),
                        "the migrated v2 blob committed and run: process() on the converted params",
                        &c.note,
                        (33, 17),
                        format!(
                            "{{\"history_version\": {ver}, \"packed_size\": {}, \"packed_hex\": {}, \"return\": {ret}, \"new_version\": {nver}, \"new_size\": {nsize}, {piece}, \
                             \"note\": \"v1 is the 244-byte prefix; the migration memcpys it and sets mix to 1 (atrous.c:172-192)\"}}",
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
                    "{{\"history_version\": {ver}, \"packed_size\": {}, \"packed_hex\": {}, \"return\": {ret}, \"new_version\": {nver}, \"new_size\": {nsize}, \"migrated_hex\": {}, {piece}, \
                     \"note\": \"v1 is the 244-byte prefix; the migration memcpys it and sets mix to 1 (atrous.c:172-192)\"}}",
                    blob.len(), quote(&hex(&blob)), quote(&hex(&migrated))
                ));
            }
            // the mix axis: commit applies it to both coordinates in place
            let mut mix_rows = vec![];
            for &m in c.floats("mix").iter() {
                let blob = pack_atrous(&dfl, m, 3);
                let cm = cs("atrous");
                if unsafe { (ext.set_blob)(id, cm.as_ptr() as *const u8, blob.as_ptr(), blob.len() as i32) } != 0 {
                    return Err(format!("install mix {m}: {}", last_error(ext)));
                }
                let cfg = frame(33, 17, 1.0, 1.0);
                let commit = do_commit(ext, id, "atrous", &cfg)?;
                let mut v = vec![0f32; 108];
                unsafe { (ext.atrous_piece)(id, &cfg, v.as_mut_ptr(), 88) };
                let anchors: Vec<String> = (0..6)
                    .map(|k| format!("[{}, {}]", fbits(v[3 + 4 + 2 * k]), fbits(v[3 + 5 + 2 * k])))
                    .collect();
                mix_rows.push(format!(
                    "{{\"mix\": {}, \"octaves_committed\": {}, \"L_anchors\": [{}], \"commit_enabled\": {}}}",
                    fbits(m), v[0] as i32, anchors.join(", "), commit.enabled
                ));
            }
            // the octaves axis: the stored value against the count the ROI and curves allow
            let mut oct_rows = vec![];
            for oc in c.ints("octaves") {
                let blob = pack_atrous(&dfl, 1.0, oc as i32);
                let cm = cs("atrous");
                unsafe { (ext.set_blob)(id, cm.as_ptr() as *const u8, blob.as_ptr(), blob.len() as i32) };
                let (w, h) = (33, 17);
                let cfg = frame(w, h, 1.0, 1.0);
                let _ = do_commit(ext, id, "atrous", &cfg)?;
                let mut v = vec![0f32; 108];
                unsafe { (ext.atrous_piece)(id, &cfg, v.as_mut_ptr(), 88) };
                let mut sc = vec![0f32; 48];
                let mut mixed = vec![0f32; 60];
                let mut si = [0f32; 8];
                let rc = unsafe {
                    (taps.scales)(dfl_anchors.as_ptr(), dfl_anchors.as_ptr(), 1.0, 1.0, 1.0, w, h,
                                  w, h, sc.as_mut_ptr(), mixed.as_mut_ptr(), si.as_mut_ptr(), 8)
                };
                oct_rows.push(format!(
                    "{{\"octaves_stored\": {}, \"octaves_committed\": {}, \"scale_count\": {}, \"max_scale_roi\": {}, \"rc\": {rc}, \
                     \"rule\": \"commit keeps p->octaves and then overwrites it with min(6, bit length of trunc(min(iwidth*iscale, iheight*iscale))), and get_scales never reads it: the count comes from the curve support and floor(log2(min(roi w,h)))-2 with no floor at zero (atrous.c:687-693, 268-270)\"}}",
                    oc, v[0] as i32, si[0] as i32, si[1] as i32
                ));
            }
            let mut preset_rows = vec![];
            for name in c.strs("presets") {
                let mut blob = vec![0u8; 248];
                let mut info = [0f32; 3];
                let cm = cs("atrous");
                let cn = cs(&name);
                let rc = unsafe {
                    (ext.preset)(cm.as_ptr() as *const u8, cn.as_ptr() as *const u8, blob.as_mut_ptr(),
                                 248, info.as_mut_ptr(), 3)
                };
                if rc < 0 {
                    preset_rows.push(format!(
                        "{{\"preset\": {}, \"found\": false, \"reason\": {}}}",
                        quote(&name), quote(&last_error(ext))
                    ));
                    continue;
                }
                preset_rows.push(format!(
                    "{{\"preset\": {}, \"found\": true, \"enabled\": {}, \"op_version\": {}, \"octaves\": {}, \"mix\": {}, \"params_hex\": {}}}",
                    quote(&name), info[1] > 0.5, info[2] as i32, rd_i32(&blob, 0),
                    fbits(rd_f32(&blob, 244)), quote(&hex(&blob))
                ));
            }
            cap.emit(
                "history-defaults-and-presets",
                "the module's own legacy_params() on the packed v1 blob, the mix and octaves axes through commit, and the built-in presets read from the preset table",
                &c.note,
                (33, 17),
                format!(
                    "{{\"migrations\": [{}], \"mix_axis\": [{}], \"octaves_axis\": [{}], \"presets_in_table\": {}, \"built_in_presets\": [{}], \
                     \"defaults\": {{\"octaves\": 3, \"y\": 0.5, \"mix\": 1, \"x[k]\": \"k/5\", \"threshold_curves_zeroed_by_init\": true}}, \
                     \"size_table\": \"v1 244, v2 248 bytes; every migration returns 0 with v2/248\", \
                     \"migration_fixtures\": \"each migrated blob also has its own fixture (history-defaults-and-presets__migrated-vN) carrying the blob, its input and the output it commits to\"}}",
                    mig.join(", "), mix_rows.join(", "), oct_rows.join(", "),
                    quote(&preset_list(ext, "atrous")), preset_rows.join(", ")
                ),
                vec![],
            );
        }

        "curves" => {
            let mut sets: Vec<(String, Curves)> = vec![("default".into(), default_curves())];
            let mut c2 = default_curves();
            for ch in 0..5 {
                c2.x[ch] = [0.0, 0.07, 0.21, 0.44, 0.78, 1.0];
                c2.y[ch] = [0.1, 0.42, 0.18, 0.66, 0.9, 0.35];
            }
            sets.push(("asymmetric-nonuniform-x".into(), c2));
            let mut c3 = default_curves();
            for ch in 0..5 {
                c3.x[ch] = [0.1, 0.29, 0.48, 0.67, 0.86, 0.95];
                c3.y[ch] = [-0.4, 0.3, 0.5, 0.7, 1.4, 0.5];
            }
            sets.push(("endpoints-inside-and-overshoot".into(), c3));
            let mut c4 = default_curves();
            for ch in 0..5 {
                c4.x[ch] = [0.0, 0.4, 0.4, 0.6, 0.8, 1.0];
            }
            sets.push(("duplicate-knot".into(), c4));
            let mut c5 = default_curves();
            for ch in 0..5 {
                c5.x[ch] = [0.0, 0.6, 0.5, 0.7, 0.8, 1.0];
            }
            sets.push(("descending-knot".into(), c5));
            let probes = [0.0f32, 0.1, 0.25, 0.5, 0.75, 1.0];
            let mut rows = vec![];
            for (label, set) in &sets {
                for &mixv in [1.0f32, 0.0, 2.0].iter() {
                    let blob = pack_atrous(set, mixv, 3);
                    let cm = cs("atrous");
                    unsafe {
                        (ext.set_blob)(id, cm.as_ptr() as *const u8, blob.as_ptr(), blob.len() as i32)
                    };
                    let cfg = frame(33, 17, 1.0, 1.0);
                    let commit = do_commit(ext, id, "atrous", &cfg)?;
                    // the same curves through the module's own process, so the fixture also
                    // carries the pixels those anchors produce and the t values the module
                    // actually reached rather than only the evaluator's samples
                    let (px, pdesc) = pattern("hard edge", 33, 17);
                    let out = run_process(ext, id, "atrous", &px, 33, 17, 1.0, 1.0)?;
                    for ch in 0..5 {
                        let raw: Vec<f32> = (0..6).flat_map(|k| [set.x[ch][k], set.y[ch][k]]).collect();
                        let d: Vec<f32> =
                            (0..6).flat_map(|k| [dfl.x[ch][k], dfl.y[ch][k]]).collect();
                        let mut outv = vec![0f32; probes.len() * 2];
                        let mut mixed = vec![0f32; 12];
                        let rc = unsafe {
                            (taps.curve)(raw.as_ptr(), d.as_ptr(), 6, mixv, probes.as_ptr(),
                                         probes.len() as i32, outv.as_mut_ptr(),
                                         outv.len() as i32, mixed.as_mut_ptr())
                        };
                        let vals: Vec<String> = probes
                            .iter()
                            .enumerate()
                            .map(|(i, t)| {
                                let anchors: Vec<String> = (0..6)
                                    .map(|k| format!("[{}, {}]", fbits(mixed[2 * k]), fbits(mixed[2 * k + 1])))
                                    .collect();
                                format!(
                                    "{{\"t\": {}, \"value\": {}, \"clamped\": {}, \"mixed_anchors\": [{}]}}",
                                    fbits(*t), fbits(outv[2 * i]), fbits(outv[2 * i + 1]),
                                    anchors.join(", ")
                                )
                            })
                            .collect();
                        rows.push(format!(
                            "{{\"anchors\": {label:?}, \"mix\": {}, \"channel\": {ch}, \"curve_rc\": {rc}, \"probes\": [{}]}}",
                            fbits(mixv), vals.join(", ")
                        ));
                    }
                    let piece = piece_json(ext, id, "atrous", &cfg)?;
                    cap.emit(
                        &format!("curves__{}_mix{}", tag_of(label), scale_tag(mixv)),
                        "the curve evaluator at six probe t values for every channel, plus the module's own process on those anchors",
                        &c.note,
                        (33, 17),
                        format!(
                            "{{\"anchors\": {label:?}, \"mix\": {}, \"commit_enabled\": {}, {piece}, \"pattern\": {}, \
                             \"note\": \"the first interval with t < x[i+1] wins, so an exact internal knot goes right; t outside the knot span extrapolates; a non-increasing x makes interpolate_set return NULL and the value zero; the result is clamped to the curve's 0..1 box (curve_tools.c:467-557, draw.h:463-481)\"}}",
                            fbits(mixv), commit.enabled, quote(&pdesc)
                        ),
                        vec![("in.f32", bytes_of(&px)), ("out.f32", bytes_of(&out))],
                    );
                }
            }
            cap.emit(
                "curves__summary",
                "every curve row, one record per anchor set, mix and channel",
                &c.note,
                (33, 17),
                format!("{{\"rows\": [{}]}}", rows.join(", ")),
                vec![],
            );
        }

        "roi-scales-and-threshold-power" => {
            let dims = c.pairs("dimensions");
            let mut rows = vec![];
            for &(w, h) in dims.iter() {
                for &rs in c.floats("roiScales").iter() {
                    for &isc in c.floats("iscales").iter().take(2) {
                        let mut sc = vec![0f32; 48];
                        let mut mixed = vec![0f32; 60];
                        let mut si = [0f32; 8];
                        let rc = unsafe {
                            (taps.scales)(dfl_anchors.as_ptr(), dfl_anchors.as_ptr(), 1.0, rs, isc,
                                          w, h, w, h, sc.as_mut_ptr(), mixed.as_mut_ptr(),
                                          si.as_mut_ptr(), 8)
                        };
                        let n = (si[0].max(0.0) as usize).min(8);
                        let scales: Vec<String> = (0..n)
                            .map(|i| {
                                let b = i * 6;
                                format!(
                                    "{{\"i\": {i}, \"t\": {}, \"boost_L\": {}, \"boost_c\": {}, \"thr_L\": {}, \"thr_c\": {}, \"sharp\": {}}}",
                                    fbits(sc[b]), fbits(sc[b + 1]), fbits(sc[b + 2]),
                                    fbits(sc[b + 3]), fbits(sc[b + 4]), fbits(sc[b + 5])
                                )
                            })
                            .collect();
                        rows.push(format!(
                            "{{\"wh\": [{w}, {h}], \"roi_scale\": {}, \"iscale\": {}, \"scale_ratio\": {}, \"scale_count\": {}, \"max_scale_roi\": {}, \"i0\": {}, \"supp0\": {}, \"octaves_committed\": {}, \"rc\": {rc}, \"scales\": [{}]}}",
                            fbits(rs), fbits(isc), fbits(si[4]), si[0] as i32, si[1] as i32,
                            fbits(si[2]), fbits(si[3]), si[5] as i32, scales.join(", ")
                        ));
                    }
                }
            }
            let mut mod_rows = vec![];
            for &(w, h) in dims.iter().take(3) {
                let cfg = frame(w, h, 1.0, 1.0);
                let (px, pdesc) = pattern("ramps", w, h);
                let out = run_process(ext, id, "atrous", &px, w, h, 1.0, 1.0)?;
                let mut sc = vec![0f32; 48];
                let mut mixed = vec![0f32; 60];
                let mut si = [0f32; 8];
                unsafe {
                    (taps.scales)(dfl_anchors.as_ptr(), dfl_anchors.as_ptr(), 1.0, 1.0, 1.0, w, h,
                                  w, h, sc.as_mut_ptr(), mixed.as_mut_ptr(), si.as_mut_ptr(), 8)
                };
                let scales: Vec<String> = (0..(si[0].max(0.0) as usize).min(8))
                    .map(|i| {
                        let b = i * 6;
                        format!(
                            "{{\"i\": {i}, \"t\": {}, \"boost_L\": {}, \"thr_L\": {}, \"sharp\": {}}}",
                            fbits(sc[b]), fbits(sc[b + 1]), fbits(sc[b + 3]), fbits(sc[b + 5])
                        )
                    })
                    .collect();
                mod_rows.push(format!(
                    "{{\"wh\": [{w}, {h}], \"roi\": {}, \"tiling\": {}, \"scale_count\": {}, \"scales\": [{}], {}}}",
                    roi_json(&do_roi(ext, id, "atrous", &cfg, 0)?),
                    tiling_json(ext, id, "atrous", &cfg),
                    si[0] as i32, scales.join(", "),
                    piece_json(ext, id, "atrous", &cfg)?
                ));
                cap.emit(
                    &format!("roi-scales-and-threshold-power__{w}x{h}"),
                    "the module's own tiling, ROI and per-scale arrays at one extent, with the process output for that extent",
                    &c.note,
                    (w, h),
                    format!(
                        "{{\"pattern\": {}, \"tiling\": {}, \"roi\": {}, \"scale_count\": {}, \"scales\": [{}], \
                         \"rule\": \"supp0 is min(513, max(buf_h,buf_w)*iscale*0.2) and i0 is log2((supp0-1)/2); each scale's t is 1-(log2((supp/scale-1)/2)-1+0.5)/i0 with supp = 2*(2<<i)+1 and scale = roi.scale/iscale; boost is (2*curve(t))^2, thr is 2^(-7*(1-t)) times 10 for L and 20 for chroma times the curve, and sharp is 0.0025*curve(t)\"}}",
                        quote(&pdesc),
                        tiling_json(ext, id, "atrous", &cfg),
                        roi_json(&do_roi(ext, id, "atrous", &cfg, 0)?),
                        si[0] as i32, scales.join(", ")
                    ),
                    vec![("in.f32", bytes_of(&px)), ("out.f32", bytes_of(&out))],
                );
            }
            cap.emit(
                "roi-scales-and-threshold-power__summary",
                "the scale count and the per-scale arrays at every requested ROI scale and extent",
                &c.note,
                (33, 17),
                format!(
                    "{{\"scale_arrays\": [{}], \"module\": [{}], \
                     \"rule\": \"the count is min(floor(log2(min(roi w,h)))-2, the first i whose t is negative), with no floor at zero (atrous.c:221-270)\"}}",
                    rows.join(", "), mod_rows.join(", ")
                ),
                vec![],
            );
        }

        "eaw-decomposition-and-synthesis" => {
            let (w, h) = (33, 17);
            for pname in c.strs("patterns").iter().take(5) {
                let (px, pdesc) = pattern(pname, w, h);
                let mut sc = vec![0f32; 48];
                let mut mixed = vec![0f32; 60];
                let mut si = [0f32; 8];
                unsafe {
                    (taps.scales)(dfl_anchors.as_ptr(), dfl_anchors.as_ptr(), 1.0, 1.0, 1.0, w, h,
                                  w, h, sc.as_mut_ptr(), mixed.as_mut_ptr(), si.as_mut_ptr(), 8)
                };
                let nscale = (si[0].max(0.0) as usize).min(8);
                let boost: Vec<f32> = (0..nscale)
                    .flat_map(|i| [sc[i * 6 + 1], sc[i * 6 + 2], sc[i * 6 + 2], sc[i * 6 + 1]])
                    .collect();
                let thr: Vec<f32> = (0..nscale)
                    .flat_map(|i| [sc[i * 6 + 3], sc[i * 6 + 4], sc[i * 6 + 4], sc[i * 6 + 3]])
                    .collect();
                let sharp: Vec<f32> = (0..nscale).map(|i| sc[i * 6 + 5]).collect();
                // process_wavelets' own body, over those arrays
                let mut pipe = vec![0f32; px.len()];
                let mut pi = [0f32; 4];
                let rc = unsafe {
                    (taps.pipe)(px.as_ptr(), pipe.as_mut_ptr(), w, h, nscale as i32,
                                boost.as_ptr(), thr.as_ptr(), sharp.as_ptr(), pi.as_mut_ptr(), 4)
                };
                // and the module's own process at the same curves
                let blob = pack_atrous(&dfl, 1.0, 3);
                let cm = cs("atrous");
                unsafe {
                    (ext.set_blob)(id, cm.as_ptr() as *const u8, blob.as_ptr(), blob.len() as i32)
                };
                let cfg = frame(w, h, 1.0, 1.0);
                let commit = do_commit(ext, id, "atrous", &cfg)?;
                let out = run_process(ext, id, "atrous", &px, w, h, 1.0, 1.0)?;
                let mut same = rc == 0;
                if rc == 0 {
                    for i in 0..out.len() {
                        if out[i].to_bits() != pipe[i].to_bits() {
                            same = false;
                            break;
                        }
                    }
                }
                // one scale's 25 taps at five centres: the per-tap records the shipped
                // worker never exposes
                let mut tap_rows = vec![];
                let mut rows_buf = vec![0f32; 25 * 14];
                let mut ti = [0f32; 24];
                for p in [0usize, 1, (w / 2) as usize, (w * h / 2) as usize, (w * h - 1) as usize] {
                    let cx = (p % w as usize) as i32;
                    let cy = (p / w as usize) as i32;
                    unsafe {
                        (taps.eaw_taps)(px.as_ptr(), w, h, 1,
                                        sharp.get(1).copied().unwrap_or(0.0025), cx, cy,
                                        rows_buf.as_mut_ptr(), ti.as_mut_ptr(), 24)
                    };
                    let taps_rows: Vec<String> = (0..25)
                        .map(|t| {
                            let b = t * 14;
                            format!(
                                "{{\"tap\": {}, \"f\": {}, \"wp\": [{}, {}, {}, {}], \"w\": [{}, {}, {}, {}], \"wgt_after\": [{}, {}, {}, {}]}}",
                                rows_buf[b] as i32, fbits(rows_buf[b + 1]),
                                fbits(rows_buf[b + 2]), fbits(rows_buf[b + 3]),
                                fbits(rows_buf[b + 4]), fbits(rows_buf[b + 5]),
                                fbits(rows_buf[b + 6]), fbits(rows_buf[b + 7]),
                                fbits(rows_buf[b + 8]), fbits(rows_buf[b + 9]),
                                fbits(rows_buf[b + 10]), fbits(rows_buf[b + 11]),
                                fbits(rows_buf[b + 12]), fbits(rows_buf[b + 13])
                            )
                        })
                        .collect();
                    tap_rows.push(format!(
                        "{{\"px\": {p}, \"centre\": [{cx}, {cy}], \"scale\": {}, \"mult\": {}, \"boundary\": {}, \"lbound\": {}, \"bounds_checked\": {}, \
                         \"base\": [{}, {}, {}, {}], \"detail\": [{}, {}, {}, {}], \"wgt\": [{}, {}, {}, {}], \"taps\": [{}]}}",
                        ti[1] as i32, ti[2] as i32, ti[3] as i32, ti[4] as i32, ti[17] > 0.5,
                        fbits(ti[5]), fbits(ti[6]), fbits(ti[7]), fbits(ti[8]),
                        fbits(ti[9]), fbits(ti[10]), fbits(ti[11]), fbits(ti[12]),
                        fbits(ti[13]), fbits(ti[14]), fbits(ti[15]), fbits(ti[16]),
                        taps_rows.join(", ")
                    ));
                }
                let mut perm = vec![0i32; h as usize];
                unsafe { (taps.eaw_rows)(h, 2, perm.as_mut_ptr(), h) };
                let piece = piece_json(ext, id, "atrous", &cfg)?;
                cap.emit(
                    &format!("eaw-decomposition-and-synthesis__{}", tag_of(pname)),
                    "the shipped EAW worker driven with the module's own per-scale arrays, plus one scale's 25 taps at five centres",
                    &c.note,
                    (w, h),
                    format!(
                        "{{\"pattern\": {}, \"scale_count\": {nscale}, \"pipeline_equals_module\": {same}, \"pipeline_rc\": {rc}, \
                         \"row_permutation\": [{}], \"taps_at_scale_1\": [{}], \"commit_enabled\": {}, {piece}, \
                         \"lane3_note\": \"the four-lane path gives lane 3 unit weight for finite ordinary differences, so its detail is the centre minus the base; its boost and threshold come from the L lane (common/eaw.c:37-47)\", \
                         \"exp_note\": \"dt_vector_exp truncates x*(0x402df854-0x3f800000) to an int, adds 0x3f800000 and selects zero for a nonpositive result, so a very negative or nonfinite argument leaves C's integer-cast domain (common/math.h:569-586)\"}}",
                        quote(&pdesc),
                        perm.iter().map(|v| v.to_string()).collect::<Vec<_>>().join(", "),
                        tap_rows.join(", "), commit.enabled
                    ),
                    vec![
                        ("in.f32", bytes_of(&px)),
                        ("out.f32", bytes_of(&out)),
                        ("pipeline.f32", bytes_of(&pipe)),
                    ],
                );
            }
        }

        "tile-support" => {
            let mut rows = vec![];
            for &(w, h) in c.pairs("dimensions").iter() {
                let cfg = frame(w, h, 1.0, 1.0);
                rows.push(format!(
                    "{{\"wh\": [{w}, {h}], \"tiling\": {}, \"roi\": {}}}",
                    tiling_json(ext, id, "atrous", &cfg),
                    roi_json(&do_roi(ext, id, "atrous", &cfg, 0)?)
                ));
            }
            let (w, h) = (65, 33);
            let (px, pdesc) = pattern("hard edge", w, h);
            let blob = pack_atrous(&dfl, 1.0, 3);
            let cm = cs("atrous");
            unsafe { (ext.set_blob)(id, cm.as_ptr() as *const u8, blob.as_ptr(), blob.len() as i32) };
            let fout = run_process(ext, id, "atrous", &px, w, h, 1.0, 1.0)?;
            let mut halos = vec![];
            for halo in [0i32, 4, 8, 16] {
                let (tx, ty, tw, th) = (20i32, 10i32, 20i32, 12i32);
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
                let tout = run_process(ext, id, "atrous", &buf, hw, hh, 1.0, 1.0)?;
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
                halos.push(format!(
                    "{{\"halo\": {halo}, \"input_wh\": [{hw}, {hh}], \"max_abs\": {}, \"rgb_bitwise_equal\": {same}}}",
                    fbits(worst)
                ));
            }
            cap.emit(
                "tile-support",
                "the module's tiling at each plan extent, and the same rectangle from halo-padded runs",
                &c.note,
                (w, h),
                format!(
                    "{{\"pattern\": {}, \"tiling_by_extent\": [{}], \"halo_runs\": [{}], \
                     \"rule\": \"the callback sets factor 4, factor_cl 3+k, maxbuf and maxbuf_cl 1, alignment 1 and halo 2*(1<<k); for k>0 the final stage radius is 2*2^(k-1) while the summed dependency radius is 2*(2^k-1), and a tile's own short side caps k through floor(log2(min(roi w,h)))-2 (atrous.c:593-615, 268-270)\"}}",
                    quote(&pdesc), rows.join(", "), halos.join(", ")
                ),
                vec![("in.f32", bytes_of(&px)), ("out.f32", bytes_of(&fout))],
            );
        }

        "zero-scale-faults-and-device-fallback" => {
            let mut rows = vec![];
            // one fixture per extent, so every pixel buffer has a descriptor that matches it
            for &(w, h) in c.pairs("dimensions").iter() {
                let (px, _) = pattern("flat", w, h);
                let mut sc = vec![0f32; 48];
                let mut mixed = vec![0f32; 60];
                let mut si = [0f32; 8];
                unsafe {
                    (taps.scales)(dfl_anchors.as_ptr(), dfl_anchors.as_ptr(), 1.0, 1.0, 1.0, w, h,
                                  w, h, sc.as_mut_ptr(), mixed.as_mut_ptr(), si.as_mut_ptr(), 8)
                };
                let (status, out) = match run_process(ext, id, "atrous", &px, w, h, 1.0, 1.0) {
                    Ok(o) => ("ran".to_string(), o),
                    Err(e) => (format!("process failed: {e}"), vec![7.5f32; px.len()]),
                };
                let untouched = out.iter().filter(|v| **v == 7.5).count();
                rows.push(format!(
                    "{{\"wh\": [{w}, {h}], \"scale_count\": {}, \"max_scale_roi\": {}, \"status\": {}, \"lanes_still_prefill\": {untouched}}}",
                    si[0] as i32, si[1] as i32, quote(&status)
                ));
                cap.emit(
                    &format!("zero-scale-faults-and-device-fallback__{w}x{h}"),
                    "one small extent through the module's own process: the scale count it derives and the output it produces",
                    &c.note,
                    (w, h),
                    format!(
                        "{{\"scale_count\": {}, \"max_scale_roi\": {}, \"status\": {}, \"lanes_still_prefill\": {untouched}, \
                         \"shift_note\": \"the count is not floored at zero, so 1u << (k-1) is formed before the small-dimension guard and a k<=0 reaches an undefined shift; the guard then copies by size (atrous.c:275-308)\"}}",
                        si[0] as i32, si[1] as i32, quote(&status)
                    ),
                    vec![("in.f32", bytes_of(&px)), ("out.f32", bytes_of(&out))],
                );
            }
            // NaN, Inf and a signed zero through the shipped worker, in its own fixture so
            // its 9x5 geometry is the one its descriptor states
            let (w, h) = (9, 5);
            let mut bad = vec![0f32; (w * h * 4) as usize];
            for i in 0..(w * h) as usize {
                bad[4 * i] = if i == 0 { f32::NAN } else { 50.0 };
                bad[4 * i + 1] = if i == 1 { f32::INFINITY } else { 10.0 };
                bad[4 * i + 2] = if i == 2 { -0.0 } else { -10.0 };
                bad[4 * i + 3] = (i % 9) as f32 / 8.0;
            }
            let mut coarse = vec![0f32; bad.len()];
            let mut detail = vec![0f32; bad.len()];
            let thr = [1.0f32, 2.0, 2.0, 1.0];
            let boost = [0.5f32, 0.25, 0.25, 0.5];
            let rc = unsafe {
                (taps.eaw)(bad.as_ptr(), coarse.as_mut_ptr(), detail.as_mut_ptr(), w, h, 0, 0.0025,
                           thr.as_ptr(), boost.as_ptr())
            };
            cap.emit(
                "zero-scale-faults-and-device-fallback__nonfinite",
                "NaN, +Inf and a signed zero through the shipped EAW worker at scale 0",
                &c.note,
                (w, h),
                format!(
                    "{{\"worker_rc\": {rc}, \"coarse_values\": {}, \"detail_values\": {}, \
                     \"note\": \"out.f32 is the worker's coarse buffer; eaw-detail.f32 is the detail it accumulated. Both are the shipped worker's own bytes\"}}",
                    classify(&coarse), classify(&detail)
                ),
                vec![("in.f32", bytes_of(&bad)), ("out.f32", bytes_of(&coarse)),
                     ("eaw-detail.f32", bytes_of(&detail))],
            );
            cap.emit(
                "zero-scale-faults-and-device-fallback__summary",
                "the scale counts at every small extent, with the runtime's device state",
                &c.note,
                (9, 5),
                format!(
                    "{{\"small_extents\": [{}], \"opencl\": {}, \"skipped_reason\": {}}}",
                    rows.join(", "), opencl_json(ext),
                    quote(if opencl_state(ext).2 == 0 {
                        "no OpenCL device was visible in this process, so the device half of this case could not be captured; the CPU record is what is here"
                    } else {
                        "the device half runs in the opencl pass, each case in its own process"
                    })
                ),
                vec![],
            );
        }

        other => return Err(format!("case {other} has no capture path in p448")),
    }
    Ok(())
}
