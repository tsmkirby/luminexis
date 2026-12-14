//! P1-03: per-module oracle fixtures (input/output of a darktable IOP inside the real pipe).
use dt_bridge::Bridge;
use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;

const ROOT: &str = r"C:\Dev\LUMINEXIS";
const LEICA: &str = r"C:\Users\tsmki\AppData\Local\Temp\claude\ff880137324c2f54\b3604184-b6e5-4642-8a0b-9a7b4f1e0e71\scratchpad\raw_dl\leica_m10.dng";
const Z62: &str = "C:\\Dev\\LUMINEXIS_data\\corpus\\nikon\\Nikon_-_Z_6_2_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF";
const FIT: i32 = 512;

fn sha256_bytes(b: &[u8]) -> String {
    let k: [u32; 64] = [
        0x428a2f98,0x71374491,0xb5c0fbcf,0xe9b5dba5,0x3956c25b,0x59f111f1,0x923f82a4,0xab1c5ed5,0xd807aa98,0x12835b01,0x243185be,0x550c7dc3,0x72be5d74,0x80deb1fe,0x9bdc06a7,0xc19bf174,
        0xe49b69c1,0xefbe4786,0x0fc19dc6,0x240ca1cc,0x2de92c6f,0x4a7484aa,0x5cb0a9dc,0x76f988da,0x983e5152,0xa831c66d,0xb00327c8,0xbf597fc7,0xc6e00bf3,0xd5a79147,0x06ca6351,0x14292967,
        0x27b70a85,0x2e1b2138,0x4d2c6dfc,0x53380d13,0x650a7354,0x766a0abb,0x81c2c92e,0x92722c85,0xa2bfe8a1,0xa81a664b,0xc24b8b70,0xc76c51a3,0xd192e819,0xd6990624,0xf40e3585,0x106aa070,
        0x19a4c116,0x1e376c08,0x2748774c,0x34b0bcb5,0x391c0cb3,0x4ed8aa4a,0x5b9cca4f,0x682e6ff3,0x748f82ee,0x78a5636f,0x84c87814,0x8cc70208,0x90befffa,0xa4506ceb,0xbef9a3f7,0xc67178f2];
    let mut h: [u32; 8] = [0x6a09e667,0xbb67ae85,0x3c6ef372,0xa54ff53a,0x510e527f,0x9b05688c,0x1f83d9ab,0x5be0cd19];
    let mut m = b.to_vec();
    m.push(0x80);
    while m.len() % 64 != 56 { m.push(0); }
    m.extend_from_slice(&((b.len() as u64) * 8).to_be_bytes());
    for c in m.chunks(64) {
        let mut w = [0u32; 64];
        for i in 0..16 { w[i] = u32::from_be_bytes([c[4*i], c[4*i+1], c[4*i+2], c[4*i+3]]); }
        for i in 16..64 {
            let s0 = w[i-15].rotate_right(7) ^ w[i-15].rotate_right(18) ^ (w[i-15] >> 3);
            let s1 = w[i-2].rotate_right(17) ^ w[i-2].rotate_right(19) ^ (w[i-2] >> 10);
            w[i] = w[i-16].wrapping_add(s0).wrapping_add(w[i-7]).wrapping_add(s1);
        }
        let mut v = h;
        for i in 0..64 {
            let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
            let ch = (v[4] & v[5]) ^ (!v[4] & v[6]);
            let t1 = v[7].wrapping_add(s1).wrapping_add(ch).wrapping_add(k[i]).wrapping_add(w[i]);
            let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
            let mj = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
            let t2 = s0.wrapping_add(mj);
            v = [t1.wrapping_add(t2), v[0], v[1], v[2], v[3].wrapping_add(t1), v[4], v[5], v[6]];
        }
        for i in 0..8 { h[i] = h[i].wrapping_add(v[i]); }
    }
    h.iter().map(|x| format!("{x:08x}")).collect()
}

fn bytes_of(buf: &[f32]) -> Vec<u8> {
    let mut o = Vec::with_capacity(buf.len() * 4);
    for x in buf { o.extend_from_slice(&x.to_le_bytes()); }
    o
}

