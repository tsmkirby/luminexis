//! Run with the C++ oracle and a Lensfun version_1 directory.
use std::{
    io::{Cursor, Read},
    path::PathBuf,
    process::Command,
};

use lx_lensfun::*;

struct Oracle(Cursor<Vec<u8>>, String);

impl Oracle {
    fn word(&mut self, expected: u32) {
        let mut bytes = [0; 4];
        self.0.read_exact(&mut bytes).unwrap();
        assert_eq!(
            u32::from_le_bytes(bytes),
            expected,
            "offset {} {}",
            self.0.position() - 4,
            self.1
        );
    }

    fn len(&mut self, expected: usize) {
        self.word(expected.try_into().unwrap());
    }

    fn float(&mut self, expected: f32) {
        self.word(expected.to_bits());
    }

    fn string(&mut self, expected: Option<&str>) {
        if let Some(expected) = expected {
            self.len(expected.len());
            let mut text = vec![0; expected.len()];
            self.0.read_exact(&mut text).unwrap();
            assert_eq!(std::str::from_utf8(&text).unwrap(), expected);
        } else {
            self.word(u32::MAX);
        }
    }

    fn localized(&mut self, value: &LocalizedString) {
        self.string(value.default_text());
        self.len(value.translations().count());
        for (code, text) in value.translations() {
            self.string(Some(code));
            self.string(Some(text));
        }
    }

    fn floats(&mut self, values: impl IntoIterator<Item = f32>) {
        for value in values {
            self.float(value);
        }
    }

    fn strings(&mut self, strings: &[String]) {
        self.len(strings.len());
        for string in strings {
            self.string(Some(string));
        }
    }

    fn snapshot(&mut self, db: &Database) {
        self.len(db.mounts().len());
        for mount in db.mounts() {
            self.localized(&mount.name);
            self.strings(&mount.compatible);
        }
        self.len(db.cameras().len());
        for camera in db.cameras() {
            self.localized(&camera.maker);
            self.localized(&camera.model);
            self.localized(&camera.variant);
            self.string(camera.mount.as_deref());
            self.float(camera.crop_factor);
        }
        self.len(db.lenses().len());
        for lens in db.lenses() {
            self.localized(&lens.maker);
            self.localized(&lens.model);
            self.floats([
                lens.min_focal,
                lens.max_focal,
                lens.min_aperture,
                lens.max_aperture,
            ]);
            self.strings(&lens.mounts);
            self.floats([
                lens.center_x,
                lens.center_y,
                lens.crop_factor,
                lens.aspect_ratio,
            ]);
            self.word(lens.lens_type as u32);
            self.len(lens.distortion.len());
            for calibration in &lens.distortion {
                self.word(calibration.model as u32);
                self.float(calibration.focal);
                self.floats(calibration.terms);
            }
            self.len(lens.tca.len());
            for calibration in &lens.tca {
                self.word(calibration.model as u32);
                self.float(calibration.focal);
                self.floats(calibration.terms);
            }
            self.len(lens.vignetting.len());
            for calibration in &lens.vignetting {
                self.word(calibration.model as u32);
                self.floats([
                    calibration.focal,
                    calibration.aperture,
                    calibration.distance,
                ]);
                self.floats(calibration.terms);
            }
            self.len(lens.crop.len());
            for calibration in &lens.crop {
                self.word(calibration.mode as u32);
                self.float(calibration.focal);
                self.floats(calibration.bounds);
            }
            self.len(lens.fov.len());
            for calibration in &lens.fov {
                self.floats([calibration.focal, calibration.field_of_view]);
            }
            self.len(lens.real_focal.len());
            for calibration in &lens.real_focal {
                self.floats([calibration.focal, calibration.real_focal]);
            }
        }
        eprintln!(
            "Compared {} mounts, {} cameras and {} lenses",
            db.mounts().len(),
            db.cameras().len(),
            db.lenses().len()
        );
    }

    fn matches<T>(&mut self, source: &[T], results: Vec<Match<'_, T>>) {
        self.len(results.len());
        for result in results {
            self.len(index(source, result.item));
            self.word(result.score as u32);
        }
    }

