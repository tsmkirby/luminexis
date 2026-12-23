use lx_semantic::*;
use std::collections::HashMap;

fn val(w: &[NativeWrite], m: &str, f: &str) -> f64 {
    w.iter().find(|x| x.module == m && x.field == f).unwrap_or_else(|| panic!("{m}.{f} missing")).value
}

#[test]
fn neutral_composes_to_module_defaults() {
    // Decision 6: neutral = untouched loaded state, so the real composition is empty.
    assert!(SemanticState::default().compose().is_empty());
    let w = SemanticState::default().compose_all();
    // Dossier values: exposure +0.7 EV; sigmoid contrast 1.5; toneequal.c:171-179 bands 0; colorbalancergb 0.
    assert_eq!(val(&w, "exposure", "exposure"), 0.7);
    assert_eq!(val(&w, "sigmoid", "middle_grey_contrast"), 1.5);
    for f in ["noise", "ultra_deep_blacks", "deep_blacks", "blacks", "shadows", "midtones", "highlights", "whites", "speculars"] {
        assert_eq!(val(&w, "toneequal", f), 0.0, "{f}");
    }
    assert_eq!(val(&w, "colorbalancergb", "vibrance"), 0.0);
    assert_eq!(val(&w, "colorbalancergb", "saturation_global"), 0.0);
    assert_eq!(val(&w, "channelmixerrgb", "illuminant"), 10.0);
    for f in FIELDS.iter().filter(|f| f.module != "channelmixerrgb") {
        assert_eq!(val(&w, f.module, f.field), f.default);
    }
    assert!(SemanticState::default().is_neutral());
    assert_eq!(SemanticState::default().required_modules(), ["sigmoid"]);
}

#[test]
fn ownership_is_declared_and_checked() {
    let mut owners: HashMap<(&str, &str), Vec<(ControlId, Transfer)>> = HashMap::new();
    for s in &SPECS {
        for b in s.bindings {
            owners.entry((b.module, b.field)).or_default().push((s.id, b.transfer));
            assert!(field(b.module, b.field).is_some(), "{}.{} not registered", b.module, b.field);
        }
    }
    for ((m, f), o) in &owners {
        let rule = field(m, f).unwrap().rule;
        if o.len() > 1 {
            assert_eq!(rule, Rule::SumClamped, "{m}.{f} shared by {} controls without a composition rule", o.len());
            assert!(o.iter().all(|(_, t)| matches!(t, Transfer::Lin(_))), "{m}.{f}: shared field needs additive transfers");
        }
        if rule == Rule::SumClamped {
            assert!(o.iter().all(|(_, t)| matches!(t, Transfer::Lin(_))));
        }
    }
    // The shared fields are exactly the intended overlaps.
    let mut shared: Vec<_> = owners.iter().filter(|(_, o)| o.len() > 1).map(|(k, _)| k.1).collect();
    shared.sort();
    assert_eq!(shared, ["deep_blacks", "whites"]);
    // Every registered scalar field has an owner; WB fields are owned by the WB composer only.
    for f in FIELDS.iter().filter(|f| f.module != "channelmixerrgb") {
        assert!(owners.contains_key(&(f.module, f.field)), "{}.{} has no owner", f.module, f.field);
    }
    for w in SemanticState::default().compose_all().iter().filter(|w| w.module == "channelmixerrgb") {
        assert!(!owners.contains_key(&(w.module, w.field)));
    }
    let w = SemanticState::default().compose_all();
    let mut seen = std::collections::HashSet::new();
    assert!(w.iter().all(|x| seen.insert((x.module, x.field))), "duplicate native write");
}

