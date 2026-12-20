// Port of Lensfun database.cpp.
// Copyright (C) 2007 by Andrew Zabolotny
// SPDX-License-Identifier: LGPL-3.0-only

use std::{
    cmp::Ordering,
    fmt, fs, io,
    path::{Path, PathBuf},
};

use roxmltree::{Document, Node, ParsingOptions};

use crate::text::{compare, insert_sorted, midpoint_search, number, Fuzzy};
use crate::*;

#[derive(Debug)]
pub enum LoadError {
    Io(io::Error),
    Xml(roxmltree::Error),
    Schema { line: u32, message: String },
    NoDatabase,
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => error.fmt(f),
            Self::Xml(error) => error.fmt(f),
            Self::Schema { line, message } => write!(f, "line {line}: {message}"),
            Self::NoDatabase => f.write_str("no Lensfun database found"),
        }
    }
}

impl std::error::Error for LoadError {}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SearchFlags {
    pub loose: bool,
    pub sort_and_uniquify: bool,
}

impl SearchFlags {
    pub const fn from_bits(bits: u32) -> Self {
        Self {
            loose: bits & 1 != 0,
            sort_and_uniquify: bits & 2 != 0,
        }
    }

    pub const fn bits(self) -> u32 {
        self.loose as u32 | ((self.sort_and_uniquify as u32) << 1)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Match<'a, T> {
    pub item: &'a T,
    pub score: i32,
}

/// Locations used by Lensfun's default database selection.
/// The installed and system update paths point to version_1 directories.
/// The user data directory also contains updates/version_1.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DatabaseSources {
    pub installed: PathBuf,
    pub system_updates: PathBuf,
    pub user_data: PathBuf,
}