    fn searches(&mut self, db: &Database) {
        for (i, mount) in db.mounts().iter().enumerate() {
            let name = mount.name.default_text().unwrap();
            self.len(index(db.mounts(), db.find_mount(name).unwrap()));
            self.string(Some(db.mount_name(name, "en")));
            assert_eq!(index(db.mounts(), db.find_mount(name).unwrap()), i);
        }

        let flags = |bits: u8| SearchFlags {
            loose: bits & 1 != 0,
            sort_and_uniquify: bits & 2 != 0,
        };
        for camera in db.cameras() {
            let maker = camera.maker.default_text();
            let model = camera.model.default_text();
            for maker in [maker, None] {
                let matches = db.find_cameras(maker, model);
                self.len(matches.len());
                for camera in matches {
                    self.len(index(db.cameras(), camera));
                }
            }
            for bits in [0, 1] {
                self.matches(db.cameras(), db.find_cameras_ext(maker, model, flags(bits)));
            }
            for bits in [0, 2] {
                self.matches(
                    db.lenses(),
                    db.find_lenses_for_camera(Some(camera), None, None, flags(bits)),
                );
            }
        }
        for lens in db.lenses() {
            for bits in [0, 1, 2, 3] {
                self.matches(
                    db.lenses(),
                    db.find_lenses_for_camera(
                        None,
                        lens.maker.default_text(),
                        lens.model.default_text(),
                        flags(bits),
                    ),
                );
            }
            for bits in [0, 1, 2, 3] {
                self.matches(db.lenses(), db.find_lenses(lens, flags(bits)));
            }
        }
        eprintln!(
            "Compared {} ordered, scored or exact lookups",
            db.mounts().len() * 2 + db.cameras().len() * 6 + db.lenses().len() * 8
        );
    }
    fn descriptions(&mut self) {
        let descriptions = [
            DistortionModel::None.description(),
            DistortionModel::Poly3.description(),
            DistortionModel::Poly5.description(),
            DistortionModel::PtLens.description(),
            TcaModel::None.description(),
            TcaModel::Linear.description(),
            TcaModel::Poly3.description(),
            VignettingModel::None.description(),
            VignettingModel::Pa.description(),
            CropMode::None.description(),
            CropMode::Rectangle.description(),
            CropMode::Circle.description(),
            LensType::Unknown.description(),
            LensType::Rectilinear.description(),
            LensType::Fisheye.description(),
            LensType::Panoramic.description(),
            LensType::Equirectangular.description(),
            LensType::Orthographic.description(),
            LensType::Stereographic.description(),
            LensType::Equisolid.description(),
            LensType::Thoby.description(),
        ];
        for description in descriptions {
            self.string(Some(description.name));
            self.string(Some(description.details));
            self.len(description.parameters.len());
            for parameter in description.parameters {
                self.string(Some(parameter.name));
                self.floats([parameter.min, parameter.max, parameter.default]);
            }
        }
    }

    fn corpus_searches(&mut self, db: &Database) {
        for line in include_str!("../oracle/corpus.tsv").lines() {
            let fields: Vec<_> = line.split('\t').collect();
            let [maker, model, lens_maker, lens_model] = fields.as_slice() else {
                panic!("invalid corpus query: {line}");
            };
            let cameras = db.find_cameras(Some(maker), Some(model));
            self.len(cameras.len());
            for camera in cameras {
                self.len(index(db.cameras(), camera));
            }
            for flags in search_flags() {
                self.matches(
                    db.cameras(),
                    db.find_cameras_ext(Some(maker), Some(model), flags),
                );
                for lens_maker in [Some(*lens_maker), None] {
                    self.matches(
                        db.lenses(),
                        db.find_lenses_for_camera(
                            cameras.first(),
                            lens_maker,
                            Some(lens_model),
                            flags,
                        ),
                    );
                }
            }
        }
    }

