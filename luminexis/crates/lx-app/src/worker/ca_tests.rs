use super::*;
use lx_semantic::{
    ca::ChromaticAberration,
    mixer::{Band, MixerChannel, MixerId},
};

#[path = "overlay_drags.rs"]
mod overlay_drags;

#[path = "fringe_drags.rs"]
mod fringe_drags;

#[test]
#[ignore = "Offscreen. Set LX_CA_PHOTO, optionally LX_CA_GPU=1 outside sandbox."]
fn ca_drag_benchmark() {
    drag_cases(false);
}

#[test]
#[ignore = "Offscreen additions. Set LX_CA_PHOTO and optionally LX_CA_GPU and LX_CA_STEPS."]
fn additions_drag_benchmark() {
    drag_cases(true);
}

fn repair_grid(count: usize) -> lx_semantic::retouch::Retouch {
    use lx_semantic::retouch::{Patch, Retouch};
    let patches = (0..count).map(|i| Patch {
        id: i as u64 + 1,
        points: vec![[0.37 + (i%10) as f32*0.028, 0.27 + (i/10) as f32*0.03]],
        source: Some([0.04, 0.008]), radius: 0.006, ..Default::default()
    }).collect();
    Retouch { enabled: true, patches }
}

#[test]
#[ignore = "offscreen source selection and CPU window with LX_CA_PHOTO"]
fn repair_source_window() {
    let path = std::path::PathBuf::from(std::env::var_os("LX_CA_PHOTO").unwrap());
    let hash = lx_library::hash_file(&path).unwrap();
    let mut doc = Document::open(&path).unwrap();
    let base = doc.baseline.clone();
    let req = RenderReq { rev: 1, full: false };
    let lut = EncodeLut::new();
    doc.frame(&base,req,&lut,(2880,1620)).unwrap();
    let mut patch=repair_grid(1).patches.remove(0);
    patch.points[0]=[0.5,0.33];
    patch.source=None;
    let start=Instant::now();
    let edit=doc.add_repair(&base,patch).unwrap();
    eprintln!("repair search {:?}", start.elapsed());
    let offset=edit.retouch().patches[0].source.unwrap();
    assert_ne!(offset,[0.,0.]);
    let mut moved=edit.clone();
    moved.set(ControlId::Exposure,0.5);
    let mut reversed=base.clone();
    reversed.set(ControlId::Exposure,0.5);
    reversed.set_retouch(edit.retouch().clone());
    assert!(crate::controller::same_edit(&moved,&reversed));
    let mut hybrid=Hybrid::new();
    let whole=doc.full(&moved).unwrap().linear();
    let view=DetailView{scale:1.,stage:[900.,640.],center:[0.5;2],loupe:None,zooming:false,live:false};
    let (part,roi,_)=doc.develop_view(&mut hybrid,None,&reversed,view,&lut).unwrap();
    let part=part.linear();
    let r=roi.unwrap();
    let x=(r.norm[0]*whole.w as f32).round() as usize;
    let y=(r.norm[1]*whole.h as f32).round() as usize;
    let data=(y..y+part.h as usize).flat_map(|row|{
        let i=4*(row*whole.w as usize+x);
        whole.data[i..i+4*part.w as usize].iter().copied()
    }).collect();
    additions_close(&part,&ImageF32{w:part.w,h:part.h,channels:4,data},"repair window");
    assert_eq!(hash,lx_library::hash_file(&path).unwrap());
}

fn drag_cases(additions: bool) {
    let shared = std::env::var_os("LX_CA_GPU").is_some();
    // Every row gets a new device, pool, document and settings directory.
    let Ok(case) = std::env::var("LX_CA_CASE") else {
        for view in ["fit", "detail", "portrait"] {
            if view == "portrait" && !additions { continue; }
            let axes: &[&str] = if additions {
                &["MoveRepair","MoveSource","ExposureRepairs","Structure","ExposureStructure","ClarityStructure","Exposure","ExposureAgX","ExposureFilmic","ExposureBase","AgX","Sigmoid","Filmic","Reconstruct","ExposureReconstruct","BasePlain","ExposureBasePlain","Base","Amount","Radius","Threshold","Hot"]
            } else { &["Bayer","Remaining","Exposure","Clarity","Mixer"] };
            for &axis in axes {
                for enabled in [false, true] {
                    if additions && !matches!(axis, "Exposure"|"MoveRepair"|"MoveSource"|"ExposureRepairs") && !enabled { continue; }
                    if axis == "Bayer" && !enabled {
                        continue;
                    }
                    let case = format!("{view}/{axis}/{enabled}");
                    assert!(crate::test_support::run_isolated_with(|cmd| {
                        cmd.env("LX_CA_CASE", &case);
                        if shared {
                            cmd.env("LX_TEST_RENDER_ENGINE", "native-vulkan");
                        } else {
                            cmd.env("LX_TEST_RENDER_ENGINE", "native-cpu")
                                .env("LX_GPU", "off");
                        }
                    }));
                }
            }
        }
        return;
    };
    let parts: Vec<_> = case.split('/').collect();
    let [view, axis, enabled] = parts[..] else {
        panic!("invalid CA case")
    };
    let zoom = matches!(view, "detail" | "portrait");
    let enabled = enabled == "true";
    let path = std::path::PathBuf::from(std::env::var_os("LX_CA_PHOTO").unwrap());
    let hash = lx_library::hash_file(&path).unwrap();
    let device = shared.then(|| crate::library_viewport::offscreen_core().unwrap());
    let mut gpu = device
        .as_ref()
        .map(|(_, core)| native_gpu::PreparedGpu::rebuild(core.clone()).unwrap());
    let lut = EncodeLut::new();
    {
        let mut hybrid = Hybrid::new();
        let mut doc = Document::open(&path).unwrap();
        for phase in ["baseline", "switch", "drag"] {
            if phase == "drag" && axis == "Bayer" {
                continue;
            }
            let mut times = Vec::new();
            let mut texture = false;
            let steps = std::env::var("LX_CA_STEPS").ok().and_then(|n| n.parse::<u32>().ok()).unwrap_or(8);
            let steps = if additions { steps.max(100) } else { steps };
            let count = if phase == "drag" { steps } else { 1 };
            let mut first_ms = 0.;
            for step in 0..count {
                if phase == "drag" && step == 0 {
                    std::thread::sleep(std::time::Duration::from_millis(1500));
                }
                let mut state = doc.baseline.clone();
                if view == "portrait" {
                    let mut geometry = state.geometry();
                    geometry.quarter_turns = 1;
                    state.set_geometry(geometry);
                }
                if additions && phase != "baseline" {
                    use lx_semantic::{RenderingCharacter as C,defringe::Control as F};
                    let n = if phase == "drag" {(step % 40) as u8} else {0};
                    match axis {
                        "MoveRepair" | "MoveSource" | "ExposureRepairs" => {
                            let mut edit = repair_grid(if enabled {50} else {1});
                            let p = &mut edit.patches[0];
                            let shift = f32::from(n) / 8256.;
                            match axis {
                                "MoveRepair" => p.points[0][0] += shift,
                                "MoveSource" => p.source.as_mut().unwrap()[0] += shift,
                                _ => state.set(ControlId::Exposure, f64::from(n+1)/20.),
                            }
                            state.set_retouch(edit);
                        }
                        "Structure" => state.set(ControlId::Structure, 20.+f64::from(n)),
                        "ExposureStructure" | "ClarityStructure" | "DehazeStructure" => {
                            state.set(ControlId::Structure, 60.);
                            if axis == "ExposureStructure" { state.set(ControlId::Exposure, f64::from(n+1)/20.); }
                            else if axis == "DehazeStructure" { state.set(ControlId::Dehaze, 20.+f64::from(n)); }
                            else { state.set(ControlId::Clarity, 20.+f64::from(n)); }
                        }
                        "Hot" => state.set_hot_pixels(1+n%2),
                        "Exposure" => state.set_hot_pixels(u8::from(enabled)),
                        "Amount"|"Radius"|"Threshold" => {
                            state.enable_defringe(true);
                            let (id,value) = match axis {
                                "Radius" => (F::Radius,0.7+f32::from(n)/10.),
                                "Threshold" => (F::Threshold,1.+f32::from(n)),
                                _ => (F::PurpleAmount,45.+f32::from(n)),
                            };
                            state.set_defringe(id,value);
                        }
                        _ => {
                            let (c,field) = match axis {
                                "ExposureAgX" => (C::AgX,""),
                                "ExposureFilmic" | "ExposureReconstruct" => (C::Filmic,""),
                                "ExposureBase" | "ExposureBasePlain" => (C::BaseCurve,""),
                                "AgX" => (C::AgX,"curve_contrast_around_pivot"),
                                "Sigmoid" => (C::Sigmoid,"middle_grey_contrast"),
                                "Filmic" | "Reconstruct" => (C::Filmic,"contrast"),
                                "BasePlain" => (C::BaseCurve,"preserve_colors"),
                                "Base" => (C::BaseCurve,"exposure_stops"),
                                _ => panic!("unknown additions axis"),
                            };
                            state.set_character(c);
                            if axis.ends_with("Reconstruct") {
                                state.set_rendering(c.param("enable_highlight_reconstruction").unwrap(),1.);
                            }
                            if matches!(axis, "Base" | "ExposureBase") { state.set_rendering(c.param("exposure_fusion").unwrap(),1.); }
                            if field.is_empty() { state.set(ControlId::Exposure, f64::from(n + 1) / 20.); }
                            else if axis == "BasePlain" { state.set_rendering(c.param(field).unwrap(),f64::from(n % 7)); }
                            else { state.set_rendering(c.param(field).unwrap(),1.+f64::from(n)/40.); }
                        }
                    }
                } else if !additions {
                state.set_chromatic_aberration(ChromaticAberration {
                    raw: phase != "baseline" && enabled && std::env::var_os("LX_CA_NO_RAW").is_none(),
                    amount: if phase == "baseline" || !enabled || axis == "Bayer" || std::env::var_os("LX_CA_NO_RGB").is_some() {
                        0
                    } else if phase == "drag" && axis == "Remaining" {
                        45 + (step % 40) as u8
                    } else {
                        50
                    },
                    ..Default::default()
                });
                }
                if phase == "drag" {
                    match axis {
                        "Exposure" => state.set(ControlId::Exposure, f64::from(step % 40 + 1) / 20.),
                        "Clarity" => state.set(ControlId::Clarity, 20. + f64::from(step)),
                        "Mixer" => state.set_mixer(
                            MixerId::new(Band::Blue, MixerChannel::Lum),
                            20. + f64::from(step),
                        ),
                        _ => {}
                    }
                }
                let start = Instant::now();
                if zoom {
                    let view = DetailView {
                        scale: 1.,
                        stage: [2880., 1620.],
                        center: [0.5; 2],
                        loupe: None,
                        zooming: false, live: false,
                    };
                    let (_, _, tex) = doc
                        .develop_view(&mut hybrid, gpu.as_mut(), &state, view, &lut)
                        .unwrap();
                    texture = tex.is_some();
                } else {
                    let req = RenderReq {
                        rev: step.into(),
                        full: false,
                    };
                    if shared {
                        texture = doc
                            .canvas(&mut hybrid, gpu.as_mut(), &state, req, &lut, (2880, 1620))
                            .unwrap()
                            .texture
                            .is_some();
                    } else {
                        doc.frame(&state, req, &lut, (2880, 1620)).unwrap();
                    }
                }
                if let Some((_, core)) = &device {
                    core.wait();
                }
                let ms = start.elapsed().as_secs_f64() * 1000.;
                if step == 0 {
                    first_ms = ms;
                }
                if step > 0 || count == 1 {
                    times.push(ms);
                }
            }
            if times.len() > 20 {
                eprintln!("CA {case} every tenth step {:.1?}", times.iter().step_by(10).collect::<Vec<_>>());
            }
            times.sort_by(f64::total_cmp);
            eprintln!(
                "CA {case} {phase} texture={texture} first={first_ms:.2} median {:.2} ms range {:.2}..{:.2} pool peak {:?}",
                times[times.len() / 2],
                times[0],
                times.last().unwrap(),
                gpu.as_ref().map(|g| g.pipe.memory().peak_pool_bytes)
            );
        }
    }
    assert_eq!(hash, lx_library::hash_file(&path).unwrap());
}