#[test]
fn only_mixer_writes_colorequal() {
    for s in &SPECS {
        for b in s.bindings {
            assert_ne!(b.module, "colorequal", "{}", s.key);
        }
    }
    let neutral = SemanticState::default().compose();
    assert!(neutral.iter().all(|w| w.module != "colorequal"));
    let mut s = SemanticState::default();
    s.set_mixer(MixerId::new(Band::Blue, MixerChannel::Sat), -20.0);
    let w = s.compose();
    assert_eq!(w.iter().filter(|x| x.module == "colorequal").map(|x| x.field).collect::<Vec<_>>(), ["sat_blue"]);
    assert!((val(&w, "colorequal", "sat_blue") - 0.8).abs() < 1e-12);
    s.set_mixer(MixerId::new(Band::Cyan, MixerChannel::Hue), 5.0);
    let fields: Vec<_> = s.compose().iter().filter(|x| x.module == "colorequal").map(|x| x.field).collect();
    assert_eq!(fields, ["hue_cyan", "sat_blue"]);
    assert!(s.required_modules().contains(&"colorequal"));
    s.set_mixer(MixerId::new(Band::Blue, MixerChannel::Sat), 0.0);
    s.set_mixer(MixerId::new(Band::Cyan, MixerChannel::Hue), 0.0);
    assert!(!s.compose().iter().any(|x| x.module == "colorequal"));
    assert!(!s.required_modules().contains(&"colorequal"));
    for basic in &SPECS {
        let mut state = SemanticState::default();
        state.set(basic.id, basic.max);
        assert!(state.compose().iter().all(|w| w.module != "colorequal"), "{}", basic.key);
    }
}

#[test]
fn basic_writes_no_field_of_any_mapper() {
    use lx_semantic::rendering::BASE_CURVE_ARRAYS;
    use std::collections::HashSet;

    let mut mapper_fields = HashSet::new();
    let mut ids = HashSet::new();
    for character in RenderingCharacter::ALL {
        assert_eq!(character.params().len(), match character {
            RenderingCharacter::AgX => 36,
            RenderingCharacter::Sigmoid => 14,
            RenderingCharacter::Filmic => 29,
            RenderingCharacter::BaseCurve => 4,
        });
        for p in character.params() {
            assert!(ids.insert(p.key));
            assert!(mapper_fields.insert((character.module(), p.field)));
            assert!(p.neutral >= p.min && p.neutral <= p.max && p.step > 0.0);
        }
    }
    mapper_fields.extend(BASE_CURVE_ARRAYS.map(|f| ("basecurve", f)));
    for basic in &SPECS {
        let mut state = SemanticState::default();
        for value in [basic.min, basic.max] {
            state.set(basic.id, value);
            for w in state.compose() {
                assert!(!mapper_fields.contains(&(w.module, w.field)), "{}", basic.key);
                assert!(RenderingCharacter::ALL.iter().all(|c| c.module() != w.module));
            }
        }
    }
}

#[test]
fn mapper_selection_is_exclusive_and_preserves_edits_and_resets() {
    use lx_semantic::rendering::SIGMOID;
    let mut s = SemanticState::default();
    let p = &SIGMOID[0];
    s.capture_baseline(|m, f| (m == "sigmoid" && f == p.field).then_some(1.25));
    assert!(s.compose().is_empty());
    s.set_rendering(p, 1.75);
    let mut applied = Vec::new();
    for character in RenderingCharacter::ALL {
        s.set_character(character);
        let enabled: Vec<_> = RenderingCharacter::ALL.into_iter().filter(|&c| s.mapper_enabled(c)).collect();
        assert_eq!(enabled, [character]);
        assert_eq!(s.required_modules(), [character.module()]);
        assert_eq!(s.rendering_value(p), 1.75);
        assert_eq!(val(&s.compose_restoring(&mut applied), "sigmoid", p.field), 1.75);
    }
    s.reset_rendering(p);
    s.set_character(RenderingCharacter::Sigmoid);
    assert!(s.is_neutral());
    assert_eq!(val(&s.compose_restoring(&mut applied), "sigmoid", p.field), 1.25);
}