impl DatabaseSources {
    /// Default locations compiled into the MSYS2 UCRT64 Lensfun 0.3.4-8 DLL.
    /// Use explicit sources when embedding a database next to an application.
    #[cfg(windows)]
    pub fn shipped_defaults() -> Self {
        let user_data = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/"))
            .join("lensfun");
        Self {
            installed: PathBuf::from("/ucrt64/share/lensfun/version_1"),
            system_updates: PathBuf::from("/var/lib/lensfun-updates/version_1"),
            user_data,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Database {
    mounts: Vec<Mount>,
    cameras: Vec<Camera>,
    lenses: Vec<Lens>,
}

fn insert_unique<T>(values: &mut Vec<T>, item: T, compare: impl Fn(&T, &T) -> Ordering) {
    match midpoint_search(values, |current| compare(current, &item)) {
        Ok(index) => {
            let mut start = index;
            let mut end = index + 1;
            while start > 0 && compare(&values[start - 1], &item).is_eq() {
                start -= 1;
            }
            while end < values.len() && compare(&values[end], &item).is_eq() {
                end += 1;
            }
            values.splice(start..end, [item]);
        }
        Err(index) => values.insert(index, item),
    }
}

fn timestamp(directory: &Path) -> i32 {
    if fs::read_dir(directory)
        .ok()
        .and_then(|mut entries| entries.next())
        .is_none()
    {
        return -1;
    }
    fs::read_to_string(directory.join("timestamp.txt")).map_or(0, |value| version_number(&value))
}

impl Database {
    pub fn load(&mut self, sources: &DatabaseSources) -> Result<(), LoadError> {
        let user_updates = sources.user_data.join("updates").join("version_1");
        let installed = timestamp(&sources.installed);
        let system = timestamp(&sources.system_updates);
        let user = timestamp(&user_updates);
        let directory = if user > installed.max(system) {
            &user_updates
        } else if installed > system {
            &sources.installed
        } else {
            &sources.system_updates
        };
        let mut loaded = self.load_directory(directory);
        loaded |= self.load_directory(&sources.user_data);
        if loaded {
            Ok(())
        } else {
            Err(LoadError::NoDatabase)
        }
    }

    pub fn save(&self, path: impl AsRef<Path>) -> io::Result<()> {
        Self::save_file(path, &self.mounts, &self.cameras, &self.lenses)
    }

    pub fn save_file(
        path: impl AsRef<Path>,
        mounts: &[Mount],
        cameras: &[Camera],
        lenses: &[Lens],
    ) -> io::Result<()> {
        fs::write(path, Self::save_data(mounts, cameras, lenses))
    }

    pub fn save_data(mounts: &[Mount], cameras: &[Camera], lenses: &[Lens]) -> String {
        crate::save::xml(mounts, cameras, lenses)
    }
    pub fn mounts(&self) -> &[Mount] {
        &self.mounts
    }
    pub fn cameras(&self) -> &[Camera] {
        &self.cameras
    }
    pub fn lenses(&self) -> &[Lens] {
        &self.lenses
    }

    pub fn add_mount(&mut self, mount: Mount) {
        insert_unique(&mut self.mounts, mount, |a, b| {
            compare(a.name.default_text(), b.name.default_text())
        });
    }

    pub fn add_camera(&mut self, camera: Camera) {
        insert_unique(&mut self.cameras, camera, Camera::compare);
    }

    pub fn add_lens(&mut self, lens: Lens) {
        insert_unique(&mut self.lenses, lens, Lens::compare);
    }

    pub fn load_file(&mut self, path: impl AsRef<Path>) -> Result<(), LoadError> {
        let xml = fs::read_to_string(path).map_err(LoadError::Io)?;
        self.load_data(&xml)
    }

    /// Load all XML files in filesystem iteration order, ignoring individual failures.
    pub fn load_directory(&mut self, path: impl AsRef<Path>) -> bool {
        let Ok(entries) = fs::read_dir(path) else {
            return false;
        };
        let mut loaded = false;
        for entry in entries.flatten() {
            if entry.file_name().to_string_lossy().ends_with(".xml") {
                loaded |= self.load_file(entry.path()).is_ok();
            }
        }
        loaded
    }

    pub fn load_data(&mut self, xml: &str) -> Result<(), LoadError> {
        let document = Document::parse_with_options(
            xml,
            ParsingOptions {
                allow_dtd: true,
                ..ParsingOptions::default()
            },
        )
        .map_err(LoadError::Xml)?;
        let root = document.root_element();
        attributes(root, &["version"])?;
        let version = root.attribute("version").map_or(0, version_number);
        if root.tag_name().name() != "lensdatabase" || !(0..=1).contains(&version) {
            return Err(schema(
                root,
                "expected a Lensfun database at schema version 0 or 1",
            ));
        }
        for node in elements(root) {
            attributes(node, &[])?;
            match node.tag_name().name() {
                "mount" => self.add_mount(parse_mount(node)?),
                "camera" => self.add_camera(parse_camera(node)?),
                "lens" => self.add_lens(parse_lens(node)?),
                _ => return Err(schema(node, "expected a mount, camera, or lens")),
            }
        }
        Ok(())
    }

    pub fn find_mount(&self, name: &str) -> Option<&Mount> {
        midpoint_search(&self.mounts, |mount| {
            compare(mount.name.default_text(), Some(name))
        })
        .ok()
        .map(|index| &self.mounts[index])
    }

    pub fn mount_name<'a>(&'a self, name: &'a str, language: &str) -> &'a str {
        self.find_mount(name)
            .and_then(|mount| mount.name.get(language))
            .unwrap_or(name)
    }

    pub fn compatible_mounts<'a>(&'a self, mounts: &[String]) -> Vec<&'a str> {
        let mut compatible = Vec::new();
        for mount in mounts.iter().filter_map(|mount| self.find_mount(mount)) {
            for name in &mount.compatible {
                if mounts
                    .iter()
                    .any(|mount| compare(Some(mount), Some(name)).is_eq())
                {
                    continue;
                }
                let result = midpoint_search(&compatible, |mount: &&str| {
                    compare(Some(*mount), Some(name))
                });
                if let Err(index) = result {
                    compatible.insert(index, name.as_str());
                }
            }
        }
        compatible
    }

    pub fn find_cameras(&self, maker: Option<&str>, model: Option<&str>) -> &[Camera] {
        let maker = maker.filter(|s| !s.is_empty());
        let model = model.filter(|s| !s.is_empty());
        let compare_camera = |camera: &Camera| {
            let field = |a: Option<&str>, b: Option<&str>| {
                if a.is_some() && b.is_some() {
                    compare(a, b)
                } else {
                    Ordering::Equal
                }
            };
            field(camera.maker.default_text(), maker)
                .then_with(|| field(camera.model.default_text(), model))
        };
        let Ok(index) = midpoint_search(&self.cameras, compare_camera) else {
            return &[];
        };
        let mut start = index;
        let mut end = index + 1;
        while start > 0 && compare_camera(&self.cameras[start - 1]).is_eq() {
            start -= 1;
        }
        while end < self.cameras.len() && compare_camera(&self.cameras[end]).is_eq() {
            end += 1;
        }
        &self.cameras[start..end]
    }

    pub fn find_cameras_ext(
        &self,
        maker: Option<&str>,
        model: Option<&str>,
        flags: SearchFlags,
    ) -> Vec<Match<'_, Camera>> {
        let maker = maker.filter(|s| !s.is_empty());
        let model = model.filter(|s| !s.is_empty());
        let maker_fuzzy = Fuzzy::new(maker, !flags.loose);
        let model_fuzzy = Fuzzy::new(model, !flags.loose);
        let mut matches = Vec::new();
        for camera in &self.cameras {
            let maker_score = maker_fuzzy.score(&camera.maker);
            let model_score = model_fuzzy.score(&camera.model);
            if (maker.is_none() || maker_score > 0) && (model.is_none() || model_score > 0) {
                insert_sorted(
                    &mut matches,
                    Match {
                        item: camera,
                        score: maker_score + model_score,
                    },
                    |a, b| b.score.cmp(&a.score),
                );
            }
        }
        matches
    }