struct Tap { w: i32, h: i32, px: Vec<f32> }

fn tap(b: &Bridge, id: i32, op: &str, on: bool, buf: &mut Vec<f32>) -> Tap {
    b.set_enabled(id, op, on).unwrap();
    let (w, h) = b.render_filter(id, FIT, FIT, Some(&format!("pre:{op}")), buf).unwrap();
    Tap { w, h, px: buf[..(w * h * 4) as usize].to_vec() }
}

/// RGB max |b-a|, RGB mean |b-a|, alpha max |b-a|
fn stats(a: &[f32], bb: &[f32]) -> (f32, f64, f32) {
    let (mut mx, mut sum, mut amx, mut n) = (0f32, 0f64, 0f32, 0u64);
    for (p, q) in a.chunks(4).zip(bb.chunks(4)) {
        for c in 0..3 { let d = (q[c] - p[c]).abs(); if d > mx { mx = d; } sum += d as f64; n += 1; }
        amx = amx.max((q[3] - p[3]).abs());
    }
    (mx, sum / n as f64, amx)
}

struct Spec { name: String, set: Vec<(String, f64)> }

fn cb_defaults() -> Vec<(String, f64)> {
    let mut v = vec![];
    for r in ["shadows", "midtones", "highlights", "global"] {
        for s in ["Y", "C", "H"] { v.push((format!("{r}_{s}"), 0.0)); }
    }
    for (n, d) in [("shadows_weight",1.0),("white_fulcrum",0.0),("highlights_weight",1.0),("chroma_shadows",0.0),("chroma_highlights",0.0),
        ("chroma_global",0.0),("chroma_midtones",0.0),("saturation_global",0.0),("saturation_highlights",0.0),("saturation_midtones",0.0),
        ("saturation_shadows",0.0),("hue_angle",0.0),("brilliance_global",0.0),("brilliance_highlights",0.0),("brilliance_midtones",0.0),
        ("brilliance_shadows",0.0),("mask_grey_fulcrum",0.1845),("vibrance",0.0),("grey_fulcrum",0.1845),("contrast",0.0),("saturation_formula",1.0)] {
        v.push((n.to_string(), d));
    }
    v
}
fn with(mut base: Vec<(String, f64)>, o: &[(&str, f64)]) -> Vec<(String, f64)> {
    for (k, v) in o { let e = base.iter_mut().find(|(n, _)| n == k).unwrap_or_else(|| panic!("no field {k}")); e.1 = *v; }
    base
}
fn cb_cases() -> Vec<Spec> {
    let d = cb_defaults();
    let c = |n: &str, o: &[(&str, f64)]| Spec { name: n.into(), set: with(d.clone(), o) };
    vec![
        c("c1_defaults", &[]),
        c("c2_vibrance_p0.5", &[("vibrance", 0.5)]),
        c("c3_saturation_global_p0.3", &[("saturation_global", 0.3)]),
        c("c4_chroma_global_m0.3", &[("chroma_global", -0.3)]),
        c("c5_shadows_lift_h200_c0.2", &[("shadows_H", 200.0), ("shadows_C", 0.2)]),
        c("c6_highlights_gain_h40_c0.2", &[("highlights_H", 40.0), ("highlights_C", 0.2)]),
        c("c7_contrast_p0.2", &[("contrast", 0.2)]),
        c("c8_combined", &[("vibrance", 0.3), ("saturation_global", 0.2), ("chroma_global", -0.1), ("shadows_H", 200.0), ("shadows_C", 0.15),
            ("midtones_H", 120.0), ("midtones_C", 0.1), ("highlights_H", 40.0), ("highlights_C", 0.15), ("contrast", 0.15), ("hue_angle", 20.0),
            ("brilliance_global", 0.2), ("saturation_shadows", -0.2), ("chroma_highlights", 0.2)]),
        c("c9_saturation_formula0_sat_p0.3", &[("saturation_formula", 0.0), ("saturation_global", 0.3)]),
    ]
}