/// Single pixels may land on either side of the manifold split, as they do
/// on the CPU when the camera picture changes by one rounding step.
fn close(a: &ImageF32, b: &ImageF32, label: &str) {
    if (a.w, a.h) != (b.w, b.h) {
        eprintln!("{label} SIZE {}x{} against {}x{}", a.w, a.h, b.w, b.h);
        assert!(std::env::var_os("LX_CA_SURVEY").is_some());
        return;
    }
    let (mut max, mut above, mut far) = (0f32, 0usize, 0usize);
    for (p, q) in a.data.chunks_exact(4).zip(b.data.chunks_exact(4)) {
        let d = (0..3).map(|c| (p[c] - q[c]).abs()).fold(0., f32::max);
        assert!(d.is_finite());
        max = max.max(d);
        above += usize::from(d > 1e-5);
        far += usize::from(d > 2e-3);
    }
    let n = (a.w * a.h) as f64;
    eprintln!("{label} {}x{} max {max:e}, above 1e-5 {:.4} %, above 2e-3 {far} pixels", a.w, a.h, above as f64 / n * 100.);
    if far > 1000 {
        let mean = |im: &ImageF32| std::array::from_fn::<f64, 3, _>(|c| im.data.chunks_exact(4).map(|p| f64::from(p[c])).sum::<f64>() / n);
        eprintln!("   means {:.4?} and {:.4?}", mean(a), mean(b));
    }
    if std::env::var_os("LX_CA_SURVEY").is_none() {
        // Dehaze takes its light from single pixels at a percentile. One of
        // them across the split tints the picture, on the CPU alone as well
        // (`ca_fringe_conditioning`).
        let tint = label.starts_with("dehaze") || label.starts_with("all");
        assert!((tint || above as f64 <= 0.002 * n) && far as f64 <= 2e-5 * n + 2., "{label}");
    }
}

/// Every view and export with both corrections and one more edit: GPU against
/// CPU, and the 100 % window against the same place of the whole picture.
#[test]
#[ignore = "offscreen camera checks with LX_CA_PHOTO, LX_PICK_LENS and LX_LIBRARY_STORE for a lens"]
fn ca_camera_routes() {
    camera_routes(None);
}

#[test]
#[ignore = "LX_CA_PHOTO, LX_ADDITION, optional LX_CA_CASE. Run in isolation."]
fn additions_camera_routes() {
    let axis=std::env::var("LX_ADDITION").unwrap();
    camera_routes(Some(&axis));
}

fn additions_close(a: &ImageF32, b: &ImageF32, label: &str) {
    use lx_chroma::colour::{D65, linear_rec2020_to_xyz, xyz_to_cielab};
    assert_eq!((a.w,a.h,a.channels),(b.w,b.h,b.channels),"{label}");
    assert_eq!(a.channels,4);
    let lab = |p: &[f32]| xyz_to_cielab(linear_rec2020_to_xyz([p[0],p[1],p[2]]),D65);
    let (mut max, mut peak)=(0f32,0f32);
    let mut visible=[0usize;3];
    for (p,q) in a.data.chunks_exact(4).zip(b.data.chunks_exact(4)) {
        let mut d=0f32;
        for c in 0..3 {
            let diff=(p[c]-q[c]).abs();
            assert!(diff.is_finite(),"{label}");
            d=d.max(diff);
        }
        max=max.max(d);
        if d>1e-5 {
            let de=super::super::p837_export_gpu::delta_e_2000(lab(p),lab(q));
            assert!(de.is_finite(),"{label}");
            peak=peak.max(de);
            for (n,limit) in visible.iter_mut().zip([0.5,1.,2.]) { *n+=usize::from(de>limit); }
        }
    }
    eprintln!("{label} {}x{} max {max:e}, peak DE above 1e-5 {peak}, over 0.5/1/2 {visible:?}",a.w,a.h);
    // Defringe and Filmic reconstruction decide pixel by pixel with a threshold.
    // The CPU jumps by the same amounts when its input moves by one rounding
    // step (`additions_conditioning`). Up to 1 pixel in 100,000 may differ.
    let split = matches!(std::env::var("LX_ADDITION").as_deref(), Ok("defringe" | "reconstruct"));
    let few = split && visible[0] as f64 <= 1e-5 * (a.w * a.h) as f64 + 2.;
    assert!(peak < 0.5 || few || std::env::var_os("LX_CA_SURVEY").is_some(), "{label} peak DE {peak}");
}