    pub fn find_lenses_for_camera(
        &self,
        camera: Option<&Camera>,
        maker: Option<&str>,
        model: Option<&str>,
        flags: SearchFlags,
    ) -> Vec<Match<'_, Lens>> {
        let mut pattern = Lens::default();
        if let Some(maker) = maker.filter(|s| !s.is_empty()) {
            pattern.maker.set(maker, None);
        }
        if let Some(model) = model.filter(|s| !s.is_empty()) {
            pattern.model.set(model, None);
        }
        if let Some(camera) = camera {
            pattern.mounts.extend(camera.mount.iter().cloned());
            pattern.crop_factor = camera.crop_factor;
        }
        pattern.guess_parameters();
        self.find_lenses(&pattern, flags)
    }

    pub fn find_lenses(&self, pattern: &Lens, flags: SearchFlags) -> Vec<Match<'_, Lens>> {
        let compatible = self.compatible_mounts(&pattern.mounts);
        let model = Fuzzy::new(pattern.model.default_text(), !flags.loose);
        let mut matches: Vec<Match<'_, Lens>> = Vec::new();
        for lens in &self.lenses {
            let score = pattern.score(lens, &model, &compatible);
            if score <= 0 {
                continue;
            }
            let entry = Match { item: lens, score };
            if flags.sort_and_uniquify {
                if let Some(existing) = matches
                    .iter_mut()
                    .find(|entry| entry.item.compare_names(lens).is_eq())
                {
                    if existing.score < score {
                        *existing = entry;
                    }
                } else {
                    insert_sorted(&mut matches, entry, |a, b| a.item.compare_details(b.item));
                }
            } else {
                insert_sorted(&mut matches, entry, |a, b| b.score.cmp(&a.score));
            }
        }
        matches
    }
}

fn schema(node: Node<'_, '_>, message: impl fmt::Display) -> LoadError {
    LoadError::Schema {
        line: node.document().text_pos_at(node.range().start).row,
        message: format!("<{}>: {message}", node.tag_name().name()),
    }
}

fn elements<'a, 'input>(node: Node<'a, 'input>) -> impl Iterator<Item = Node<'a, 'input>> {
    node.children().filter(Node::is_element)
}

fn attributes(node: Node<'_, '_>, allowed: &[&str]) -> Result<(), LoadError> {
    if node.tag_name().namespace().is_some() || node.namespaces().len() != 0 {
        return Err(schema(node, "namespaces are outside the database schema"));
    }
    for attribute in node.attributes() {
        if attribute.namespace().is_some() || !allowed.contains(&attribute.name()) {
            return Err(schema(
                node,
                format_args!("unknown attribute {}", attribute.name()),
            ));
        }
    }
    Ok(())
}

fn version_number(value: &str) -> i32 {
    let value = value.trim_start_matches(|c: char| c.is_ascii_whitespace());
    let (negative, digits) = match value.as_bytes().first() {
        Some(b'-') => (true, &value[1..]),
        Some(b'+') => (false, &value[1..]),
        _ => (false, value),
    };
    let mut version = 0i32;
    for byte in digits.bytes().take_while(u8::is_ascii_digit) {
        version = version
            .wrapping_mul(10)
            .wrapping_add(i32::from(byte - b'0'));
    }
    if negative {
        version.wrapping_neg()
    } else {
        version
    }
}