#[test]
fn compose_is_idempotent_and_history_free() {
    let mut a = SemanticState::default();
    a.set(ControlId::Exposure, 1.0);
    a.set(ControlId::Shadows, 40.0);
    a.set(ControlId::Highlights, -30.0);
    assert_eq!(a.compose(), a.compose());
    // Reaching the same canonical values by another path gives identical native params (no accumulation).
    let mut b = SemanticState::default();
    for v in [0.3, 2.0, -1.0, 0.5, 1.0] {
        b.set(ControlId::Exposure, v);
    }
    b.adjust(ControlId::Shadows, 100.0);
    b.set(ControlId::Shadows, 40.0);
    b.set(ControlId::Highlights, 99.0);
    b.set(ControlId::Highlights, -30.0);
    assert_eq!(a.compose(), b.compose());
    assert_eq!(val(&a.compose(), "exposure", "exposure"), 1.7);
}

#[test]
fn shared_fields_sum_and_clamp() {
    let mut s = SemanticState::default();
    s.set(ControlId::Highlights, 100.0);
    s.set(ControlId::Whites, 100.0);
    let w = s.compose();
    assert!((val(&w, "toneequal", "whites") - 1.0).abs() < 1e-12); // 0.35 + 0.65
    assert_eq!(val(&w, "toneequal", "speculars"), 1.0);
    s.set(ControlId::Blacks, 100.0);
    s.set(ControlId::Shadows, 100.0);
    assert!((val(&s.compose(), "toneequal", "deep_blacks") - 0.5).abs() < 1e-12);
    assert_eq!(s.required_modules(), ["toneequal", "sigmoid"]);
}

#[test]
fn endpoints_and_monotonic() {
    for s in &SPECS {
        let mut prev: Option<Vec<f64>> = None;
        for i in 0..=20 {
            let mut st = SemanticState::default();
            st.set(s.id, s.min + (s.max - s.min) * i as f64 / 20.0);
            let w = st.compose_all();
            for x in &w {
                if let Some(f) = field(x.module, x.field) {
                    assert!(x.value >= f.min && x.value <= f.max, "{} out of native range", s.key);
                }
            }
            let vals: Vec<f64> = w.iter().filter(|x| x.module != "channelmixerrgb").map(|x| x.value).collect();
            if let Some(p) = &prev {
                if !matches!(s.id, ControlId::Temp | ControlId::Tint) {
                    assert!(vals.iter().zip(p).all(|(a, b)| a >= b), "{} not monotonic", s.key);
                }
            }
            prev = Some(vals);
        }
    }
    let mut s = SemanticState::default();
    s.set(ControlId::Contrast, -100.0);
    assert!((val(&s.compose(), "colorbalancergb", "contrast") + 0.5).abs() < 1e-12);
    s.set(ControlId::Contrast, 100.0);
    assert!((val(&s.compose(), "colorbalancergb", "contrast") - 0.5).abs() < 1e-12);
    s.set(ControlId::Exposure, 99.0);
    assert_eq!(s.get(ControlId::Exposure), 5.0);
    s.set(ControlId::Exposure, f64::NAN);
    assert_eq!(s.get(ControlId::Exposure), 5.0);
}