fn camera_routes(addition: Option<&str>) {
    let compare: fn(&ImageF32,&ImageF32,&str) = if addition.is_some() { additions_close } else { close };
    use crate::export::{Settings, Size};
    use lx_semantic::masks::{Component, Layer, Source};
    let path = std::path::PathBuf::from(std::env::var_os("LX_CA_PHOTO").unwrap());
    let digest = lx_library::hash_file(&path).unwrap();
    let lens = std::env::var_os("LX_PICK_LENS").map(|name| {
        let bytes = std::fs::read(name).unwrap();
        let root = std::path::PathBuf::from(std::env::var_os("LX_LIBRARY_STORE").unwrap());
        let store = lx_profiles::ProfileStore::open(root.join("profiles")).unwrap();
        store.put(lx_profiles::ProfileKind::LensLcp, &bytes).unwrap();
        lx_profiles::hash_bytes(&bytes)
    });
    let mut doc = Document::open(&path).unwrap();
    let mut gpu = native_gpu::PreparedGpu::open(Default::default(), false, false).unwrap();
    let lut = EncodeLut::new();
    let mut hybrid = Hybrid::new();
    let only = std::env::var("LX_CA_CASE").ok();
    let cases = ["structure", "fringes", "plain", "tones", "crop", "crop lens", "turn", "straight", "perspective", "lens", "mask", "clarity", "dehaze",
        "clarity effects", "dehaze effects", "clarity dehaze", "texture", "mixer", "noise", "noise lens", "effects", "all"];
    // `LX_CA_CASE` can also name a combination outside the list, such as "crop lens dehaze".
    let extra = only.as_deref().filter(|c| !cases.contains(c));
    for case in cases.into_iter().chain(extra) {
        if matches!(case,"structure"|"fringes") && addition != Some("retouch") { continue; }
        if only.as_deref().is_some_and(|c| c != case) || (case.contains("lens") && lens.is_none()) {
            continue;
        }
        let variants: &[(f64,bool)] = if addition == Some("structure") {
            &[(-100.,false),(60.,false),(100.,false),(-100.,true),(60.,true),(100.,true)]
        } else { &[(0., false)] };
        for &(amount, combined) in variants {
            if addition == Some("structure") {
                eprintln!("Structure {case} amount {amount} combined {combined}");
            }
            let is = |name: &str| (combined && matches!(name, "clarity"|"texture"|"dehaze")) || case == "all" || case.split(' ').any(|c| c == name);
            let mut s = doc.baseline.clone();
            let on = |name| std::env::var(name).is_ok();
            s.set_chromatic_aberration(ChromaticAberration {
                raw: !on("LX_CA_NO_RAW"),
                amount: if on("LX_CA_NO_RGB") { 0 } else { 60 },
                ..Default::default()
            });
            if let Some(axis) = addition {
                use lx_semantic::{RenderingCharacter as C,defringe::Control as F};
                if case != "all" { s.set_chromatic_aberration(Default::default()); }
                match axis {
                    "retouch" => {
                        let [l,t,r,b]=doc.source.input.crop;
                        let w=(doc.source.input.width-l-r) as f32;
                        let y=(doc.source.input.height-t-b) as f32/(2.*w);
                        let mut edit=repair_grid(7);
                        for (p,point) in edit.patches.iter_mut().zip([
                            [0.,0.], [0.5-450./w,y], [0.5,y], [0.51,y], [0.515,y],
                            [0.5,y+0.025], [0.38,y-0.02],
                        ]) { p.points=vec![point]; p.radius=0.009; }
                        edit.patches[2].source=Some([-0.24,0.12]);
                        edit.patches[5].method=lx_semantic::retouch::Method::Clone;
                        edit.patches[6].points.extend([[0.48,y-0.03],[0.65,y-0.02]]);
                        s.set_retouch(edit);
                        if is("structure") {s.set(ControlId::Structure,60.);}
                        if is("fringes") {s.set_chromatic_aberration(ChromaticAberration {amount:60,..Default::default()});}
                    }
                    "structure" => {
                        s.set(ControlId::Structure, amount);
                        if is("crop") {
                            s.set_hot_pixels(1);
                            s.set_chromatic_aberration(ChromaticAberration {raw:true, ..s.chromatic_aberration()});
                        }
                    }
                    "hot" => s.set_hot_pixels(1),
                    "aggressive" => s.set_hot_pixels(2),
                    "fusion" => {
                        s.set_character(C::BaseCurve);
                        s.set_rendering(C::BaseCurve.param("exposure_fusion").unwrap(),1.);
                    }
                    "reconstruct" => {
                        s.set_character(C::Filmic);
                        s.set_rendering(C::Filmic.param("enable_highlight_reconstruction").unwrap(),1.);
                        s.set_rendering(C::Filmic.param("reconstruct_threshold").unwrap(),-2.);
                    }
                    "defringe" => {
                        s.enable_defringe(true);
                        s.set_defringe(F::Radius,5.);
                        s.set_defringe(F::Threshold,7.);
                    }
                    _ => {
                        let c=C::ALL.into_iter().find(|c| c.module()==axis).unwrap();
                        s.set_character(c);
                        let p=c.visible_params().find(|p| p.basic()).unwrap();
                        s.set_rendering(p,if c==C::AgX {5.} else {2.});
                    }
                }
            }
            s.set(ControlId::Exposure, 0.3);
            let mut geometry = s.geometry();
            if is("crop") { geometry.crop = [0.07, 0.11, 0.93, 0.88]; }
            if is("turn") { geometry.quarter_turns = 1; geometry.mirror = true; }
            if is("straight") { geometry.angle = 3.3; }
            if is("perspective") { geometry.vertical = 14.; geometry.horizontal = -6.; }
            s.set_geometry(geometry);
            if is("lens") {
                // Chosen by hand: some of the files do not name their lens.
                s.set_lens_options(lx_semantic::LensOptions { manual: true, ..s.lens_options });
                s.set_lens_profile(lens);
            }
            if is("mask") {
                let mut layer = Layer::new(1);
                layer.adjustments.exposure = 0.45;
                layer.components.push(Component::new(Source::Geometry {
                    shape: lx_mask::Shape::Radial { center: [0.5; 2], radius: [0.4, 0.3], angle: 0.2, feather: 0.7 },
                }));
                s.mask_layers.push(layer);
            }
            for word in ["range", "radial", "defringe"] {
                if case.split(' ').any(|token| token == word) { set_case(&mut s, word); }
            }
            if is("tones") { s.set(ControlId::Blacks, -40.); s.set(ControlId::Whites, 30.); }
            if is("clarity") { s.set(ControlId::Clarity, 24.); }
            if is("dehaze") { s.set(ControlId::Dehaze, 20.); }
            if is("texture") { s.set(ControlId::Texture, 20.); }
            if is("mixer") { s.set_mixer(MixerId::new(Band::Blue, MixerChannel::Lum), 25.); }
            if is("noise") {
                let mut noise = s.noise();
                noise.mode = lx_semantic::NoiseMode::Profiled;
                s.set_noise(noise);
            }
            if is("effects") {
                let mut e = lx_semantic::effects::Values { grain_amount: 40., vignette_amount: -30., ..Default::default() };
                e.glow[0].amount = 40.;
                s.set_effects(e);
            }
            let req = RenderReq { rev: 1, full: false };
            if addition == Some("structure") && is("crop") {
                let mut uncropped = s.clone();
                uncropped.set_geometry(Default::default());
                doc.canvas(&mut hybrid, Some(&mut gpu), &uncropped, req, &lut, (1280,800)).unwrap();
                doc.frame(&uncropped,req,&lut,(1280,800)).unwrap();
            }
            for _ in 0..if addition.is_some() {2} else {1} {
            for box_ in [(1280, 800), (2417, 1501)] {
                let frame = doc.canvas(&mut hybrid, Some(&mut gpu), &s, req, &lut, box_).unwrap();
                let photo = frame.photo.linear();
                let cpu = doc.frame(&s, req, &lut, box_).unwrap().photo.linear();
                compare(&cpu, &photo, &format!("{case}: Fit gpu={}", frame.info.gpu));
            }
            let whole = doc.full(&s).unwrap().linear();
            assert_eq!(doc.history.lens_profile.is_some(), is("lens") && lens.is_some(), "{case}: lens profile");
            // The corners matter most to a crop, whose tiles start and end there.
            let views = [(None, [0.5; 2]), (None, [0.12, 0.2]), (Some([0.4, 0.6]), [0.5; 2]), (None, [0.; 2]), (None, [1.; 2])];
            for (loupe, center) in views.into_iter().take(if is("crop") || is("turn") { 5 } else { 3 }) {
                let view = DetailView { scale: 1., stage: [900., 640.], center, loupe, zooming: false, live: false };
                for device in [false, true] {
                    let (photo, region, texture) = doc
                        .develop_view(&mut hybrid, device.then_some(&mut gpu), &s, view, &lut).unwrap();
                    let photo = photo.linear();
                    let label = format!("{case}: 100 % gpu={device} texture={} loupe={}", texture.is_some(), loupe.is_some());
                    let Some(region) = region else {
                        compare(&photo, &whole, &label);
                        continue;
                    };
                    assert_eq!(region.extent, [whole.w, whole.h]);
                    let x = (region.norm[0] * whole.w as f32).round() as usize;
                    let y = (region.norm[1] * whole.h as f32).round() as usize;
                    let data = (0..photo.h as usize).flat_map(|row| {
                        let start = ((row + y) * whole.w as usize + x) * 4;
                        whole.data[start..start + photo.w as usize * 4].iter().copied()
                    }).collect();
                    compare(&photo, &ImageF32 { w: photo.w, h: photo.h, channels: 4, data }, &label);
                }
            }
            for size in [Size::Original, Size::Percent(50.), Size::LongEdge(2048)] {
                let settings = Settings { size, sharpening: None, ..Default::default() };
                let (device, _) = doc.export_opened(Some(&s), &settings, Some(&mut gpu.pipe)).unwrap();
                // Without this the export opens a device of its own.
                // SAFETY: the only test of this process.
                unsafe { std::env::set_var("LX_GPU", "off") };
                let (host, _) = doc.export_opened(Some(&s), &settings, None).unwrap();
                unsafe { std::env::remove_var("LX_GPU") };
                compare(&device, &host, &format!("{case}: export {size:?}"));
                if addition == Some("structure") && case=="plain" && amount==60. && !combined && matches!(size, Size::Original) {
                    let mut other=native_gpu::PreparedGpu::open(Default::default(),false,false).unwrap();
                    let (fresh,_)=doc.export_opened(Some(&s),&settings,Some(&mut other.pipe)).unwrap();
                    compare(&fresh,&host,"Structure export after device change");
                }
            }
            }
        }
    }
    assert_eq!(digest, lx_library::hash_file(&path).unwrap());
}