fn content<'a>(node: Node<'a, '_>) -> Result<Option<&'a str>, LoadError> {
    if elements(node).next().is_some() {
        return Err(schema(node, "unexpected child element"));
    }
    Ok(node
        .text()
        .map(|text| text.trim_start_matches([' ', '\t', '\n', '\r']))
        .filter(|text| !text.is_empty()))
}

fn localized(node: Node<'_, '_>, target: &mut LocalizedString) -> Result<(), LoadError> {
    attributes(node, &["lang"])?;
    if let Some(text) = content(node)? {
        target.set(text, node.attribute("lang"));
    }
    Ok(())
}

fn plain<'a>(node: Node<'a, '_>) -> Result<Option<&'a str>, LoadError> {
    attributes(node, &[])?;
    content(node)
}

fn parse_mount(node: Node<'_, '_>) -> Result<Mount, LoadError> {
    let mut mount = Mount::default();
    for child in elements(node) {
        match child.tag_name().name() {
            "name" => localized(child, &mut mount.name)?,
            "compat" => mount.compatible.extend(plain(child)?.map(str::to_owned)),
            _ => return Err(schema(child, "unexpected mount field")),
        }
    }
    if !mount.check() {
        return Err(schema(node, "invalid mount"));
    }
    Ok(mount)
}

fn parse_camera(node: Node<'_, '_>) -> Result<Camera, LoadError> {
    let mut camera = Camera::default();
    for child in elements(node) {
        match child.tag_name().name() {
            "maker" => localized(child, &mut camera.maker)?,
            "model" => localized(child, &mut camera.model)?,
            "variant" => localized(child, &mut camera.variant)?,
            "mount" => {
                if let Some(text) = plain(child)? {
                    camera.mount = Some(text.to_owned());
                }
            }
            "cropfactor" => {
                if let Some(text) = plain(child)? {
                    camera.crop_factor = number(text) as f32;
                }
            }
            _ => return Err(schema(child, "unexpected camera field")),
        }
    }
    if !camera.check() {
        return Err(schema(node, "invalid camera"));
    }
    Ok(camera)
}

fn parse_range(node: Node<'_, '_>, min: &mut f32, max: &mut f32) -> Result<(), LoadError> {
    attributes(node, &["min", "max", "value"])?;
    content(node)?;
    for attr in node.attributes() {
        let value = number(attr.value()) as f32;
        match attr.name() {
            "min" => *min = value,
            "max" => *max = value,
            "value" => {
                *min = value;
                *max = value;
            }
            _ => unreachable!(),
        }
    }
    Ok(())
}

fn parse_lens(node: Node<'_, '_>) -> Result<Lens, LoadError> {
    let mut lens = Lens {
        lens_type: LensType::Rectilinear,
        aspect_ratio: 1.5,
        ..Lens::default()
    };
    for child in elements(node) {
        match child.tag_name().name() {
            "maker" => localized(child, &mut lens.maker)?,
            "model" => localized(child, &mut lens.model)?,
            "mount" => lens.mounts.extend(plain(child)?.map(str::to_owned)),
            "cropfactor" => {
                if let Some(text) = plain(child)? {
                    lens.crop_factor = number(text) as f32;
                }
            }
            "aspect-ratio" => {
                if let Some(text) = plain(child)? {
                    lens.aspect_ratio = if let Some((width, height)) = text.split_once(':') {
                        (number(width) / number(height)) as f32
                    } else {
                        number(text) as f32
                    };
                }
            }
            "center" => {
                attributes(child, &["x", "y"])?;
                content(child)?;
                if let Some(value) = child.attribute("x") {
                    lens.center_x = number(value) as f32;
                }
                if let Some(value) = child.attribute("y") {
                    lens.center_y = number(value) as f32;
                }
            }
            "type" => {
                if let Some(text) = plain(child)? {
                    lens.lens_type = [
                        ("rectilinear", LensType::Rectilinear),
                        ("fisheye", LensType::Fisheye),
                        ("panoramic", LensType::Panoramic),
                        ("equirectangular", LensType::Equirectangular),
                        ("orthographic", LensType::Orthographic),
                        ("stereographic", LensType::Stereographic),
                        ("equisolid", LensType::Equisolid),
                        ("fisheye_thoby", LensType::Thoby),
                    ]
                    .into_iter()
                    .find(|(name, _)| compare(Some(text), Some(name)).is_eq())
                    .map(|(_, ty)| ty)
                    .ok_or_else(|| schema(child, "invalid lens type"))?;
                }
            }
            "focal" => parse_range(child, &mut lens.min_focal, &mut lens.max_focal)?,
            "aperture" => parse_range(child, &mut lens.min_aperture, &mut lens.max_aperture)?,
            "calibration" => {
                attributes(child, &[])?;
                for entry in elements(child) {
                    parse_calibration(entry, &mut lens)?;
                }
            }
            _ => return Err(schema(child, "unexpected lens field")),
        }
    }
    if !lens.check() {
        return Err(schema(node, "invalid lens"));
    }
    Ok(lens)
}