    fn modifier_results(&mut self, lens: &Lens) {
        #[repr(align(16))]
        struct Aligned<T>(T);
        let mut coords = Aligned([[[0.0; 2]; 3]; 9 * 5]);
        let mut pixels = Aligned([0.0; 9 * 5 * 4]);
        for i in 0..=2 {
            let focal = lens.min_focal + (lens.max_focal - lens.min_focal) * (i as f32 / 2.0);
            for reverse in [false, true] {
                let mut modifier = Modifier::new(Some(lens), lens.crop_factor, 9, 5);
                let active = modifier.initialize(
                    lens,
                    ModifierSettings {
                        format: PixelFormat::F32,
                        focal,
                        aperture: if lens.min_aperture > 0.0 {
                            lens.min_aperture
                        } else {
                            4.0
                        },
                        distance: 0.75 + i as f32 * 3.0,
                        scale: if i == 1 { 0.94 } else { 1.0 },
                        target: LensType::Rectilinear,
                        flags: ModifyFlags::ALL,
                        reverse,
                    },
                );
                self.1 = format!(
                    "{:?}/{:?} focal={focal} reverse={reverse} initialized",
                    lens.maker.default_text(),
                    lens.model.default_text()
                );
                self.word(active.bits());
                let applied = modifier
                    .apply_subpixel_geometry_distortion([0.0, 0.0], 9, 5, &mut coords.0)
                    .unwrap();
                self.word(u32::from(applied));
                if applied {
                    let context = self.1.clone();
                    for (index, value) in coords.0.as_flattened().as_flattened().iter().enumerate()
                    {
                        self.1 = format!("{context} coords[{index}]");
                        self.float(*value);
                    }
                    self.1 = context;
                }

                for (j, value) in pixels.0.iter_mut().enumerate() {
                    *value = ((j % 13) as f32 - 1.0) / 11.0;
                }
                use ComponentRole::*;
                let applied = modifier
                    .apply_color_modification(
                        [0.0, 0.0],
                        9,
                        5,
                        ComponentRoles::new([Red, Green, Blue, Unknown]),
                        9 * 4,
                        PixelsMut::F32(&mut pixels.0),
                    )
                    .unwrap();
                self.word(u32::from(applied));
                if applied {
                    let context = self.1.clone();
                    for (index, value) in pixels.0.iter().enumerate() {
                        self.1 = format!("{context} pixels[{index}]");
                        self.float(*value);
                    }
                }
            }
        }
    }

    fn interpolation(&mut self, lens: &Lens) {
        fn sample(oracle: &mut Oracle, lens: &Lens, focal: f32) {
            let distortion = lens.interpolate_distortion(focal);
            oracle.word(u32::from(distortion.is_some()));
            if let Some(c) = distortion {
                oracle.word(c.model as u32);
                oracle.float(c.focal);
                oracle.floats(c.terms);
            }
            let tca = lens.interpolate_tca(focal);
            oracle.word(u32::from(tca.is_some()));
            if let Some(c) = tca {
                oracle.word(c.model as u32);
                oracle.float(c.focal);
                oracle.floats(c.terms);
            }
            let crop = lens.interpolate_crop(focal);
            oracle.word(u32::from(crop.is_some()));
            if let Some(c) = crop {
                oracle.word(c.mode as u32);
                oracle.float(c.focal);
                oracle.floats(c.bounds);
            }
            let fov = lens.interpolate_fov(focal);
            oracle.word(u32::from(fov.is_some()));
            if let Some(c) = fov {
                oracle.floats([c.focal, c.field_of_view]);
            }
            let real_focal = lens.interpolate_real_focal(focal);
            oracle.word(u32::from(real_focal.is_some()));
            if let Some(c) = real_focal {
                oracle.floats([c.focal, c.real_focal]);
            }
        }
        fn vignette(oracle: &mut Oracle, lens: &Lens, focal: f32, aperture: f32, distance: f32) {
            let result = lens.interpolate_vignetting(focal, aperture, distance);
            oracle.word(u32::from(result.is_some()));
            if let Some(c) = result {
                oracle.word(c.model as u32);
                oracle.floats([c.focal, c.aperture, c.distance]);
                oracle.floats(c.terms);
            }
        }

        for i in -2..=18 {
            let focal = lens.min_focal + (lens.max_focal - lens.min_focal) * (i as f32 / 16.0);
            sample(self, lens, focal);
            for aperture in [1.0, 1.4, 2.8, 4.0, 5.6, 8.0, 22.0] {
                for distance in [0.05, 0.25, 0.5, 1.0, 3.75, 20.0, 1000.0] {
                    vignette(self, lens, focal, aperture, distance);
                }
            }
        }
        for focal in lens
            .distortion
            .iter()
            .map(|c| c.focal)
            .chain(lens.tca.iter().map(|c| c.focal))
            .chain(lens.crop.iter().map(|c| c.focal))
            .chain(lens.fov.iter().map(|c| c.focal))
            .chain(lens.real_focal.iter().map(|c| c.focal))
        {
            sample(self, lens, focal);
        }
        for c in &lens.vignetting {
            vignette(self, lens, c.focal, c.aperture, c.distance);
        }
    }
}