/// Neither earlier views nor a change of device may reach an export.
#[test]
#[ignore = "LX_CA_PHOTO, several graphics devices in turn"]
fn noise_export_after_views_and_device_change() {
    let path = std::path::PathBuf::from(std::env::var_os("LX_CA_PHOTO").unwrap());
    let mut doc = Document::open(&path).unwrap();
    let mut s = doc.baseline.clone();
    let settings = crate::export::Settings { sharpening: None, ..Default::default() };
    let mut noise = s.noise();
    noise.mode = lx_semantic::NoiseMode::Profiled;
    s.set_noise(noise);
    let lut = EncodeLut::new();
    let view = DetailView { scale: 1., stage: [900., 640.], center: [0.12, 0.2], loupe: None, zooming: false, live: false };
    let mean = |im: &ImageF32| im.data.iter().map(|v| f64::from(*v)).sum::<f64>() / im.data.len() as f64;
    let mut worst = 0f64;
    let mut first = None;
    for steps in ["", "x", "f", "w", "fx", "wf"] {
        let mut hybrid = Hybrid::new();
        let mut gpu = native_gpu::PreparedGpu::open(Default::default(), false, false).unwrap();
        for step in steps.chars() {
            match step {
                'f' => { doc.canvas(&mut hybrid, Some(&mut gpu), &s, RenderReq { rev: 1, full: false }, &lut, (1280, 800)).unwrap(); }
                'w' => { doc.develop_view(&mut hybrid, Some(&mut gpu), &s, view, &lut).unwrap(); }
                _ => { eprintln!("NOISE step x {:.4}", mean(&doc.export_opened(Some(&s), &settings, Some(&mut gpu.pipe)).unwrap().0)); }
            }
        }
        let image = doc.export_opened(Some(&s), &settings, Some(&mut gpu.pipe)).unwrap().0;
        let got = mean(&image);
        let want = *first.get_or_insert(got);
        eprintln!("NOISE after {steps:?} mean {got:.4}");
        worst = worst.max((got / want - 1.).abs());
    }
    assert!(worst < 1e-3);
}

/// A copied edit may carry sensor corrections to a file without a mosaic.
/// It must open there as it did before, on both engines.
#[test]
#[ignore = "LX_CA_LIST, one photo path per line"]
fn sensor_corrections_on_every_kind_of_file() {
    let list = std::fs::read_to_string(std::env::var_os("LX_CA_LIST").unwrap()).unwrap();
    let mut gpu = native_gpu::PreparedGpu::open(Default::default(), false, false).unwrap();
    let lut = EncodeLut::new();
    let mut failed = 0;
    for path in list.lines().map(std::path::Path::new) {
        let mut hybrid = Hybrid::new();
        let mut doc = Document::open(path).unwrap();
        let mosaic = lx_pipe::raw_prefix::supports_bayer_ca(&doc.source) || doc.source.input.xtrans.is_some();
        let plain = doc.baseline.clone();
        let mut edit = plain.clone();
        edit.set_hot_pixels(2);
        edit.set_chromatic_aberration(ChromaticAberration { raw: true, ..Default::default() });
        let req = RenderReq { rev: 1, full: false };
        let mut pictures = Vec::new();
        for state in [&plain, &edit] {
            let host = doc.frame(state, req, &lut, (900, 600)).map(|f| f.photo.linear());
            let device = doc.canvas(&mut hybrid, Some(&mut gpu), state, req, &lut, (900, 600)).map(|f| f.photo.linear());
            pictures.extend([host, device]);
        }
        let name = path.file_name().unwrap().to_string_lossy();
        let far = |a: &ImageF32, b: &ImageF32| a.data.iter().zip(&b.data).map(|(a, b)| (a - b).abs()).fold(0., f32::max);
        match &pictures[..] {
            [Ok(a), Ok(b), Ok(c), Ok(d)] => {
                let ok = mosaic || (a.data == c.data && b.data == d.data);
                let sized = (a.w, a.h) == (b.w, b.h) && (c.w, c.h) == (d.w, d.h);
                // A diagonal sensor is turned and scaled in one step on the CPU.
                let near = far(a, b) < if doc.source.input.rotatepixels_defaults().1 { 0.05 } else { 1e-4 };
                let ok = ok && sized && near;
                failed += i32::from(!ok);
                eprintln!("KIND {ok} mosaic={mosaic} {name}: CPU changed {:e}, GPU {:e}, CPU to GPU {:e}, unedited {:e}", far(a, c), far(b, d), far(c, d), far(a, b));
            }
            all => {
                failed += 1;
                eprintln!("KIND false mosaic={mosaic} {name}: {:?}", all.iter().map(|p| p.as_ref().err()).collect::<Vec<_>>());
            }
        }
    }
    assert_eq!(failed, 0);
}

/// Fit of a turned photo on the GPU lands on the same pixels as on the CPU.
/// A turn that reverses an axis starts at the far edge of the rounded size.
#[test]
#[ignore = "LX_CA_PHOTO, one photo in all eight orientations"]
fn turned_fit_in_every_orientation() {
    let path = std::path::PathBuf::from(std::env::var_os("LX_CA_PHOTO").unwrap());
    let lut = EncodeLut::new();
    let mut doc = Document::open(&path).unwrap();
    let mut hybrid = Hybrid::new();
    let mut gpu = native_gpu::PreparedGpu::open(Default::default(), false, false).unwrap();
    let req = RenderReq { rev: 1, full: false };
    for n in (0..8).chain([0, 5]) {
        let mut s = doc.baseline.clone();
        let mut g = s.geometry();
        (g.quarter_turns, g.mirror) = (n % 4, n > 3);
        s.set_geometry(g);
        for size in [(1280, 800), (2417, 1501), (1002, 1500), (1777, 1333)] {
            let frame = doc.canvas(&mut hybrid, Some(&mut gpu), &s, req, &lut, size).unwrap();
            assert!(frame.info.gpu);
            let cpu = doc.frame(&s, req, &lut, size).unwrap().photo.linear();
            additions_close(&frame.photo.linear(), &cpu, &format!("orientation {n} {size:?}"));
        }
    }
}

