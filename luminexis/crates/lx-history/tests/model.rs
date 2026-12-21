use lx_history::{
    BLEND_SIZE, FOR_NOT_MONO, FOR_RAW, History, ImageMetadata, Instance, IopOrder, LoadOptions,
    OrderVersion, Workflow, modules, read_xmp, select_presets, shipped_presets,
};

#[test]
fn masked_duplicates_follow_the_base_and_keep_independent_edits() {
    use lx_history::{BlendParams, HistoryError, StoredForm};
    let mut history = History::load(ImageMetadata::default(), LoadOptions::default()).unwrap();
    history.add_module("exposure").unwrap();
    let base = Instance::base("exposure");
    let mut blend = history.blend_params(&base).unwrap();
    blend.mask_mode = BlendParams::UNIFORM | BlendParams::DRAWN;
    blend.form_id = 42;
    blend.opacity = 65.0;
    let cursor = history.rows().len();
    assert_eq!(
        history.add_masked_instance("exposure", "missing".into(), None, &blend, &[]),
        Err(HistoryError::InvalidMaskReference)
    );
    assert_eq!(history.rows().len(), cursor);
    let circle = StoredForm {
        id: 42, kind: 1, name: "Circle".into(), version: 6, point_count: 1,
        points: [0.5f32, 0.5, 0.2, 0.1].into_iter().flat_map(f32::to_le_bytes).collect(),
        source: [0; 8],
    };
    let first = history.add_masked_instance(
        "exposure", "Subject".into(), None, &blend, std::slice::from_ref(&circle),
    ).unwrap();
    let second = history.add_masked_instance("exposure", "Backdrop".into(), None, &blend, &[]).unwrap();
    let ids: Vec<_> = history.order().entries().iter()
        .filter(|id| id.operation == "exposure").cloned().collect();
    assert_eq!(ids, [base.clone(), second.clone(), first.clone()]);
    assert_eq!(history.active_forms(), &[circle]);
    assert_eq!(history.blend_params(&first).unwrap(), blend);
    let previous = history.effective(&base).unwrap();
    history.set_instance_param(&first, "exposure", 0.75).unwrap();
    assert_eq!(history.effective(&base).unwrap(), previous);
    assert_ne!(history.effective(&first).unwrap().params, history.effective(&second).unwrap().params);
    assert_eq!(history.blend_params(&first).unwrap(), blend);
    assert!(matches!(
        history.add_masked_instance("temperature", "Local WB".into(), None, &blend, &[]),
        Err(HistoryError::NoAdditionalInstance(_))
    ));
    history.set_cursor(cursor).unwrap();
    assert!(history.active_forms().is_empty());
    assert!(!history.effective(&first).unwrap().enabled);
    assert!(!history.effective(&second).unwrap().enabled);
}

#[test]
fn orders_round_trip_every_registered_module() {
    assert_eq!(modules().len(), 93);
    for version in [
        OrderVersion::Legacy,
        OrderVersion::V30Raw,
        OrderVersion::V30Jpeg,
        OrderVersion::V50Raw,
        OrderVersion::V50Jpeg,
    ] {
        let order = IopOrder::builtin(version).unwrap();
        assert_eq!(order.version(), version);
        assert_eq!(IopOrder::from_text(&order.to_text()).unwrap(), order);
        let mut binary = Vec::new();
        for id in order.entries() {
            assert!(modules().contains_key(id.operation.as_str()));
            binary.extend_from_slice(&(id.operation.len() as i32).to_le_bytes());
            binary.extend_from_slice(id.operation.as_bytes());
            binary.extend_from_slice(&id.priority.to_le_bytes());
        }
        assert_eq!(IopOrder::from_preset(&binary).unwrap(), order);
        assert!(IopOrder::from_preset(&binary[..binary.len() - 1]).is_err());
    }
    let exposure = Instance::base("exposure");
    assert_eq!(
        IopOrder::builtin(OrderVersion::V50Raw)
            .unwrap()
            .position(&exposure),
        Some(2500)
    );
    assert_eq!(
        IopOrder::builtin(OrderVersion::V50Jpeg)
            .unwrap()
            .position(&exposure),
        Some(2600)
    );
    assert!(IopOrder::from_text("rawprepare,0,exposure,0,exposure,0,gamma,0").is_err());
}