#[test]
fn white_balance_presets_and_shift() {
    let mut s = SemanticState::default();
    for (p, ill) in [(WbPreset::A, 1.0), (WbPreset::D50, 0.0), (WbPreset::E, 3.0), (WbPreset::LedB5, 5.0)] {
        s.set_preset(p.clone());
        assert_eq!(val(&s.compose(), "channelmixerrgb", "illuminant"), ill, "{p:?}");
    }
    s.set_preset(WbPreset::D65);
    let w = s.compose();
    assert_eq!((val(&w, "channelmixerrgb", "illuminant"), val(&w, "channelmixerrgb", "temperature")), (2.0, 6504.0));
    s.set_preset(WbPreset::F7);
    assert_eq!(val(&s.compose(), "channelmixerrgb", "illum_fluo"), 6.0);
    // Auto without an estimate behaves like As Shot; with one it writes custom xy.
    s.set_preset(WbPreset::Auto);
    assert!(s.compose().is_empty());
    s.auto_xy = Some((0.32, 0.33));
    let w = s.compose();
    assert_eq!(val(&w, "channelmixerrgb", "illuminant"), 7.0);
    assert!((val(&w, "channelmixerrgb", "x") - 0.32).abs() < 1e-9 && (val(&w, "channelmixerrgb", "y") - 0.33).abs() < 1e-9);
    // Temp + = warmer image = bluer assumed illuminant = smaller x; Tint + = greener assumed illuminant = larger y.
    let mut t = SemanticState::default();
    t.as_shot_xy = (0.3127, 0.3290);
    t.set(ControlId::Temp, 50.0);
    let warm = t.compose();
    assert_eq!(val(&warm, "channelmixerrgb", "illuminant"), 7.0);
    assert!(val(&warm, "channelmixerrgb", "x") < 0.3127);
    t.reset(ControlId::Temp);
    t.set(ControlId::Tint, 20.0);
    assert!(val(&t.compose(), "channelmixerrgb", "y") > 0.3290);
    t.reset_wb();
    assert!(t.compose().is_empty(), "neutral WB writes nothing to channelmixerrgb");
}

#[test]
fn baseline_is_read_not_assumed_and_restore_is_exact() {
    let mut s = SemanticState::default();
    s.capture_baseline(|m, f| match (m, f) {
        ("exposure", "exposure") => Some(0.35),
        ("channelmixerrgb", "illuminant") => Some(6.0),
        ("channelmixerrgb", "x") => Some(0.3502),
        ("channelmixerrgb", "y") => Some(0.3550),
        _ => None,
    });
    assert_eq!(s.baseline.exposure, 0.35);
    assert_eq!(s.as_shot_xy, (0.3502, 0.3550));
    assert!(s.compose().is_empty());
    let mut applied = Vec::new();
    assert!(s.compose_restoring(&mut applied).is_empty());
    s.set(ControlId::Exposure, 1.0);
    s.set(ControlId::Temp, 20.0);
    let w = s.compose_restoring(&mut applied);
    assert!((val(&w, "exposure", "exposure") - 1.35).abs() < 1e-12);
    assert_eq!(val(&w, "channelmixerrgb", "illuminant"), 7.0);
    s.reset(ControlId::Exposure);
    s.reset(ControlId::Temp);
    let w = s.compose_restoring(&mut applied);
    assert_eq!(val(&w, "exposure", "exposure"), 0.35);
    assert_eq!(val(&w, "channelmixerrgb", "illuminant"), 6.0);
    assert_eq!(val(&w, "channelmixerrgb", "x"), 0.3502);
    assert!(w.iter().all(|x| x.module == "exposure" || x.module == "channelmixerrgb"));
    // Contrast applies a scene-referred offset to the loaded value.
    s.capture_baseline(|m, f| (m == "colorbalancergb" && f == "contrast").then_some(0.2));
    s.set(ControlId::Contrast, 100.0);
    assert!((val(&s.compose(), "colorbalancergb", "contrast") - 0.7).abs() < 1e-12);
}

#[test]
fn reset_semantics_and_versions() {
    let mut s = SemanticState::default();
    assert_eq!(s.version(), 0);
    s.set(ControlId::Vibrance, 30.0);
    s.set(ControlId::Saturation, -10.0);
    s.set_preset(WbPreset::D65);
    let v = s.version();
    s.set(ControlId::Vibrance, 30.0); // no change, no bump
    assert_eq!(s.version(), v);
    s.reset(ControlId::Vibrance);
    assert_eq!(s.get(ControlId::Vibrance), 0.0);
    assert_eq!(s.get(ControlId::Saturation), -10.0);
    assert_eq!(s.wb_preset, WbPreset::D65); // a control reset leaves the preset
    s.reset_all();
    assert!(s.is_neutral());
    assert_eq!(s.compose(), SemanticState::default().compose());
}