type Nodes = Vec<(f64, f64)>;
fn rc_set(nodes: [Nodes; 3], types: [f64; 3], auto: f64, comp: f64, pres: f64) -> Vec<(String, f64)> {
    let mut v = vec![];
    for ch in 0..3 {
        for i in 0..20 {
            let (x, y) = nodes[ch].get(i).copied().unwrap_or((0.0, 0.0));
            v.push((format!("curve_nodes[{ch}][{i}].x"), x));
            v.push((format!("curve_nodes[{ch}][{i}].y"), y));
        }
    }
    for ch in 0..3 { v.push((format!("curve_num_nodes[{ch}]"), nodes[ch].len() as f64)); }
    for ch in 0..3 { v.push((format!("curve_type[{ch}]"), types[ch])); }
    v.push(("curve_autoscale".into(), auto));
    v.push(("compensate_middle_grey".into(), comp));
    v.push(("preserve_colors".into(), pres));
    v
}
fn rc_cases() -> Vec<Spec> {
    let id = || vec![(0.0, 0.0), (1.0, 1.0)];
    let s = || vec![(0.0, 0.0), (0.25, 0.15), (0.5, 0.5), (0.75, 0.87), (1.0, 1.0)];
    let clip = || vec![(0.0, 0.15), (0.4, 1.0), (1.0, 1.0)];
    let red = || vec![(0.0, 0.0), (0.3, 0.45), (1.0, 1.0)];
    let mh = 1.0; // MONOTONE_HERMITE
    let lin = |n: Nodes, t: f64, comp: f64, pres: f64| rc_set([n, id(), id()], [t; 3], 0.0, comp, pres);
    let mut v = vec![
        Spec { name: "r1_default_identity".into(), set: lin(id(), mh, 0.0, 1.0) },
        Spec { name: "r2_s_curve_linked".into(), set: lin(s(), mh, 0.0, 1.0) },
        Spec { name: "r3_red_lift_independent".into(), set: rc_set([red(), id(), id()], [mh; 3], 1.0, 0.0, 1.0) },
        Spec { name: "r4_clipping_curve_linked".into(), set: lin(clip(), mh, 0.0, 1.0) },
        Spec { name: "r5_s_curve_compensate_middle_grey".into(), set: lin(s(), mh, 1.0, 1.0) },
        Spec { name: "r6_s_curve_catmull_rom".into(), set: lin(s(), 0.0, 0.0, 1.0) },
        Spec { name: "r7_s_curve_cubic_spline".into(), set: lin(s(), 2.0, 0.0, 1.0) },
        Spec { name: "r8_red_lift_independent_compensate_mg".into(), set: rc_set([red(), id(), id()], [mh; 3], 1.0, 1.0, 1.0) },
    ];
    let names = ["none", "luminance", "max", "average", "sum", "norm", "power"];
    for p in 0..=6usize {
        v.push(Spec { name: format!("p{p}_preserve_{}_s_curve", names[p]), set: lin(s(), mh, 0.0, p as f64) });
    }
    v
}

fn json_params(read: &[(String, f64)]) -> String {
    let mut s = String::from("{");
    for (i, (k, v)) in read.iter().enumerate() {
        if i > 0 { s.push_str(", "); }
        let _ = write!(s, "\"{k}\": {}", *v as f32);
    }
    s.push('}');
    s
}

