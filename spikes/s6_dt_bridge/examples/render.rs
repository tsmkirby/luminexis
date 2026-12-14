//! Spike S6 CLI: drive libdarktable from Rust, diff against the S3 oracle inputs,
//! time exposure re-renders, and measure the exposure-module seam.
use dt_bridge::Bridge;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Instant;

const MANIFEST: &str = env!("CARGO_MANIFEST_DIR");

fn env_or(key: &str, default: &str) -> String {
    std::env::var(key).unwrap_or_else(|_| default.to_string())
}

struct Paths {
    leica: String,
    canon: String,
    xmp_exp: String,
    xmp_cbr: String,
    datadir: String,
    dt_bin: String,
    ucrt: String,
    dll: PathBuf,
    work: PathBuf,
    cfg: PathBuf,
    cache: PathBuf,
}

fn paths() -> Paths {
    let root = PathBuf::from(MANIFEST);
    Paths {
        leica: env_or(
            "FIXTURE_LEICA",
            r"C:\Users\tsmki\AppData\Local\Temp\claude\ff880137324c2f54\b3604184-b6e5-4642-8a0b-9a7b4f1e0e71\scratchpad\raw_dl\leica_m10.dng",
        ),
        canon: env_or(
            "FIXTURE_CANON",
            r"C:\Users\tsmki\AppData\Local\Temp\claude\ff880137324c2f54\b3604184-b6e5-4642-8a0b-9a7b4f1e0e71\scratchpad\raw_dl\canon_r6.cr3",
        ),
        xmp_exp: env_or(
            "XMP_EXPOSURE",
            r"C:\Dev\LUMINEXIS\spikes\s3_oracle\xmp\exposure_p1ev.xmp",
        ),
        xmp_cbr: env_or(
            "XMP_CBRGB",
            r"C:\Dev\LUMINEXIS\spikes\s3_oracle\xmp\cbrgb_sat_p25.xmp",
        ),
        datadir: env_or(
            "DT_DATADIR",
            r"C:\Dev\LUMINEXIS\spikes\s4_dt_build\install\share\darktable",
        ),
        dt_bin: env_or(
            "DT_BIN",
            r"C:\Dev\LUMINEXIS\spikes\s4_dt_build\install\bin",
        ),
        ucrt: env_or("UCRT_BIN", r"C:\msys64\ucrt64\bin"),
        dll: root.join("dtbridge.dll"),
        work: root.join("work"),
        cfg: root.join("dtcfg"),
        cache: root.join("dtcache"),
    }
}

fn sha256(path: &str) -> String {
    let script = format!(
        "(Get-FileHash -LiteralPath '{}' -Algorithm SHA256).Hash",
        path.replace('\'', "''")
    );
    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-Command", &script])
        .output()
        .expect("powershell Get-FileHash");
    String::from_utf8_lossy(&out.stdout).trim().to_ascii_lowercase()
}

fn copy_raw(src: &str, dst: &Path) {
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    let side = format!("{}.xmp", dst.display());
    let _ = fs::remove_file(&side);
    let _ = fs::remove_file(dst);
    fs::copy(src, dst).unwrap_or_else(|e| panic!("copy {src} -> {}: {e}", dst.display()));
}

fn owned(buf: &[f32], w: i32, h: i32) -> Vec<f32> {
    let n = w as usize * h as usize * 4;
    buf[..n].to_vec()
}

fn write_f32(path: &Path, buf: &[f32]) {
    let bytes = unsafe {
        std::slice::from_raw_parts(buf.as_ptr() as *const u8, buf.len() * 4)
    };
    let mut f = fs::File::create(path).unwrap();
    f.write_all(bytes).unwrap();
}

fn mean_rgb(buf: &[f32]) -> [f64; 3] {
    let n = buf.len() / 4;
    let mut s = [0.0f64; 3];
    for i in 0..n {
        for c in 0..3 {
            s[c] += buf[i * 4 + c] as f64;
        }
    }
    if n > 0 {
        for c in 0..3 {
            s[c] /= n as f64;
        }
    }
    s
}