/// How far the CPU itself moves when its input changes by one rounding step.
/// The GPU cannot agree more closely than this.
#[test]
#[ignore = "LX_CA_PHOTO"]
fn additions_conditioning() {
    use lx_semantic::{RenderingCharacter as C, defringe::Control as F};
    let path = std::path::PathBuf::from(std::env::var_os("LX_CA_PHOTO").unwrap());
    let mut doc = Document::open(&path).unwrap();
    let mut s = doc.baseline.clone();
    s.set(ControlId::Exposure, 0.3);
    s.set(ControlId::Clarity, 24.);
    let base = doc.full(&s).unwrap().linear();
    let mut moved = (*base).clone();
    for (i, v) in moved.data.iter_mut().enumerate() {
        if i % 4 < 3 && *v > 0. {
            *v = f32::from_bits(if (i / 4) % 2 == 0 { v.to_bits() + 1 } else { v.to_bits() - 1 });
        }
    }
    s.enable_defringe(true);
    s.set_defringe(F::Radius, 5.);
    s.set_defringe(F::Threshold, 7.);
    // SAFETY: the only test of this process.
    unsafe { std::env::set_var("LX_CA_SURVEY", "1") };
    let run = |image: &ImageF32| crate::masks::apply_defringe(image, &s, 1., &mut Default::default()).unwrap();
    additions_close(&run(&base), &run(&moved), "one step: Defringe");
    let c = C::Filmic;
    let mut s = doc.baseline.clone();
    s.set_character(c);
    s.set_rendering(c.param("enable_highlight_reconstruction").unwrap(), 1.);
    s.set_rendering(c.param("reconstruct_threshold").unwrap(), -2.);
    s.set(ControlId::Exposure, 0.3);
    let base = doc.full(&s).unwrap().linear();
    s.set(ControlId::Exposure, 0.3 + 2e-7);
    additions_close(&base, &doc.full(&s).unwrap().linear(), "one step: reconstruction");
}

#[test]
#[ignore = "Offscreen with LX_CA_PHOTO"]
fn fringe_input_dependencies() {
    use lx_semantic::{RenderingCharacter as C, defringe::Control as F};
    let path = std::path::PathBuf::from(std::env::var_os("LX_CA_PHOTO").unwrap());
    let digest = lx_library::hash_file(&path).unwrap();
    let mut doc = Document::open(&path).unwrap();
    let mut s = doc.baseline.clone();
    s.set_character(C::AgX);
    s.enable_defringe(true);
    let fit = Some((1201,801));
    let mut check = |s: &SemanticState| {
        let reference = doc.render_base(s, fit, false).unwrap().linear();
        let image = doc.fringe_preview(s, fit, None).unwrap().linear();
        assert_eq!(reference.data, image.data);
        doc.fringe[0].as_ref().unwrap().image.clone()
    };
    let first = check(&s);
    for (control,value) in [(F::Radius,4.),(F::Threshold,8.),(F::PurpleAmount,33.)] {
        s.set_defringe(control,value);
        assert!(Arc::ptr_eq(&first, &check(&s)));
    }
    let saved = s.clone();
    s.set_rendering(C::AgX.param("curve_contrast_around_pivot").unwrap(), 1.7);
    let contrast = check(&s);
    assert!(!Arc::ptr_eq(&first, &contrast));
    s.set_character(C::Filmic);
    let filmic = check(&s);
    assert!(!Arc::ptr_eq(&contrast, &filmic));
    s.set_camera_profile(Some([77;32]));
    assert!(!Arc::ptr_eq(&filmic, &check(&s)));
    assert_eq!(first.data, check(&saved).data);
    assert_eq!(digest, lx_library::hash_file(&path).unwrap());
}

#[test]
#[ignore = "Offscreen with LX_CA_PHOTO, run on Bayer and X-Trans"]
fn turned_detail_in_every_orientation() {
    check_turned_detail("", false);
}

#[test]
#[ignore = "offscreen camera matrix with LX_CA_PHOTO and LX_SPATIAL"]
fn mapped_spatial_detail() {
    check_turned_detail(&std::env::var("LX_SPATIAL").unwrap(), true);
}

fn check_turned_detail(case: &str, spatial: bool) {
    let path = std::path::PathBuf::from(std::env::var_os("LX_CA_PHOTO").unwrap());
    let digest = lx_library::hash_file(&path).unwrap();
    let mut doc = Document::open(&path).unwrap();
    let mut gpu = native_gpu::PreparedGpu::open(Default::default(), false, false).unwrap();
    let mut hybrid = Hybrid::new();
    let lut = EncodeLut::new();
    let mut base = doc.baseline.clone();
    for edit in case.split('+').filter(|s| !s.is_empty()) {
        match edit {
            "clarity" => { base.set(ControlId::Clarity, 30.); }
            "texture" => { base.set(ControlId::Texture, 30.); }
            "dehaze" => { base.set(ControlId::Dehaze, 30.); }
            "structure" => { base.set(ControlId::Structure, 30.); }
            "noise" => {
                let mut noise = base.noise();
                noise.mode = lx_semantic::NoiseMode::Profiled;
                base.set_noise(noise);
            }
            "straight" | "perspective" | "lens" | "range" => set_case(&mut base, edit),
            name => base.mask_layers.push(crate::headless::zoom_mask(name).expect("unknown edit")),
        }
    }
    if spatial {
        let view = DetailView { scale: 1., stage: [901.,641.], center: [0.5;2], loupe: None, zooming: false, live: false };
        doc.develop_view(&mut hybrid, Some(&mut gpu), &base, view, &lut).unwrap();
    }
    for n in (0..8).chain([0]) {
        let mut s = base.clone();
        let mut geom = s.geometry();
        if case.split('+').any(|word| word == "straight") {
            geom.angle = [-10., 2., 45.][n as usize % 3];
            geom.keep_inside = n % 2 == 0;
        }
        (geom.quarter_turns, geom.mirror) = (n % 4, n >= 4);
        geom.crop = if spatial && n % 2 != 0 { [0.093, 0.081, 0.887, 0.931] }
            else { [0.071, 0.119, 0.931, 0.887] };
        s.set_geometry(geom);
        s.set(ControlId::Exposure, 0.3);
        s.set_effects(lx_semantic::effects::Values { grain_amount: 35., vignette_amount: -30., ..Default::default() });
        let whole = doc.full(&s).unwrap().linear();
        let centers: &[[f32; 2]] = if spatial {
            &[[0.,0.], [1.,0.], [0.,1.], [1.,1.], [0.51,0.47]]
        } else { &[[0.51,0.47],[0.51,0.47],[0.02,0.99]] };
        for &center in centers {
            let view = DetailView { scale: 1., stage: [901.,641.], center, loupe: None, zooming: false, live: false };
            for device in [false,true] {
                let (frame, region, texture) = doc.develop_view(&mut hybrid, device.then_some(&mut gpu), &s, view, &lut).unwrap();
                let region = region.expect("detail fell back to whole");
                assert_eq!(device && s.mask_layers.is_empty(), texture.is_some());
                assert_eq!(region.extent, [whole.w,whole.h]);
                let image = frame.linear();
                assert!(image.w < whole.w && image.h < whole.h);
                let x = (region.norm[0] * whole.w as f32).round() as usize;
                let y = (region.norm[1] * whole.h as f32).round() as usize;
                let data = (0..image.h as usize).flat_map(|row| {
                    let start = ((row + y) * whole.w as usize + x) * 4;
                    whole.data[start..start + image.w as usize * 4].iter().copied()
                }).collect();
                additions_close(&image, &ImageF32 { w:image.w,h:image.h,channels:4,data },
                    &format!("turn {n} gpu={device} center={center:?}"));
            }
        }
    }
    assert_eq!(digest, lx_library::hash_file(&path).unwrap());
}