fn main() {
    let root = PathBuf::from(ROOT);
    let tool = root.join("tools/module_oracle");
    let work = tool.join("work");
    fs::create_dir_all(&work).unwrap();
    let fixroot = root.join("ports/fixtures");
    dt_bridge::prepend_dll_path(&[r"C:\Dev\LUMINEXIS\spikes\s4_dt_build\install\bin", r"C:\msys64\ucrt64\bin"]);

    let leica_b = fs::read(LEICA).unwrap();
    let z_b = fs::read(Z62).expect("read Z 6_2 ADS");
    let (hl0, hz0) = (sha256_bytes(&leica_b), sha256_bytes(&z_b));
    println!("hash before leica {hl0}\nhash before z62 {hz0} ({} bytes)", z_b.len());
    let images = [("leica_m10", "dng", leica_b), ("nikon_z6_2", "nef", z_b)];
    let mut copies = vec![];
    for (n, e, b) in &images {
        let p = work.join(format!("{n}.{e}"));
        let _ = fs::remove_file(format!("{}.xmp", p.display()));
        fs::write(&p, b).unwrap();
        copies.push(p);
    }

    let mut br = Bridge::open(&tool.join("bin/dtbridge.dll")).unwrap();
    br.init(r"C:\Dev\LUMINEXIS\spikes\s4_dt_build\install\share\darktable",
        &tool.join("dtcfg").display().to_string(), &tool.join("dtcache").display().to_string()).unwrap();
    let mut buf = vec![0f32; 1100 * 1100 * 4];
    let mut tapnotes = String::new();

    let xmp_hdr = r#"<?xml version="1.0" encoding="UTF-8"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/" x:xmptk="XMP Core 4.4.0-Exiv2">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about="" xmlns:xmp="http://ns.adobe.com/xap/1.0/" xmlns:darktable="http://darktable.sf.net/"
   darktable:xmp_version="5" darktable:raw_params="0" darktable:auto_presets_applied="0" darktable:history_end="1">
   <darktable:history><rdf:Seq>"#;
    let xmp_ftr = "</rdf:Seq></darktable:history>\n  </rdf:Description>\n </rdf:RDF>\n</x:xmpmeta>\n";
    let blend = "gz11eJxjYGBgkGAAgRNODESDBnsIHll8ALZBGQQ=";
    let mkxmp = |op: &str, ver: u32, size: usize| {
        format!("{xmp_hdr}<rdf:li darktable:num=\"0\" darktable:operation=\"{op}\" darktable:enabled=\"1\" darktable:modversion=\"{ver}\" darktable:params=\"{}\" darktable:multi_name=\"\" darktable:multi_name_hand_edited=\"0\" darktable:multi_priority=\"0\" darktable:blendop_version=\"14\" darktable:blendop_params=\"{blend}\"/>{xmp_ftr}", "00".repeat(size))
    };
    // blob sizes: colorbalancergb v5 = 33 floats + 1 enum; rgbcurve v1 = 3*20*8 nodes + 3 ints + 3 ints + 3 ints (autoscale, gboolean, norm)
    let xmp_cb = work.join("cb.xmp"); fs::write(&xmp_cb, mkxmp("colorbalancergb", 5, 34 * 4)).unwrap();
    let xmp_rc = work.join("rc.xmp"); fs::write(&xmp_rc, mkxmp("rgbcurve", 1, 480 + 12 + 12 + 12)).unwrap();

    let mut sens = String::new();
    for ((iname, _, _), copy) in images.iter().zip(&copies) {
        let ext = copy.extension().unwrap().to_str().unwrap().to_string();
        // ---- tap semantics proof with exposure (pure x2 multiply) ----
        {
            let c2 = work.join(format!("{iname}_exposure.{ext}"));
            fs::copy(copy, &c2).unwrap();
            let id = br.load_image(&c2.display().to_string()).unwrap();
            let hist0 = br.history(id).unwrap();
            for (f, v) in [("mode",0.0),("black",0.0),("exposure",1.0),("deflicker_percentile",50.0),("deflicker_target_level",-4.0),("compensate_exposure_bias",0.0),("compensate_hilite_pres",0.0)] {
                br.set_param(id, "exposure", f, v).unwrap();
            }
            let wp = br.get_param(id, "colorin", "type_work").unwrap();
            let on = tap(&br, id, "exposure", true, &mut buf);
            let off = tap(&br, id, "exposure", false, &mut buf);
            let (mut mx, mut n) = (0f32, 0usize);
            for (a, b) in off.px.chunks(4).zip(on.px.chunks(4)) { for c in 0..3 { mx = mx.max((b[c] - a[c] * 2.0).abs()); n += 1; } }
            let mean_on: f64 = on.px.chunks(4).map(|p| p[0] as f64).sum::<f64>() / (on.px.len() / 4) as f64;
            let _ = writeln!(tapnotes, "{iname}: {}x{}; history before edits [{}]; colorin type_work={wp}; max|pre:exposure(on) - 2*pre:exposure(off)| = {mx:e} over {n} RGB samples (ev=1, black=0, both compensations off); mean R at pre:exposure(on) = {mean_on:.5}",
                on.w, on.h, hist0.replace('\n', "; ").trim());
            println!("{}", tapnotes.lines().last().unwrap());
        }

        for (op, ver, xmp, cases) in [("colorbalancergb", 5u32, &xmp_cb, cb_cases()), ("rgbcurve", 1u32, &xmp_rc, rc_cases())] {
            let c2 = work.join(format!("{iname}_{op}.{ext}"));
            fs::copy(copy, &c2).unwrap();
            let id = br.load_image(&c2.display().to_string()).unwrap();
            br.apply_xmp(id, &xmp.display().to_string()).unwrap();
            let hist = br.history(id).unwrap();
            println!("{iname} {op} history: {}", hist.replace('\n', "; "));
            let _ = writeln!(tapnotes, "{iname} {op} history after xmp: [{}]", hist.replace('\n', "; ").trim());
            let wp = br.get_param(id, "colorin", "type_work").unwrap_or(-99.0);
            let dir = fixroot.join(op);
            fs::create_dir_all(&dir).unwrap();
            for sp in &cases {
                for (k, v) in &sp.set { br.set_param(id, op, k, *v).unwrap_or_else(|e| panic!("{op}.{k}: {e}")); }
                let read: Vec<(String, f64)> = sp.set.iter().map(|(k, _)| (k.clone(), br.get_param(id, op, k).unwrap())).collect();
                for ((k, want), (_, got)) in sp.set.iter().zip(&read) {
                    assert!((*want as f32 - *got as f32).abs() < 1e-6, "{op}.{k} wanted {want} read {got}");
                }
                let inp = tap(&br, id, op, false, &mut buf);
                let inp2 = tap(&br, id, op, false, &mut buf);
                let out = tap(&br, id, op, true, &mut buf);
                let out2 = tap(&br, id, op, true, &mut buf);
                assert_eq!((inp.w, inp.h), (out.w, out.h));
                let (rep_in, _, _) = stats(&inp.px, &inp2.px);
                let (rep_out, _, _) = stats(&out.px, &out2.px);
                let (mx, mean, amx) = stats(&inp.px, &out.px);
                let case = format!("{iname}__{}", sp.name);
                fs::write(dir.join(format!("{case}.in.f32")), bytes_of(&inp.px)).unwrap();
                fs::write(dir.join(format!("{case}.out.f32")), bytes_of(&out.px)).unwrap();
                let json = format!(
                    "{{\"module\": \"{op}\", \"module_version\": {ver}, \"image\": \"{iname}\", \"case\": \"{}\", \"w\": {}, \"h\": {}, \"channels\": 4, \"layout\": \"RGBA f32 little-endian row-major, alpha unused\", \"tap\": \"pre:{op}\", \"working_profile\": \"linear Rec.2020 (DT_COLORSPACE_LIN_REC2020)\", \"working_profile_enum\": {}, \"params\": {}}}\n",
                    sp.name, inp.w, inp.h, wp as i32, json_params(&read));
                fs::write(dir.join(format!("{case}.json")), json).unwrap();
                let _ = writeln!(sens, "| {op} | {iname} | {} | {}x{} | {:.3e} | {:.3e} | {:.1e} | {:.1e} | {:.1e} |",
                    sp.name, inp.w, inp.h, mx, mean, rep_in, rep_out, amx);
                println!("{case}: max|d| {mx:.4e} mean {mean:.4e} repeat in {rep_in:e} out {rep_out:e}");
            }
        }
    }
    drop(br);
    let (hl1, hz1) = (sha256_bytes(&fs::read(LEICA).unwrap()), sha256_bytes(&fs::read(Z62).unwrap()));
    println!("hash after leica {hl1} z62 {hz1}");
    let report = format!("leica before {hl0}\nleica after  {hl1}\nz62 before {hz0}\nz62 after  {hz1}\n");
    fs::write(work.join("stats.md"), sens).unwrap();
    fs::write(work.join("tapnotes.txt"), tapnotes).unwrap();
    fs::write(work.join("hashes.txt"), report).unwrap();
}