fn diff_channels(a: &[f32], b: &[f32], ch: usize) -> (f32, f64) {
    let n = a.len().min(b.len()) / 4;
    let mut max = 0.0f32;
    let mut sum = 0.0f64;
    let mut count = 0u64;
    for i in 0..n {
        for c in 0..ch {
            let d = (a[i * 4 + c] - b[i * 4 + c]).abs();
            if d > max {
                max = d;
            }
            sum += d as f64;
            count += 1;
        }
    }
    let mean = if count == 0 { 0.0 } else { sum / count as f64 };
    (max, mean)
}

/// darktable exposure: white = 2^(-ev), scale = 1/(white - black), out = (in - black) * scale.
fn apply_exposure(buf: &mut [f32], channels: usize, ev: f64, black: f64) {
    let white = (-ev).exp2();
    let scale = 1.0 / (white - black);
    let n = buf.len() / 4;
    for i in 0..n {
        for c in 0..channels {
            let v = buf[i * 4 + c] as f64;
            buf[i * 4 + c] = ((v - black) * scale) as f32;
        }
    }
}

fn pct(xs: &[f64], p: f64) -> f64 {
    if xs.is_empty() {
        return 0.0;
    }
    let mut v = xs.to_vec();
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let rank = (p * (v.len() as f64 - 1.0)).round() as usize;
    v[rank.min(v.len() - 1)]
}