/// Structure moves the user exposure behind itself. At 1 % of a slider step it
/// must look like 0, whatever runs between the two places, and Fit and a 100 %
/// window must each keep their guide while the other is rendered.
#[test]
#[ignore = "camera files"]
fn structure_starts_from_zero() {
    use lx_semantic::masks::{Component, Layer, Source};
    let path = std::path::PathBuf::from(std::env::var_os("LX_CA_PHOTO").unwrap());
    let mut doc = Document::open(&path).unwrap();
    let mut gpu = native_gpu::PreparedGpu::open(Default::default(), false, false).unwrap();
    let mut hybrid = Hybrid::new();
    let lut = EncodeLut::new();
    let req = RenderReq { rev: 1, full: false };
    for case in ["exposure", "blacks", "whites", "mask"] {
        for ev in [-1.5, 1.5] {
            let mut s = doc.baseline.clone();
            s.set(ControlId::Exposure, ev);
            match case {
                "blacks" => s.set(ControlId::Blacks, -60.),
                "whites" => s.set(ControlId::Whites, 60.),
                "mask" => {
                    let mut layer = Layer::new(1);
                    layer.adjustments.set_local_value("basic.blacks", 60.);
                    layer.components.push(Component::new(Source::Circle { center: [0.5; 2], radius: 0.3, feather: 0.1 }));
                    s.mask_layers.push(layer);
                }
                _ => {}
            }
            let mut on = s.clone();
            on.set(ControlId::Structure, 0.01);
            assert_ne!(on.get(ControlId::Structure), 0.);
            for device in [false, true] {
                let mut render = |s: &SemanticState| if device {
                    doc.canvas(&mut hybrid, Some(&mut gpu), s, req, &lut, (1280, 800)).unwrap().photo.linear()
                } else {
                    doc.frame(s, req, &lut, (1280, 800)).unwrap().photo.linear()
                };
                let (off, on) = (render(&s), render(&on));
                additions_close(&off, &on, &format!("Structure 0.01, {case} {ev}, gpu={device}"));
            }
        }
    }
    let view = DetailView { scale: 1., stage: [900., 640.], center: [0.5; 2], loupe: None, zooming: false, live: false };
    let mut times = [Vec::new(), Vec::new()];
    for step in 0..12 {
        let mut s = doc.baseline.clone();
        s.set(ControlId::Structure, 60.);
        s.set(ControlId::Exposure, f64::from(step) / 20.);
        let at = std::time::Instant::now();
        doc.canvas(&mut hybrid, Some(&mut gpu), &s, req, &lut, (1280, 800)).unwrap();
        let fit = at.elapsed();
        doc.develop_view(&mut hybrid, Some(&mut gpu), &s, view, &lut).unwrap();
        if step > 1 { times[0].push(fit); times[1].push(at.elapsed() - fit); }
    }
    for t in &mut times { t.sort(); }
    eprintln!("Fit and 100 % in turns: {:?} {:?}", times[0][5], times[1][5]);
}

/// Several stages keep a picture or a guide of the whole photo. Placing, moving
/// and deleting a large repair must reach all of them, on views that are already
/// open. Every step is compared with a photo that has just been opened.
#[test]
#[ignore = "camera files"]
fn repair_moves_under_every_edit() {
    use lx_semantic::{retouch::{Method, Patch, Retouch}};
    let path = std::path::PathBuf::from(std::env::var_os("LX_CA_PHOTO").unwrap());
    let digest = lx_library::hash_file(&path).unwrap();
    let lut = EncodeLut::new();
    let req = RenderReq { rev: 1, full: false };
    let only = std::env::var("LX_CA_CASE").ok();
    let view = DetailView { scale: 1., stage: [900., 640.], center: [0.5; 2], loupe: None, zooming: false, live: false };
    let mut doc = Document::open(&path).unwrap();
    let mut gpu = native_gpu::PreparedGpu::open(Default::default(), false, false).unwrap();
    let mut hybrid = Hybrid::new();
    let [l, t, r, b] = doc.source.input.crop;
    let middle = (doc.source.input.height - t - b) as f32 / (2. * (doc.source.input.width - l - r) as f32);
    let repair = |points: &[[f32; 2]], radius: f32, source: [f32; 2], method| Retouch {
        enabled: true,
        patches: points.iter().zip(1..).map(|(p, id)| Patch {
            id, points: vec![*p], radius, source: Some(source), method, ..Default::default()
        }).collect(),
    };
    let near = [0.5, middle];
    let (none, first, moved, resourced, two) = (
        Retouch::default(),
        repair(&[near], 0.07, [-0.25, 0.05], Method::Clone),
        repair(&[[0.53, middle + 0.02]], 0.07, [-0.25, 0.05], Method::Clone),
        repair(&[[0.53, middle + 0.02]], 0.07, [0.21, -0.08], Method::Heal),
        repair(&[[0.53, middle + 0.02], [0.2, 0.1]], 0.07, [0.21, 0.08], Method::Clone),
    );
    let mut with_ai=two.clone();
    let width=(doc.source.input.width-l-r) as usize;
    let height=(doc.source.input.height-t-b) as usize;
    let mut spot=Patch{id:3,method:Method::AiHeal,points:vec![near],radius:0.018,..Default::default()};
    let area=spot.region(width,height).unwrap();
    spot.fill=Some(lx_semantic::retouch::Fill{
        key:[77;32],gains:[1.;3],
        rect:lx_semantic::retouch::Rect{x:area.x,y:area.y,w:area.width,h:area.height},
        rgb:area.cover.iter().flat_map(|&v|[half::f16::from_f32(v*0.08).to_bits();3]).collect(),
    });
    with_ai.patches.insert(1,spot);
    let steps = [(&none, 0.3), (&first, 0.3), (&first, 0.8), (&moved, 0.8), (&resourced, 0.8), (&two, 0.3),
        (&moved, 0.3), (&none, 0.3), (&none, 0.8), (&first, 0.3), (&with_ai,0.3), (&two,0.3), (&with_ai,0.3)];
    let cases = ["plain", "dehaze", "clarity", "texture", "structure", "effects", "noise", "fringes", "range", "tones",
        "dehaze structure", "clarity effects", "crop", "perspective"];
    let extra = only.as_deref().filter(|c| !cases.contains(c));
    for case in cases.into_iter().chain(extra) {
        if only.as_deref().is_some_and(|c| c != case) { continue; }
        let is = |name: &str| case.split(' ').any(|c| c == name);
        let mut base = doc.baseline.clone();
        set_case(&mut base, case);
        let mut geometry = base.geometry();
        if is("crop") { geometry.crop = [0.07, 0.11, 0.93, 0.88]; }
        if is("perspective") { geometry.vertical = 14.; geometry.horizontal = -6.; }
        base.set_geometry(geometry);
        let mut last: Option<Arc<ImageF32>> = None;
        // A drawn mask without a spatial filter is composited on the host.
        let spatial = ["clarity", "texture", "dehaze", "structure"].into_iter().any(is);
        let host = (is("mask") || is("radial")) && !spatial;
        let mut route = (!is("range")).then_some(!host);
        for (n, (edit, exposure)) in steps.iter().enumerate() {
            let mut s = base.clone();
            s.set(ControlId::Exposure, *exposure);
            s.set_retouch((*edit).clone());
            let mut fresh = Document::open(&path).unwrap();
            let fit = fresh.frame(&s, req, &lut, (1280, 800)).unwrap().photo.linear();
            if let Some(last) = &last { assert_ne!(fit.data, last.data, "{case} {n}: the step changes nothing"); }
            let whole = Document::open(&path).unwrap().full(&s).unwrap().linear();
            for device in [true, false] {
                let image = if device {
                    let frame = doc.canvas(&mut hybrid, Some(&mut gpu), &s, req, &lut, (1280, 800)).unwrap();
                    // Some masks always take the composited route. A repair must not change the route.
                    assert_eq!(*route.get_or_insert(frame.info.gpu), frame.info.gpu, "{case} {n}");
                    frame.photo.linear()
                } else {
                    doc.frame(&s, req, &lut, (1280, 800)).unwrap().photo.linear()
                };
                additions_close(&image, &fit, &format!("{case} {n}: Fit gpu={device}"));
                let (image, region, _) = doc.develop_view(&mut hybrid, device.then_some(&mut gpu), &s, view, &lut).unwrap();
                let image = image.linear();
                let label = format!("{case} {n}: 100 % gpu={device}");
                let Some(region) = region else { additions_close(&image, &whole, &label); continue; };
                let x = (region.norm[0] * whole.w as f32).round() as usize;
                let y = (region.norm[1] * whole.h as f32).round() as usize;
                let data = (0..image.h as usize).flat_map(|row| {
                    let start = ((row + y) * whole.w as usize + x) * 4;
                    whole.data[start..start + image.w as usize * 4].iter().copied()
                }).collect();
                additions_close(&image, &ImageF32 { w: image.w, h: image.h, channels: 4, data }, &label);
            }
            last = Some(fit);
        }
    }
    assert_eq!(digest, lx_library::hash_file(&path).unwrap());
}