#[test]
fn raster_load_and_bridge_edits() {
    let mut history = History::load(ImageMetadata::default(), LoadOptions::default()).unwrap();
    let ops: Vec<_> = history
        .rows()
        .iter()
        .map(|row| row.instance.operation.as_str())
        .collect();
    assert_eq!(ops, ["colorin", "colorout", "gamma", "flip"]);
    assert_eq!(history.preset_decisions()[0].name, "_builtin_auto");
    assert!(
        history
            .rows()
            .iter()
            .all(|row| row.enabled && row.blend.len() == BLEND_SIZE)
    );
    let saved = history.rows().to_vec();
    history.add_module("flip").unwrap();
    assert_eq!(history.rows(), saved);
    history.add_module("sharpen").unwrap();
    history.set_enabled("sharpen", false).unwrap();
    history.set_param("sharpen", "amount", 1.375).unwrap();
    let row = &history.rows()[4];
    assert_eq!(row.iop_order, 4600);
    assert_eq!(row.params, [0, 0, 0, 64, 0, 0, 176, 63, 0, 0, 0, 63]);
    assert!(!row.enabled);
    assert_eq!(history.get_param("sharpen", "amount").unwrap(), 1.375);
}

#[test]
fn alternate_workflows_and_monochrome_defaults() {
    let image = ImageMetadata {
        raw_prepare: true,
        raw: true,
        monochrome: true,
        monochrome_sensor: true,
        monochrome_for_presets: true,
        sensor_white_point: 4095,
        ..ImageMetadata::default()
    };
    let scene = History::load(image.clone(), LoadOptions::default()).unwrap();
    assert!(
        !scene
            .defaults(&Instance::base("temperature"))
            .unwrap()
            .enabled
    );
    assert!(
        !scene
            .defaults(&Instance::base("highlights"))
            .unwrap()
            .enabled
    );
    assert!(!scene.needs_camera_adaptation());
    assert_eq!(
        scene.get_param("demosaic", "demosaicing_method").unwrap(),
        3.0
    );
    assert_eq!(scene.get_param("exposure", "exposure").unwrap(), 0.0);
    let display = History::load(
        image.clone(),
        LoadOptions {
            workflow: Workflow::DisplayReferred,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(display.order().version(), OrderVersion::Legacy);
    assert!(
        display
            .preset_decisions()
            .iter()
            .any(|decision| decision.operation == "basecurve")
    );
    assert!(
        display
            .get_param("sigmoid", "middle_grey_contrast")
            .is_err()
    );
    let none = History::load(
        image,
        LoadOptions {
            workflow: Workflow::None,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(none.order().version(), OrderVersion::V50Raw);
    assert_eq!(none.preset_decisions().len(), 1);
}

#[test]
fn multiple_instances_use_last_enabled_row_and_preserve_pipe_positions() {
    let mut history = History::load(ImageMetadata::default(), LoadOptions::default()).unwrap();
    history.add_module("exposure").unwrap();
    history.set_param("exposure", "exposure", 0.5).unwrap();
    let extra = history.add_instance("exposure", "second".into()).unwrap();
    assert!(
        history.order().position(&extra) < history.order().position(&Instance::base("exposure"))
    );
    assert_eq!(history.order().version(), OrderVersion::V50Jpeg);
    history.set_param("exposure", "exposure", 2.0).unwrap();
    assert_eq!(history.get_param("exposure", "exposure").unwrap(), 2.0);
    history.set_enabled("exposure", false).unwrap();
    assert!(
        history
            .rows()
            .iter()
            .filter(|row| row.instance.operation == "exposure")
            .all(|row| !row.enabled)
    );
    history.set_cursor(history.rows().len() - 1).unwrap();
    assert_eq!(history.get_param("exposure", "exposure").unwrap(), 0.5);
    history.add_module("sharpen").unwrap();
    assert!(!history.rows().iter().any(|row| row.instance == extra));
}

#[test]
fn preset_matching_uses_alias_ranges_and_format_exclusions() {
    let builtin = shipped_presets()
        .iter()
        .find(|preset| preset.operation == "exposure")
        .unwrap();
    let mut user = builtin.clone();
    user.name = "custom".into();
    user.write_protected = false;
    user.make = "n_kon".into();
    user.model = "Z %".into();
    user.lens = "NIKKOR%".into();
    user.iso = 100.0..=800.0;
    user.exposure = 0.001..=0.5;
    user.aperture = 2.8_f32 as f64..=5.6;
    user.focal_length = 24.0..=70.0;
    user.format = FOR_RAW | FOR_NOT_MONO;
    let mut image = ImageMetadata {
        make: "NIKON CORPORATION".into(),
        model: "UNRELATED".into(),
        camera_make: "Nikon".into(),
        camera_alias: "Z 6 II".into(),
        lens: "NIKKOR Z 24-70mm".into(),
        iso: 800.0,
        exposure: 0.125,
        aperture: 2.8,
        focal_length: 24.0,
        raw_prepare: true,
        ..Default::default()
    };
    let presets = [builtin.clone(), user];
    assert_eq!(
        select_presets(&presets, &image, Workflow::SceneReferred).history,
        [&presets[1]]
    );
    image.monochrome_for_presets = true;
    assert_eq!(
        select_presets(&presets, &image, Workflow::SceneReferred).history,
        [&presets[0]]
    );
}

#[test]
fn xmp_import_is_read_only_and_migrates_legacy_exposure() {
    let xml = r#"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:d="http://darktable.sf.net/">
        <rdf:Description d:xmp_version="5" d:iop_order_version="5" d:history_end="1" d:auto_presets_applied="1">
          <d:history><rdf:Seq>
           <rdf:li d:num="0" d:operation="exposure" d:modversion="2" d:enabled="1" d:params="000080b90000803f0000803f"/>
           <rdf:li d:num="1" d:operation="sigmoid" d:modversion="1" d:enabled="0" d:params="0000803f0000000000000000000000000000000000000000"/>
          </rdf:Seq></d:history>
        </rdf:Description></rdf:RDF>"#;
    let imported = read_xmp(xml).unwrap();
    let history =
        History::load_import(ImageMetadata::default(), LoadOptions::default(), imported).unwrap();
    assert_eq!(history.active_rows().len(), 5);
    let exposure = &history.active_rows()[4];
    assert_eq!(exposure.version, 7);
    assert_eq!(
        exposure.params,
        [
            0, 0, 0, 0, 0, 0, 128, 185, 0, 0, 128, 63, 0, 0, 72, 66, 0, 0, 128, 192, 0, 0, 0, 0, 0,
            0, 0, 0
        ]
    );
    let sigmoid = &history.rows()[5];
    assert_eq!(sigmoid.version, 3);
    assert_eq!(sigmoid.params.len(), 56);
    assert!(sigmoid.params[24..].iter().all(|&byte| byte == 0));
    assert!(
        history
            .get_param("sigmoid", "middle_grey_contrast")
            .is_err()
    );
    assert!(read_xmp(&xml.replace("000080b9", "not-hex!")).is_err());
}

#[test]
fn first_develop_resolves_an_imported_builtin_order() {
    let xml = r#"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:d="http://darktable.sf.net/">
        <rdf:Description d:xmp_version="5" d:history_end="1" d:auto_presets_applied="0">
          <d:history><rdf:Seq>
           <rdf:li d:num="0" d:operation="sharpen" d:modversion="1" d:enabled="1" d:params="0000803f3333b33e0000003f"/>
          </rdf:Seq></d:history>
        </rdf:Description></rdf:RDF>"#;
    let image = ImageMetadata { raw: true, raw_prepare: true, ..Default::default() };
    let history = History::load_import(image.clone(), LoadOptions::default(), read_xmp(xml).unwrap()).unwrap();
    assert_eq!(history.order().version(), OrderVersion::V50Raw);
    let applied = xml.replace("auto_presets_applied=\"0\"", "auto_presets_applied=\"1\"");
    let history = History::load_import(image, LoadOptions::default(), read_xmp(&applied).unwrap()).unwrap();
    assert_eq!(history.order().version(), OrderVersion::Legacy);
}