fn search_flags() -> impl Iterator<Item = SearchFlags> {
    (0..4).map(|bits| SearchFlags {
        loose: bits & 1 != 0,
        sort_and_uniquify: bits & 2 != 0,
    })
}

fn index<T>(source: &[T], item: &T) -> usize {
    // All references tested here come from the same database slice.
    (std::ptr::from_ref(item).addr() - source.as_ptr().addr()) / std::mem::size_of::<T>()
}

#[test]
#[ignore = "requires LENSFUN_ORACLE, LENSFUN_DLL_DIR and LENSFUN_DATABASE"]
fn database_matches_shipped_dll() {
    compare_database(PathBuf::from(
        std::env::var_os("LENSFUN_DATABASE").expect("set LENSFUN_DATABASE"),
    ));
}

#[test]
#[ignore = "requires LENSFUN_ORACLE and LENSFUN_DLL_DIR"]
fn generated_calibration_models_match_shipped_dll() {
    compare_database(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("oracle/fixtures"));
}

fn compare_database(database: PathBuf) {
    let env = |name| PathBuf::from(std::env::var_os(name).unwrap_or_else(|| panic!("set {name}")));
    let dll_dir = env("LENSFUN_DLL_DIR");
    let path = std::env::join_paths(
        std::iter::once(dll_dir.clone()).chain(std::env::split_paths(
            &std::env::var_os("PATH").unwrap_or_default(),
        )),
    )
    .unwrap();
    let process = Command::new(env("LENSFUN_ORACLE"))
        .arg(&database)
        .arg(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("oracle/corpus.tsv"))
        .env("PATH", path)
        .output()
        .unwrap();
    let diagnostic = String::from_utf8_lossy(&process.stderr);
    assert!(process.status.success(), "{diagnostic}");
    let reported = diagnostic
        .lines()
        .next()
        .unwrap()
        .strip_prefix("Oracle DLL: ")
        .unwrap();
    assert_eq!(
        std::fs::canonicalize(reported).unwrap(),
        std::fs::canonicalize(dll_dir.join("liblensfun.dll")).unwrap()
    );

    let mut db = Database::default();
    // Exercise directory iteration and check each file independently so that
    // an XML parse failure cannot be hidden by a later successful load.
    for entry in std::fs::read_dir(&database).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|extension| extension == "xml") {
            Database::default()
                .load_file(&path)
                .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        }
    }
    assert!(db.load_directory(&database));
    let mut oracle = Oracle(Cursor::new(process.stdout), String::new());
    oracle.snapshot(&db);
    oracle.searches(&db);
    oracle.descriptions();
    oracle.corpus_searches(&db);
    let interpolation_start = oracle.0.position();
    for lens in db.lenses() {
        oracle.interpolation(lens);
    }
    eprintln!(
        "Compared {} bytes of interpolation results",
        oracle.0.position() - interpolation_start
    );
    let modifier_start = oracle.0.position();
    for lens in db.lenses() {
        oracle.modifier_results(lens);
    }
    eprintln!(
        "Compared {} bytes of initialized modifier results",
        oracle.0.position() - modifier_start
    );
    let saved = Database::save_data(db.mounts(), db.cameras(), db.lenses());
    oracle.string(Some(&saved));
    assert_eq!(oracle.0.position() as usize, oracle.0.get_ref().len());
}