/// While a slider moves, Clarity may read an estimate of the Mixer far outside
/// the view. Nobody may see that, and the picture after the drag is exact.
#[test]
#[ignore = "offscreen camera matrix with LX_CA_PHOTO, LX_CA_CASE names one case"]
fn near_mixer_drags() {
    let path = std::path::PathBuf::from(std::env::var_os("LX_CA_PHOTO").unwrap());
    let digest = lx_library::hash_file(&path).unwrap();
    let only = std::env::var("LX_CA_CASE").ok();
    let mut gpu = native_gpu::PreparedGpu::open(Default::default(), false, false).unwrap();
    let mut hybrid = Hybrid::new();
    let lut = EncodeLut::new();
    let cases = ["clarity mixer", "clarity limits", "clarity dehaze limits", "clarity texture dehaze noise limits",
        "crop clarity limits", "turn clarity mixer", "clarity limits radial", "agx clarity limits"];
    let extra = only.as_deref().filter(|c| !cases.contains(c));
    for case in cases.into_iter().chain(extra) {
        if only.as_deref().is_some_and(|c| c != case) { continue; }
        let is = |name: &str| case.split(' ').any(|c| c == name);
        for device in [true, false] {
            let mut doc = Document::open(&path).unwrap();
            let mut base = doc.baseline.clone();
            set_case(&mut base, case);
            if is("limits") {
                base.set(ControlId::Clarity, 100.);
                for (n, band) in Band::ALL.into_iter().enumerate() {
                    for channel in [MixerChannel::Hue, MixerChannel::Sat, MixerChannel::Lum] {
                        base.set_mixer(MixerId::new(band, channel), if n % 2 == 0 { 100. } else { -100. });
                    }
                }
            }
            let mut geometry = base.geometry();
            if is("crop") { geometry.crop = [0.07, 0.11, 0.93, 0.88]; }
            if is("turn") { geometry.quarter_turns = 1; }
            base.set_geometry(geometry);
            let at = |exposure: f64, blue: f64, clarity: f64| {
                let mut s = base.clone();
                s.set(ControlId::Exposure, exposure);
                s.set_mixer(MixerId::new(Band::Blue, MixerChannel::Sat), blue);
                s.set(ControlId::Clarity, clarity);
                s
            };
            let c = base.get(ControlId::Clarity);
            let (corner, middle) = ([0.98, 0.97], [0.52, 0.46]);
            // State, centre, moving, and whether an exact Mixer result is at hand.
            let steps = [
                (at(0.3, -60., c), middle, false, false),
                (at(0.5, -60., c), middle, true, false),
                (at(0.7, -60., c), middle, true, false),
                (at(0.7, -60., c), corner, true, false),
                (at(0.7, 80., c), corner, true, false),
                (at(0.7, 80., c * 0.5), corner, true, false),
                (at(0.3, -60., c), middle, true, false),
                (at(0.3, -60., c), middle, false, false),
                (at(0.3, -60., c * 0.5), middle, true, true),
                (at(0.3, -60., c * 0.5), corner, true, true),
                (at(0.5, -60., c * 0.5), corner, true, false),
                (at(0.5, -60., c * 0.5), corner, false, false),
            ];
            let mut first: Option<Arc<ImageF32>> = None;
            let mut whole: Option<(SemanticState, Arc<ImageF32>)> = None;
            let mut estimates = 0;
            for (n, (s, center, live, kept)) in steps.iter().enumerate() {
                let view = DetailView { scale: 1., stage: [900., 640.], center: *center, loupe: None, zooming: false, live: *live };
                let (image, region, _) = doc.develop_view(&mut hybrid, device.then_some(&mut gpu), s, view, &lut).unwrap();
                let image = image.linear();
                let label = format!("{case} {n}: gpu={device} live={live}");
                let region = region.expect("a visible region");
                estimates += usize::from(region.estimated);
                if is("range") || (s.geometry().warped() && crate::masks::active(&s.mask_layers)) {
                    assert!(!region.estimated, "{label}: overlay needs an exact guide");
                }
                assert!(!region.estimated || (*live && !kept), "{label}");
                if case == "clarity mixer" && *live && !kept
                    && (!device || region.extent[0] as u64 * region.extent[1] as u64 > 16_777_216) {
                    assert!(region.estimated, "{label}");
                }
                if whole.as_ref().is_none_or(|(old, _)| !crate::controller::same_edit(old, s)) {
                    whole = Some((s.clone(), Document::open(&path).unwrap().full(s).unwrap().linear()));
                }
                let whole = &whole.as_ref().unwrap().1;
                let x = (region.norm[0] * whole.w as f32).round() as usize;
                let y = (region.norm[1] * whole.h as f32).round() as usize;
                let data = (0..image.h as usize).flat_map(|row| {
                    let start = ((row + y) * whole.w as usize + x) * 4;
                    whole.data[start..start + image.w as usize * 4].iter().copied()
                }).collect();
                additions_close(&image, &ImageF32 { w: image.w, h: image.h, channels: 4, data }, &label);
                // Released on the edit it started from: the same bits as before the drag.
                if n == 0 { first = Some(image); }
                else if n == 7 {
                    let first = first.take().unwrap();
                    assert!(first.data.iter().zip(&image.data).all(|(a, b)| a.to_bits() == b.to_bits()), "{label}");
                }
            }
            eprintln!("{case} gpu={device}: {estimates} estimated frames");
        }
    }
    assert_eq!(digest, lx_library::hash_file(&path).unwrap());
}

fn set_case(base: &mut SemanticState, case: &str) {
    use lx_semantic::masks::{Component, Layer, Source};
    let is = |name: &str| case.split(' ').any(|c| c == name);
    if is("lens") {
        let bytes = std::fs::read(std::env::var_os("LX_PICK_LENS").unwrap()).unwrap();
        let root = std::path::PathBuf::from(std::env::var_os("LX_LIBRARY_STORE").unwrap());
        lx_profiles::ProfileStore::open(root.join("profiles")).unwrap()
            .put(lx_profiles::ProfileKind::LensLcp, &bytes).unwrap();
        base.set_lens_options(lx_semantic::LensOptions { manual: true, ..base.lens_options });
        base.set_lens_profile(Some(lx_profiles::hash_bytes(&bytes)));
    }
    if is("straight") || is("perspective") {
        let mut edit = base.geometry();
        if is("straight") { edit.angle = 2.; }
        if is("perspective") { edit.vertical = 14.; edit.horizontal = -6.; }
        base.set_geometry(edit);
    }
    if is("defringe") { base.enable_defringe(true); }
    if is("mixer") { base.set_mixer(MixerId::new(Band::Blue, MixerChannel::Lum), 25.); }
    if is("agx") { base.set_character(lx_semantic::RenderingCharacter::AgX); }
    if is("mask") || is("radial") {
        let mut layer = Layer::new(1);
        layer.adjustments.exposure = 0.45;
        layer.components.push(Component::new(Source::Geometry {
            shape: lx_mask::Shape::Radial { center: [0.5; 2], radius: [0.4, 0.3], angle: 0.2, feather: 0.7 },
        }));
        base.mask_layers.push(layer);
    }
    if is("dehaze") { base.set(ControlId::Dehaze, 40.); }
    if is("clarity") { base.set(ControlId::Clarity, 40.); }
    if is("texture") { base.set(ControlId::Texture, 40.); }
    if is("structure") { base.set(ControlId::Structure, 60.); }
    if is("tones") { base.set(ControlId::Blacks, -40.); base.set(ControlId::Whites, 30.); }
    if is("fringes") { base.set_chromatic_aberration(ChromaticAberration { amount: 60, ..Default::default() }); }
    if is("noise") {
        let mut noise = base.noise();
        noise.mode = lx_semantic::NoiseMode::Profiled;
        base.set_noise(noise);
    }
    if is("effects") {
        let mut e = lx_semantic::effects::Values { grain_amount: 40., vignette_amount: -30., ..Default::default() };
        e.glow[0].amount = 40.;
        base.set_effects(e);
    }
    if is("range") {
        let mut layer = Layer::new(base.mask_layers.len() as u64 + 1);
        layer.adjustments.exposure = 0.8;
        layer.components.push(Component::new(Source::Parametric { channel: 0, points: [0.1, 0.3, 0.6, 0.8] }));
        base.mask_layers.push(layer);
    }
}