fn js(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '\\' => o.push_str("\\\\"),
            '"' => o.push_str("\\\""),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn fwd(p: &Path) -> String {
    p.display().to_string().replace('\\', "/")
}

struct OracleRec {
    name: String,
    raw: String,
    xmp: Option<String>,
    file: String,
    w: i32,
    h: i32,
    render_s: f64,
    mean: [f64; 3],
}

fn main() {
    let mode = std::env::args().nth(1).unwrap_or_else(|| "all".into());
    let p = paths();
    fs::create_dir_all(&p.work).unwrap();
    fs::create_dir_all(&p.cfg).unwrap();
    fs::create_dir_all(&p.cache).unwrap();

    println!("hash before");
    let hash_leica_before = sha256(&p.leica);
    let hash_canon_before = sha256(&p.canon);
    println!("  leica {hash_leica_before}");
    println!("  canon {hash_canon_before}");

    dt_bridge::prepend_dll_path(&[&p.dt_bin, &p.ucrt]);
    let mut bridge = Bridge::open(&p.dll).unwrap_or_else(|e| panic!("{e}"));
    let t0 = Instant::now();
    bridge
        .init(&p.datadir, &p.cfg.display().to_string(), &p.cache.display().to_string())
        .unwrap_or_else(|e| panic!("{e}"));
    let init_s = t0.elapsed().as_secs_f64();
    println!("init_s {init_s:.3}");

    let mut buf = vec![0f32; 7000 * 4700 * 4];
    let mut oracle = Vec::new();
    let mut notes = Vec::new();

    let leica = run_fixture(
        &bridge,
        &mut buf,
        "leica",
        &p.leica,
        "dng",
        &p,
        &mut oracle,
        &mut notes,
        &mode,
    );
    let canon = if mode == "smoke" {
        None
    } else {
        Some(run_fixture(
            &bridge,
            &mut buf,
            "canon",
            &p.canon,
            "cr3",
            &p,
            &mut oracle,
            &mut notes,
            &mode,
        ))
    };

    println!("hash after");
    let hash_leica_after = sha256(&p.leica);
    let hash_canon_after = sha256(&p.canon);
    println!("  leica {hash_leica_after}");
    println!("  canon {hash_canon_after}");

    let manifest = p.work.join("manifest.json");
    write_manifest(
        &manifest,
        init_s,
        &hash_leica_before,
        &hash_canon_before,
        &hash_leica_after,
        &hash_canon_after,
        &oracle,
        &leica,
        canon.as_ref(),
        &notes,
    );
    println!("wrote {}", manifest.display());
    bridge.shutdown();
}

struct FixtureOut {
    name: String,
    first_render_s: f64,
    history: String,
    auto_exposure: f64,
    auto_black: f64,
    auto_bias: f64,
    auto_hilite: f64,
    sigmoid_contrast: f64,
    seam_e1_max: f32,
    seam_e1_mean: f64,
    seam_e1_black_max: f32,
    seam_e1_w: i32,
    seam_e1_h: i32,
    set_vs_xmp_max: f32,
    set_vs_xmp_mean: f64,
    sigmoid_max: f32,
    sigmoid_mean: f64,
    sigmoid_readback: f64,
    slider_w: i32,
    slider_h: i32,
    slider_render: Vec<f64>,
    slider_set: Vec<f64>,
    seam_tap_max: f32,
    seam_tap_mean: f64,
    seam_tap_all_max: f32,
    seam_final_max: f32,
    seam_final_mean: f64,
    seam_tw: i32,
    seam_th: i32,
}

fn run_fixture(
    bridge: &Bridge,
    buf: &mut [f32],
    name: &str,
    raw: &str,
    ext: &str,
    p: &Paths,
    oracle: &mut Vec<OracleRec>,
    notes: &mut Vec<String>,
    mode: &str,
) -> FixtureOut {
    println!("== {name} stock ==");
    let dst = p.work.join(format!("{name}_stock.{ext}"));
    copy_raw(raw, &dst);
    let id = bridge.load_image(&dst.display().to_string()).unwrap();
    let t = Instant::now();
    let (w, h) = bridge.render(id, 0, 0, buf).unwrap();
    let first_render_s = t.elapsed().as_secs_f64();
    let stock = owned(buf, w, h);
    let mean = mean_rgb(&stock);
    println!("  full {w}x{h} in {first_render_s:.3}s mean {mean:?}");
    let file = p.work.join(format!("{name}_stock.f32"));
    write_f32(&file, &stock);
    oracle.push(OracleRec {
        name: format!("{name}/stock"),
        raw: raw.to_string(),
        xmp: None,
        file: fwd(&file),
        w,
        h,
        render_s: first_render_s,
        mean,
    });

    if mode == "smoke" {
        return empty_out(name, first_render_s, w, h);
    }

    println!("== {name} preview baseline ==");
    let (pw, ph) = bridge.render(id, 1600, 0, buf).unwrap();
    let preview = owned(buf, pw, ph);
    println!("  preview {pw}x{ph}");

    let auto_exposure = bridge.get_param(id, "exposure", "exposure").unwrap();
    let auto_black = bridge.get_param(id, "exposure", "black").unwrap();
    let auto_bias = bridge.get_param(id, "exposure", "compensate_exposure_bias").unwrap();
    let auto_hilite = bridge.get_param(id, "exposure", "compensate_hilite_pres").unwrap();
    let sigmoid_contrast = match bridge.get_param(id, "sigmoid", "contrast") {
        Ok(v) => v,
        Err(e) => {
            notes.push(format!("{name} contrast alias: {e}"));
            bridge.get_param(id, "sigmoid", "middle_grey_contrast").unwrap()
        }
    };
    let history = bridge.history(id).unwrap();
    println!("  auto exposure={auto_exposure} black={auto_black} bias={auto_bias} hilite={auto_hilite} sigmoid={sigmoid_contrast}");
    println!("  history:\n{history}");

    println!("== {name} seam E1 (disable exposure, scale the export) ==");
    bridge.set_enabled(id, "exposure", false).unwrap();
    let t = Instant::now();
    let (w2, h2) = bridge.render(id, 0, 0, buf).unwrap();
    println!("  disabled full in {:.3}s", t.elapsed().as_secs_f64());
    assert_eq!((w, h), (w2, h2), "E1 size");
    let disabled = owned(buf, w2, h2);
    let mut scaled = disabled.clone();
    apply_exposure(&mut scaled, 3, auto_exposure, 0.0);
    let (seam_e1_max, seam_e1_mean) = diff_channels(&stock, &scaled, 3);
    let mut scaled_b = disabled;
    apply_exposure(&mut scaled_b, 3, auto_exposure, auto_black);
    let (seam_e1_black_max, _) = diff_channels(&stock, &scaled_b, 3);
    println!("  E1 max {seam_e1_max:.6e} mean {seam_e1_mean:.6e} (with black max {seam_e1_black_max:.6e})");
    drop(stock);
    drop(scaled);
    drop(scaled_b);

    println!("== {name} exposure xmp ==");
    let (exp_buf, exp_rec) = render_case(bridge, buf, name, raw, ext, Some(&p.xmp_exp), "exposure", p);
    let (exp_w, exp_h) = (exp_rec.w, exp_rec.h);
    oracle.push(exp_rec);

    println!("== {name} color balance rgb xmp ==");
    let (_cbr, cbr_rec) = render_case(bridge, buf, name, raw, ext, Some(&p.xmp_cbr), "cbrgb", p);
    oracle.push(cbr_rec);

    println!("== {name} set_param reproduces exposure xmp ==");
    let (ew, eh) = (exp_w, exp_h);
    let dst = p.work.join(format!("{name}_setexp.{ext}"));
    copy_raw(raw, &dst);
    let sid = bridge.load_image(&dst.display().to_string()).unwrap();
    for (field, value) in [
        ("mode", 0.0),
        ("black", 0.0),
        ("exposure", 1.0),
        ("deflicker_percentile", 50.0),
        ("deflicker_target_level", -4.0),
        ("compensate_exposure_bias", 0.0),
        ("compensate_hilite_pres", 1.0),
    ] {
        bridge.set_param(sid, "exposure", field, value).unwrap_or_else(|e| {
            panic!("{name} set {field}: {e}");
        });
    }
    let (sw, sh) = bridge.render(sid, 0, 0, buf).unwrap();
    assert_eq!((sw, sh), (ew, eh), "set_param size");
    let set_pix = owned(buf, sw, sh);
    let (set_vs_xmp_max, set_vs_xmp_mean) = diff_channels(&exp_buf, &set_pix, 3);
    println!("  set_param vs xmp max {set_vs_xmp_max:.6e} mean {set_vs_xmp_mean:.6e}");
    drop(exp_buf);
    drop(set_pix);

    println!("== {name} sigmoid contrast ==");
    let dst = p.work.join(format!("{name}_sigmoid.{ext}"));
    copy_raw(raw, &dst);
    let gid = bridge.load_image(&dst.display().to_string()).unwrap();
    bridge.set_param(gid, "sigmoid", "contrast", 3.0).unwrap_or_else(|e| {
        panic!("sigmoid contrast: {e}");
    });
    let sigmoid_readback = bridge.get_param(gid, "sigmoid", "contrast").unwrap();
    let (gw, gh) = bridge.render(gid, 1600, 0, buf).unwrap();
    assert_eq!((gw, gh), (pw, ph), "sigmoid preview size");
    let gpix = owned(buf, gw, gh);
    let (sigmoid_max, sigmoid_mean) = diff_channels(&preview, &gpix, 3);
    println!("  readback {sigmoid_readback} vs stock preview max {sigmoid_max:.6e}");
    drop(preview);
    drop(gpix);

    println!("== {name} slider x50 at 1600 ==");
    let dst = p.work.join(format!("{name}_slider.{ext}"));
    copy_raw(raw, &dst);
    let lid = bridge.load_image(&dst.display().to_string()).unwrap();
    let mut slider_render = Vec::with_capacity(50);
    let mut slider_set = Vec::with_capacity(50);
    let mut slider_w = 0;
    let mut slider_h = 0;
    for i in 0..50 {
        let ev = -2.0 + i as f64 * (4.0 / 49.0);
        let t_set = Instant::now();
        bridge.set_param(lid, "exposure", "exposure", ev).unwrap();
        let set_s = t_set.elapsed().as_secs_f64();
        let t_r = Instant::now();
        let (rw, rh) = bridge.render(lid, 1600, 0, buf).unwrap();
        let ren_s = t_r.elapsed().as_secs_f64();
        slider_w = rw;
        slider_h = rh;
        slider_set.push(set_s);
        slider_render.push(ren_s);
        if i == 0 || i % 10 == 9 {
            println!("  [{i}] set {set_s:.3}s render {ren_s:.3}s {rw}x{rh} ev {ev:.3}");
        }
    }

    println!("== {name} seam E2 (pure *2 at the exposure tap) ==");
    let dst = p.work.join(format!("{name}_seam.{ext}"));
    copy_raw(raw, &dst);
    let eid = bridge.load_image(&dst.display().to_string()).unwrap();
    bridge.set_param(eid, "exposure", "mode", 0.0).unwrap();
    bridge.set_param(eid, "exposure", "black", 0.0).unwrap();
    bridge.set_param(eid, "exposure", "compensate_exposure_bias", 0.0).unwrap();
    bridge.set_param(eid, "exposure", "compensate_hilite_pres", 0.0).unwrap();
    bridge.set_param(eid, "exposure", "exposure", 1.0).unwrap();
    let (fw, fh) = bridge.render(eid, 1600, 0, buf).unwrap();
    let with_final = owned(buf, fw, fh);
    let (tw, th) = bridge.render_filter(eid, 1600, 0, Some("pre:exposure"), buf).unwrap();
    let with_tap = owned(buf, tw, th);
    bridge.set_enabled(eid, "exposure", false).unwrap();
    let (fw2, fh2) = bridge.render(eid, 1600, 0, buf).unwrap();
    assert_eq!((fw, fh), (fw2, fh2));
    let mut without_final = owned(buf, fw2, fh2);
    let (tw2, th2) = bridge.render_filter(eid, 1600, 0, Some("pre:exposure"), buf).unwrap();
    assert_eq!((tw, th), (tw2, th2), "tap size");
    let mut without_tap = owned(buf, tw2, th2);
    apply_exposure(&mut without_tap, 4, 1.0, 0.0);
    apply_exposure(&mut without_final, 3, 1.0, 0.0);
    let (seam_tap_max, seam_tap_mean) = diff_channels(&with_tap, &without_tap, 3);
    let (seam_tap_all_max, _) = diff_channels(&with_tap, &without_tap, 4);
    let (seam_final_max, seam_final_mean) = diff_channels(&with_final, &without_final, 3);
    println!(
        "  tap {tw}x{th} rgb max {seam_tap_max:.6e} mean {seam_tap_mean:.6e} all-ch max {seam_tap_all_max:.6e}"
    );
    println!("  final rgb max {seam_final_max:.6e} mean {seam_final_mean:.6e}");

    FixtureOut {
        name: name.into(),
        first_render_s,
        history,
        auto_exposure,
        auto_black,
        auto_bias,
        auto_hilite,
        sigmoid_contrast,
        seam_e1_max,
        seam_e1_mean,
        seam_e1_black_max,
        seam_e1_w: w,
        seam_e1_h: h,
        set_vs_xmp_max,
        set_vs_xmp_mean,
        sigmoid_max,
        sigmoid_mean,
        sigmoid_readback,
        slider_w,
        slider_h,
        slider_render,
        slider_set,
        seam_tap_max,
        seam_tap_mean,
        seam_tap_all_max,
        seam_final_max,
        seam_final_mean,
        seam_tw: tw,
        seam_th: th,
    }
}

fn render_case(
    bridge: &Bridge,
    buf: &mut [f32],
    name: &str,
    raw: &str,
    ext: &str,
    xmp: Option<&str>,
    tag: &str,
    p: &Paths,
) -> (Vec<f32>, OracleRec) {
    let dst = p.work.join(format!("{name}_{tag}.{ext}"));
    copy_raw(raw, &dst);
    let id = bridge.load_image(&dst.display().to_string()).unwrap();
    if let Some(x) = xmp {
        bridge.apply_xmp(id, x).unwrap();
    }
    let t = Instant::now();
    let (w, h) = bridge.render(id, 0, 0, buf).unwrap();
    let render_s = t.elapsed().as_secs_f64();
    let pix = owned(buf, w, h);
    let mean = mean_rgb(&pix);
    println!("  {tag} {w}x{h} in {render_s:.3}s mean {mean:?}");
    let file = p.work.join(format!("{name}_{tag}.f32"));
    write_f32(&file, &pix);
    let rec = OracleRec {
        name: format!("{name}/{tag}"),
        raw: raw.to_string(),
        xmp: xmp.map(|s| s.to_string()),
        file: fwd(&file),
        w,
        h,
        render_s,
        mean,
    };
    (pix, rec)
}

fn empty_out(name: &str, first_render_s: f64, w: i32, h: i32) -> FixtureOut {
    FixtureOut {
        name: name.into(),
        first_render_s,
        history: String::new(),
        auto_exposure: 0.0,
        auto_black: 0.0,
        auto_bias: 0.0,
        auto_hilite: 0.0,
        sigmoid_contrast: 0.0,
        seam_e1_max: 0.0,
        seam_e1_mean: 0.0,
        seam_e1_black_max: 0.0,
        seam_e1_w: w,
        seam_e1_h: h,
        set_vs_xmp_max: 0.0,
        set_vs_xmp_mean: 0.0,
        sigmoid_max: 0.0,
        sigmoid_mean: 0.0,
        sigmoid_readback: 0.0,
        slider_w: 0,
        slider_h: 0,
        slider_render: Vec::new(),
        slider_set: Vec::new(),
        seam_tap_max: 0.0,
        seam_tap_mean: 0.0,
        seam_tap_all_max: 0.0,
        seam_final_max: 0.0,
        seam_final_mean: 0.0,
        seam_tw: 0,
        seam_th: 0,
    }
}

fn write_manifest(
    path: &Path,
    init_s: f64,
    hb_l: &str,
    hb_c: &str,
    ha_l: &str,
    ha_c: &str,
    oracle: &[OracleRec],
    leica: &FixtureOut,
    canon: Option<&FixtureOut>,
    notes: &[String],
) {
    let mut s = String::new();
    s.push_str("{\n");
    s.push_str(&format!("  \"init_s\": {init_s:.6},\n"));
    s.push_str(&format!(
        "  \"hashes_before\": {{\"leica\": {}, \"canon\": {}}},\n",
        js(hb_l),
        js(hb_c)
    ));
    s.push_str(&format!(
        "  \"hashes_after\": {{\"leica\": {}, \"canon\": {}}},\n",
        js(ha_l),
        js(ha_c)
    ));
    s.push_str("  \"oracle\": [\n");
    for (i, o) in oracle.iter().enumerate() {
        let xmp = match &o.xmp {
            Some(x) => js(x),
            None => "null".into(),
        };
        s.push_str(&format!(
            "    {{\"name\": {}, \"raw\": {}, \"xmp\": {xmp}, \"file\": {}, \"w\": {}, \"h\": {}, \"render_s\": {:.6}, \"mean_rgb\": [{:.8}, {:.8}, {:.8}]}}",
            js(&o.name),
            js(&o.raw),
            js(&o.file),
            o.w,
            o.h,
            o.render_s,
            o.mean[0],
            o.mean[1],
            o.mean[2]
        ));
        if i + 1 != oracle.len() {
            s.push(',');
        }
        s.push('\n');
    }
    s.push_str("  ],\n  \"fixtures\": [\n");
    s.push_str(&fixture_json(leica));
    if let Some(c) = canon {
        s.push_str(",\n");
        s.push_str(&fixture_json(c));
    }
    s.push_str("\n  ],\n  \"notes\": [");
    for (i, n) in notes.iter().enumerate() {
        if i > 0 {
            s.push_str(", ");
        }
        s.push_str(&js(n));
    }
    s.push_str("]\n}\n");
    fs::write(path, s).unwrap();
}

fn num_min(xs: &[f64]) -> f64 {
    xs.iter().copied().reduce(f64::min).unwrap_or(0.0)
}
fn num_max(xs: &[f64]) -> f64 {
    xs.iter().copied().reduce(f64::max).unwrap_or(0.0)
}

fn fixture_json(f: &FixtureOut) -> String {
    let renders: Vec<String> = f.slider_render.iter().map(|v| format!("{v:.6}")).collect();
    let sets: Vec<String> = f.slider_set.iter().map(|v| format!("{v:.6}")).collect();
    let round: Vec<f64> = f
        .slider_render
        .iter()
        .zip(&f.slider_set)
        .map(|(r, s)| r + s)
        .collect();
    format!(
        concat!(
            "    {{\"name\": {name}, \"first_render_s\": {first:.6}, ",
            "\"auto\": {{\"exposure\": {ev:.8}, \"black\": {black:.8}, ",
            "\"compensate_exposure_bias\": {bias:.1}, \"compensate_hilite_pres\": {hilite:.1}, ",
            "\"sigmoid_contrast\": {sig:.8}}}, ",
            "\"history\": {hist}, ",
            "\"seam_e1\": {{\"w\": {e1w}, \"h\": {e1h}, ",
            "\"max_abs_ev_only\": {e1max:.8e}, \"mean_abs_ev_only\": {e1mean:.8e}, ",
            "\"max_abs_with_black\": {e1b:.8e}}}, ",
            "\"set_param_vs_xmp\": {{\"max_abs\": {sx:.8e}, \"mean_abs\": {sm:.8e}}}, ",
            "\"sigmoid\": {{\"readback\": {sr:.8}, \"max_abs_vs_preview\": {smax:.8e}, \"mean_abs\": {smean:.8e}}}, ",
            "\"slider\": {{\"w\": {sw}, \"h\": {sh}, \"n\": {n}, ",
            "\"render_p50\": {rp50:.6}, \"render_p95\": {rp95:.6}, ",
            "\"render_min\": {rmin:.6}, \"render_max\": {rmax:.6}, ",
            "\"set_p50\": {sp50:.6}, \"set_p95\": {sp95:.6}, ",
            "\"round_p50\": {op50:.6}, \"round_p95\": {op95:.6}, ",
            "\"render_s\": [{renders}], \"set_s\": [{sets}]}}, ",
            "\"seam_e2\": {{\"w\": {tw}, \"h\": {th}, ",
            "\"tap_rgb_max\": {tmax:.8e}, \"tap_rgb_mean\": {tmean:.8e}, ",
            "\"tap_all_max\": {tall:.8e}, \"final_rgb_max\": {fmax:.8e}, \"final_rgb_mean\": {fmean:.8e}}}}}"
        ),
        name = js(&f.name),
        first = f.first_render_s,
        ev = f.auto_exposure,
        black = f.auto_black,
        bias = f.auto_bias,
        hilite = f.auto_hilite,
        sig = f.sigmoid_contrast,
        hist = js(&f.history),
        e1w = f.seam_e1_w,
        e1h = f.seam_e1_h,
        e1max = f.seam_e1_max,
        e1mean = f.seam_e1_mean,
        e1b = f.seam_e1_black_max,
        sx = f.set_vs_xmp_max,
        sm = f.set_vs_xmp_mean,
        sr = f.sigmoid_readback,
        smax = f.sigmoid_max,
        smean = f.sigmoid_mean,
        sw = f.slider_w,
        sh = f.slider_h,
        n = f.slider_render.len(),
        rp50 = pct(&f.slider_render, 0.50),
        rp95 = pct(&f.slider_render, 0.95),
        rmin = num_min(&f.slider_render),
        rmax = num_max(&f.slider_render),
        sp50 = pct(&f.slider_set, 0.50),
        sp95 = pct(&f.slider_set, 0.95),
        op50 = pct(&round, 0.50),
        op95 = pct(&round, 0.95),
        renders = renders.join(", "),
        sets = sets.join(", "),
        tw = f.seam_tw,
        th = f.seam_th,
        tmax = f.seam_tap_max,
        tmean = f.seam_tap_mean,
        tall = f.seam_tap_all_max,
        fmax = f.seam_final_max,
        fmean = f.seam_final_mean,
    )
}