fn parse_calibration(node: Node<'_, '_>, lens: &mut Lens) -> Result<(), LoadError> {
    content(node)?;
    let float = |name| {
        node.attribute(name)
            .map_or(0.0, |value| number(value) as f32)
    };
    let focal = float("focal");
    match node.tag_name().name() {
        "distortion" => {
            attributes(node, &["model", "focal", "a", "k1", "b", "k2", "c"])?;
            let model = match node.attribute("model").unwrap_or("none") {
                "none" => DistortionModel::None,
                "poly3" => DistortionModel::Poly3,
                "poly5" => DistortionModel::Poly5,
                "ptlens" => DistortionModel::PtLens,
                _ => return Err(schema(node, "invalid distortion model")),
            };
            let mut terms = [0.0; 3];
            for attr in node.attributes() {
                match attr.name() {
                    "a" | "k1" => terms[0] = number(attr.value()) as f32,
                    "b" | "k2" => terms[1] = number(attr.value()) as f32,
                    "c" => terms[2] = number(attr.value()) as f32,
                    _ => {}
                }
            }
            lens.add_distortion(DistortionCalibration {
                model,
                focal,
                terms,
            });
        }
        "tca" => {
            attributes(
                node,
                &[
                    "model", "focal", "kr", "vr", "kb", "vb", "cr", "cb", "br", "bb",
                ],
            )?;
            let model = match node.attribute("model").unwrap_or("none") {
                "none" => TcaModel::None,
                "linear" => TcaModel::Linear,
                "poly3" => TcaModel::Poly3,
                _ => return Err(schema(node, "invalid TCA model")),
            };
            let mut terms = TcaCalibration::default().terms;
            for attr in node.attributes() {
                let index = match attr.name() {
                    "kr" | "vr" => 0,
                    "kb" | "vb" => 1,
                    "cr" => 2,
                    "cb" => 3,
                    "br" => 4,
                    "bb" => 5,
                    _ => continue,
                };
                terms[index] = number(attr.value()) as f32;
            }
            lens.add_tca(TcaCalibration {
                model,
                focal,
                terms,
            });
        }
        "vignetting" => {
            attributes(
                node,
                &["model", "focal", "aperture", "distance", "k1", "k2", "k3"],
            )?;
            let model = match node.attribute("model").unwrap_or("none") {
                "none" => VignettingModel::None,
                "pa" => VignettingModel::Pa,
                _ => return Err(schema(node, "invalid vignetting model")),
            };
            lens.add_vignetting(VignettingCalibration {
                model,
                focal,
                aperture: float("aperture"),
                distance: float("distance"),
                terms: [float("k1"), float("k2"), float("k3")],
            });
        }
        "crop" => {
            attributes(node, &["mode", "focal", "left", "right", "top", "bottom"])?;
            let mode = match node.attribute("mode").unwrap_or("no_crop") {
                "no_crop" => CropMode::None,
                "crop_rectangle" => CropMode::Rectangle,
                "crop_circle" => CropMode::Circle,
                _ => return Err(schema(node, "invalid crop mode")),
            };
            lens.add_crop(CropCalibration {
                mode,
                focal,
                bounds: [float("left"), float("right"), float("top"), float("bottom")],
            });
        }
        "field_of_view" => {
            attributes(node, &["focal", "fov"])?;
            lens.add_fov(FovCalibration {
                focal,
                field_of_view: float("fov"),
            });
        }
        "real-focal-length" => {
            attributes(node, &["focal", "real-focal"])?;
            lens.add_real_focal(RealFocalCalibration {
                focal,
                real_focal: float("real-focal"),
            });
        }
        _ => return Err(schema(node, "unknown calibration")),
    }
    Ok(())
}