/// Crop, turn and Exposure change on views that are already open. Every step
/// must equal a photo opened for it alone.
#[test]
#[ignore = "offscreen camera matrix with LX_CA_PHOTO, LX_CA_CASE names one case"]
fn crop_moves_under_every_edit() {
    let path = std::path::PathBuf::from(std::env::var_os("LX_CA_PHOTO").unwrap());
    let digest = lx_library::hash_file(&path).unwrap();
    let only = std::env::var("LX_CA_CASE").ok();
    let mut doc = Document::open(&path).unwrap();
    let mut gpu = native_gpu::PreparedGpu::open(Default::default(), false, false).unwrap();
    let mut hybrid = Hybrid::new();
    let lut = EncodeLut::new();
    let req = RenderReq { rev: 1, full: false };
    const A: [f32; 4] = [0.07, 0.11, 0.93, 0.88];
    const B: [f32; 4] = [0.093, 0.081, 0.787, 0.931];
    let steps = [([0., 0., 1., 1.], 0, 0.3), (A, 0, 0.3), (A, 0, 0.8), (B, 0, 0.8), (B, 1, 0.8), (A, 1, 0.3),
        (A, 3, 0.3), (A, 0, 0.3), ([0., 0., 1., 1.], 1, 0.3), ([0., 0., 1., 1.], 0, 0.8), (B, 2, 0.8), (B, 2, 0.3)];
    let cases = ["clarity", "texture", "dehaze", "structure", "noise", "range", "effects", "dehaze structure", "dehaze texture noise"];
    let extra = only.as_deref().filter(|c| !cases.contains(c));
    for case in cases.into_iter().chain(extra) {
        if only.as_deref().is_some_and(|c| c != case) { continue; }
        let mut base = doc.baseline.clone();
        set_case(&mut base, case);
        for (n, &(crop, turns, exposure)) in steps.iter().enumerate() {
            let mut s = base.clone();
            s.set(ControlId::Exposure, exposure);
            if case.split(' ').any(|word| word == "changes") {
                use lx_semantic::{masks::Source, defringe::Control};
                if s.defringe().active() {
                    s.set_defringe(Control::Threshold, 5. + n as f32);
                    s.set_defringe(Control::Radius, 2. + (n % 3) as f32);
                }
                if s.get(ControlId::Dehaze) != 0. { s.set(ControlId::Dehaze, 15. + n as f64); }
                for component in s.mask_layers.iter_mut().flat_map(|l| &mut l.components) {
                    match &mut component.source {
                        Source::Parametric { points, .. } => points[1] = 0.2 + n as f32 * 0.01,
                        Source::Geometry { shape: lx_mask::Shape::Radial { center, .. } } =>
                            center[0] = 0.25 + n as f32 * 0.025,
                        _ => {}
                    }
                }
                if n == 6 { s.mask_layers.clear(); }
            }
            let mut geometry = s.geometry();
            if geometry.warped() && case.split(' ').any(|word| word == "changes") {
                geometry.angle = [-10., 2., 45.][n % 3];
                geometry.keep_inside = n % 2 == 0;
            }
            (geometry.crop, geometry.quarter_turns) = (crop, turns);
            s.set_geometry(geometry);
            let fit = Document::open(&path).unwrap().frame(&s, req, &lut, (1280, 800)).unwrap().photo.linear();
            let whole = Document::open(&path).unwrap().full(&s).unwrap().linear();
            for device in [true, false] {
                let image = if device {
                    doc.canvas(&mut hybrid, Some(&mut gpu), &s, req, &lut, (1280, 800)).unwrap().photo.linear()
                } else {
                    doc.frame(&s, req, &lut, (1280, 800)).unwrap().photo.linear()
                };
                additions_close(&image, &fit, &format!("{case} {n}: Fit gpu={device}"));
                // The second corner view reuses what the first one left behind.
                for (center, loupe) in [([0.02, 0.97], None), ([0.52, 0.46], None), ([0.5; 2], Some([0.4, 0.6]))] {
                    let view = DetailView { scale: 1., stage: [900., 640.], center, loupe, zooming: false, live: false };
                    let (image, region, _) = doc.develop_view(&mut hybrid, device.then_some(&mut gpu), &s, view, &lut).unwrap();
                    let image = image.linear();
                    let label = format!("{case} {n}: 100 % gpu={device} {center:?} loupe={}", loupe.is_some());
                    let Some(region) = region else { additions_close(&image, &whole, &label); continue; };
                    let x = (region.norm[0] * whole.w as f32).round() as usize;
                    let y = (region.norm[1] * whole.h as f32).round() as usize;
                    let data = (0..image.h as usize).flat_map(|row| {
                        let start = ((row + y) * whole.w as usize + x) * 4;
                        whole.data[start..start + image.w as usize * 4].iter().copied()
                    }).collect();
                    additions_close(&image, &ImageF32 { w: image.w, h: image.h, channels: 4, data }, &label);
                }
            }
        }
    }
    assert_eq!(digest, lx_library::hash_file(&path).unwrap());
}

/// Noise spreads the border of its input far into the picture. A corner of a
/// turned crop at 100 % must start from the same demosaic as the whole render,
/// also when Fit has left a larger sensor picture behind.
#[test]
fn turned_noise_corners_match_the_whole_picture() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../bench/work/corpus/d750.nef");
    let (lut, mut hybrid) = (EncodeLut::new(), Hybrid::new());
    let mut doc = Document::open(&path).unwrap();
    for (crop, turns, angle) in [([0.07, 0.11, 0.93, 0.88], 0, 2.), ([0., 0., 1., 1.], 1, 45.)] {
        let mut s = doc.baseline.clone();
        set_case(&mut s, "straight noise");
        // The uncropped Fit keeps the whole sensor picture.
        doc.frame(&s, RenderReq { rev: 1, full: false }, &lut, (1280, 800)).unwrap();
        let mut geometry = s.geometry();
        (geometry.crop, geometry.quarter_turns, geometry.angle, geometry.keep_inside) = (crop, turns, angle, true);
        s.set_geometry(geometry);
        let whole = Document::open(&path).unwrap().full(&s).unwrap().linear();
        doc.frame(&s, RenderReq { rev: 1, full: false }, &lut, (1280, 800)).unwrap();
        for center in [[0.02, 0.97], [0.97, 0.02], [0.02, 0.02], [0.97, 0.97]] {
            let view = DetailView { scale: 1., stage: [900., 640.], center, loupe: None, zooming: false, live: false };
            let (image, region, _) = doc.develop_view(&mut hybrid, None, &s, view, &lut).unwrap();
            let (image, region) = (image.linear(), region.unwrap());
            let x = (region.norm[0] * whole.w as f32).round() as usize;
            let y = (region.norm[1] * whole.h as f32).round() as usize;
            let mut max = 0f32;
            for (row, line) in image.data.chunks_exact(image.w as usize * 4).enumerate() {
                let at = ((row + y) * whole.w as usize + x) * 4;
                for (p, q) in line.chunks_exact(4).zip(whole.data[at..].chunks_exact(4)) {
                    for c in 0..3 { max = max.max((p[c] - q[c]).abs()); }
                }
            }
            eprintln!("turned noise {angle} {center:?} max {max:e}");
            assert!(max <= 1e-5, "{angle} {center:?} max {max:e}");
        }
    }
}

/// Develop takes Dehaze's light from the exact percentiles, the reference
/// render from the shipped selection, which can miss them. Nobody may see that
/// over the slider's range.
#[test]
fn exact_dehaze_light_is_not_visible() {
    for name in ["d750.nef", "z62.nef"] {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../bench/work/corpus").join(name);
        let mut doc = Document::open(&path).unwrap();
        for amount in [-100., -40., 40., 100.] {
            let mut s = doc.baseline.clone();
            s.set(ControlId::Dehaze, amount);
            doc.apply_edit(&s).unwrap();
            let history = Document::render_history(&doc.source, &doc.history, &s, false).unwrap().into_owned();
            for fit in [[1024, 684], [1280, 800]] {
                let shipped = lx_pipe::raw_prefix::render_stock(&doc.source, &history, Some(fit)).unwrap();
                let develop = lx_pipe::raw_prefix::render_develop(&doc.source, &history, Some(fit)).unwrap();
                additions_close(&develop, &shipped, &format!("{name} Dehaze {amount}"));
            }
        }
    }
}