#[test]
fn parser_cases() {
    use ControlId::*;
    let rel = |c, v| Command::Set { control: c, value: Value::Relative(v) };
    let abs = |c, v| Command::Set { control: c, value: Value::Absolute(v) };
    assert_eq!(parse_command("shadows +20"), rel(Shadows, 20.0));
    assert_eq!(parse_command("Shadows -15"), rel(Shadows, -15.0));
    assert_eq!(parse_command("shadows 20"), abs(Shadows, 20.0));
    assert_eq!(parse_command("shadows to -20"), abs(Shadows, -20.0));
    assert_eq!(parse_command("exposure =1.5"), abs(Exposure, 1.5));
    assert_eq!(parse_command("  vibrance   +10% "), rel(Vibrance, 10.0));
    assert_eq!(parse_command("warmer"), rel(Temp, 10.0));
    assert_eq!(parse_command("cooler 5"), rel(Temp, -5.0));
    assert_eq!(parse_command("brighter"), rel(Exposure, 0.3));
    assert_eq!(parse_command("darker 0.5"), rel(Exposure, -0.5));
    assert_eq!(parse_command("more contrast"), rel(Contrast, 20.0));
    assert_eq!(parse_command("less saturation"), rel(Saturation, -25.0));
    assert_eq!(parse_command("reset"), Command::ResetAll);
    assert_eq!(parse_command("reset shadows"), Command::Reset(Shadows));
    assert_eq!(parse_command("reset wb"), Command::ResetWb);
    assert_eq!(parse_command("d65"), Command::Preset(WbPreset::D65));
    assert_eq!(parse_command("wb as shot"), Command::Preset(WbPreset::AsShot));
    assert_eq!(parse_command("tungsten"), Command::Preset(WbPreset::A));
    assert_eq!(parse_command("auto"), Command::Preset(WbPreset::Auto));
    assert_eq!(parse_command("make it moody"), Command::Search("make it moody".into()));
    assert_eq!(parse_command("shadows lots"), Command::Search("shadows lots".into()));
    assert_eq!(parse_command("shadows +NaN"), Command::Search("shadows +NaN".into()));
    assert_eq!(parse_command(""), Command::Search(String::new()));
    assert_eq!(parse_command("Vibrance"), Command::Search("Vibrance".into()));
    assert_eq!(
        parse_command("blue saturation -20"),
        Command::SetMixer { band: Band::Blue, channel: MixerChannel::Sat, value: Value::Relative(-20.0) }
    );
    assert_eq!(
        parse_command("aqua hue 12"),
        Command::SetMixer { band: Band::Cyan, channel: MixerChannel::Hue, value: Value::Absolute(12.0) }
    );
    assert_eq!(
        parse_command("purple luminance +5"),
        Command::SetMixer { band: Band::Lavender, channel: MixerChannel::Lum, value: Value::Relative(5.0) }
    );
    assert_eq!(
        parse_command("sky hue +5"),
        Command::Sky { channel: MixerChannel::Hue, value: Value::Relative(5.0) }
    );
    assert!(matches!(
        parse_command("sat 500"),
        Command::Set { control: ControlId::Saturation, value: Value::Absolute(v) } if v == 500.0
    ));
    assert!(matches!(
        parse_command("less saturation"),
        Command::Set { control: ControlId::Saturation, value: Value::Relative(v) } if v < 0.0
    ));
    let mut s = SemanticState::default();
    if let Command::Set { control, value: Value::Relative(d) } = parse_command("shadows +20") {
        s.adjust(control, d);
    }
    assert_eq!(s.get(Shadows), 20.0);
}
