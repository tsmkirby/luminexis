// SPDX-License-Identifier: LGPL-2.1-or-later
// Derived from RawSpeed metadata/{BlackArea,Camera,CameraMetaData,CameraSensorInfo,ColorFilterArray}.
// Copyright (C) 2009-2014 Klaus Post
// Copyright (C) 2017-2025 Roman Lebedev

use std::collections::btree_map::Entry;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, OnceLock};

use roxmltree::{Document, Node, ParsingOptions};

use crate::adt::{Point, Rational, Rectangle};
use crate::{Error, ErrorKind, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum CfaColor {
    Red = 0,
    Green = 1,
    Blue = 2,
    Cyan = 3,
    Magenta = 4,
    Yellow = 5,
    White = 6,
    FujiGreen = 7,
    Unknown = 255,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ColorFilterArray {
    size: Point,
    colors: Vec<CfaColor>,
}

impl ColorFilterArray {
    pub fn with_colors(size: Point, colors: &[CfaColor]) -> Result<Self> {
        let mut cfa = Self::default();
        cfa.set_size(size)?;
        if cfa.colors.len() != colors.len() {
            return Err(cfa_error("Wrong CFA color count"));
        }
        cfa.colors.copy_from_slice(colors);
        Ok(cfa)
    }

    pub fn size(&self) -> Point {
        self.size
    }

    pub fn colors(&self) -> &[CfaColor] {
        &self.colors
    }

    pub fn set_size(&mut self, size: Point) -> Result<()> {
        if size == Point::default() {
            return Ok(());
        }
        if !size.has_positive_area() || size.area() > 36 {
            return Err(cfa_error("Invalid CFA dimensions"));
        }
        self.size = size;
        self.colors = vec![CfaColor::Unknown; size.area() as usize];
        Ok(())
    }

    pub fn set_color(&mut self, point: Point, color: CfaColor) -> Result<()> {
        if !Rectangle::new(Point::default(), self.size).contains(point) {
            return Err(cfa_error("position out of CFA pattern"));
        }
        self.colors[(point.y * self.size.x + point.x) as usize] = color;
        Ok(())
    }

    pub fn color_at(&self, x: i32, y: i32) -> Result<CfaColor> {
        if self.colors.is_empty() {
            return Err(cfa_error("No CFA size set"));
        }
        let index = y.rem_euclid(self.size.y) * self.size.x + x.rem_euclid(self.size.x);
        Ok(self.colors[index as usize])
    }

    pub fn shift(&mut self, offset: Point) -> Result<()> {
        if self.colors.is_empty() {
            return Err(cfa_error("No CFA size set (or set to zero)"));
        }
        let x_offset = offset.x.rem_euclid(self.size.x);
        let y_offset = offset.y.rem_euclid(self.size.y);
        for row in self.colors.chunks_exact_mut(self.size.x as usize) {
            row.rotate_left(x_offset as usize);
        }
        self.colors.rotate_left((y_offset * self.size.x) as usize);
        Ok(())
    }

    pub fn dcraw_filter(&self) -> Result<u32> {
        if self.size == Point::new(6, 6) {
            return Ok(9);
        }
        if self.colors.is_empty()
            || self.size.x > 2
            || self.size.y > 8
            || !(self.size.y as u32).is_power_of_two()
        {
            return Ok(1);
        }
        let mut filter = 0;
        for y in 0..8 {
            for x in 0..2 {
                let code = match self.color_at(x, y)? {
                    CfaColor::FujiGreen | CfaColor::Red => 0,
                    CfaColor::Magenta | CfaColor::Green => 1,
                    CfaColor::Cyan | CfaColor::Blue => 2,
                    CfaColor::Yellow | CfaColor::White => 3,
                    CfaColor::Unknown => return Err(Error::new(ErrorKind::OutOfRange, "UNKNOWN")),
                };
                filter |= code << (4 * y + 2 * x);
            }
        }
        Ok(filter)
    }

    pub fn shift_dcraw_filter(mut filter: u32, offset: Point) -> u32 {
        if offset.x & 1 != 0 {
            filter = ((filter & 0x33333333) << 2) | ((filter & 0xcccccccc) >> 2);
        }
        filter.rotate_right(4 * offset.y.rem_euclid(8) as u32)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlackArea {
    pub offset: u32,
    pub size: u32,
    pub vertical: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SupportStatus {
    SupportedNoSamples,
    Supported,
    Unknown,
    UnknownCamera,
    UnknownNoSamples,
    Unsupported,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SensorInfo {
    pub black: i32,
    pub white: i32,
    pub min_iso: i32,
    pub max_iso: i32,
    pub black_colors: Vec<i32>,
}

impl SensorInfo {
    pub fn contains_iso(&self, iso: i32) -> bool {
        iso >= self.min_iso && (iso <= self.max_iso || self.max_iso == 0)
    }
    pub fn is_default(&self) -> bool {
        self.min_iso == 0 && self.max_iso == 0
    }
}

#[derive(Debug, Clone, Default)]
pub struct Hints(BTreeMap<String, String>);

impl Hints {
    pub fn add(&mut self, name: String, value: String) {
        self.0.entry(name).or_insert(value);
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.0.get(key).map(String::as_str)
    }

    pub fn bool(&self, key: &str, default: bool) -> bool {
        self.get(key).map_or(default, |value| value == "true")
    }

    pub fn int(&self, key: &str, default: i32) -> i32 {
        self.get(key).and_then(decimal_prefix).unwrap_or(default)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.0
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_str()))
    }
}

#[derive(Debug, Clone)]
pub struct Camera {
    pub make: String,
    pub model: String,
    pub mode: String,
    pub canonical_make: String,
    pub canonical_model: String,
    pub canonical_alias: String,
    pub canonical_id: String,
    pub aliases: Vec<(String, String)>,
    pub cfa: ColorFilterArray,
    pub support: SupportStatus,
    pub crop: Option<Rectangle>,
    pub black_areas: Vec<BlackArea>,
    pub sensors: Vec<SensorInfo>,
    pub decoder_version: i32,
    pub hints: Hints,
    pub color_matrix: Vec<Rational<i32>>,
}

impl Camera {
    fn parse(node: Node<'_, '_>) -> Result<Self> {
        let make = required(node, "make")?;
        if make.is_empty() {
            return Err(metadata_error("\"make\" attribute not found."));
        }
        let model = required(node, "model")?;
        let support = match node.attribute("supported").unwrap_or("yes") {
            "yes" => SupportStatus::Supported,
            "no" => SupportStatus::Unsupported,
            "no-samples" => SupportStatus::SupportedNoSamples,
            "unknown" => SupportStatus::Unknown,
            "unknown-no-samples" => SupportStatus::UnknownNoSamples,
            _ => return Err(metadata_error("Attribute 'supported' has unknown value.")),
        };
        let mut camera = Self {
            make: make.to_owned(),
            model: model.to_owned(),
            mode: node.attribute("mode").unwrap_or_default().to_owned(),
            canonical_make: make.to_owned(),
            canonical_model: model.to_owned(),
            canonical_alias: model.to_owned(),
            canonical_id: format!("{make} {model}"),
            aliases: Vec::new(),
            cfa: ColorFilterArray::default(),
            support,
            crop: None,
            black_areas: Vec::new(),
            sensors: Vec::new(),
            decoder_version: attr_int(node, "decoder_version", 0),
            hints: Hints::default(),
            color_matrix: Vec::new(),
        };
        for child in node.children().filter(Node::is_element) {
            match child.tag_name().name() {
                "CFA" | "CFA2" => camera.parse_cfa(child)?,
                "Crop" => {
                    let origin = Point::new(attr_int(child, "x", 0), attr_int(child, "y", 0));
                    if origin.x < 0 || origin.y < 0 {
                        return Err(metadata_error("Negative crop position"));
                    }
                    let dim = Point::new(attr_int(child, "width", 0), attr_int(child, "height", 0));
                    camera.crop = ["width", "height", "x", "y"]
                        .into_iter()
                        .any(|key| child.has_attribute(key))
                        .then_some(Rectangle::new(origin, dim));
                }
                "BlackAreas" => camera.parse_black_areas(child)?,
                "Aliases" => {
                    for alias in child.children().filter(|n| n.has_tag_name("Alias")) {
                        let name = value(alias);
                        let canonical = alias.attribute("id").unwrap_or(name);
                        camera.aliases.push((name.to_owned(), canonical.to_owned()));
                    }
                }
                "Hints" => {
                    for hint in child.children().filter(|n| n.has_tag_name("Hint")) {
                        let name = required(hint, "name")?;
                        if name.is_empty() {
                            return Err(metadata_error("Could not find name for hint"));
                        }
                        camera.hints.add(
                            name.to_owned(),
                            hint.attribute("value").unwrap_or_default().to_owned(),
                        );
                    }
                }
                "ID" => {
                    let make = required(child, "make")?;
                    let model = required(child, "model")?;
                    if make.is_empty() || model.is_empty() {
                        return Err(metadata_error("Empty canonical make or model"));
                    }
                    camera.canonical_make = make.to_owned();
                    camera.canonical_model = model.to_owned();
                    camera.canonical_alias = model.to_owned();
                    camera.canonical_id = value(child).to_owned();
                }
                "Sensor" => camera.parse_sensor(child)?,
                "ColorMatrices" => camera.parse_matrices(child)?,
                _ => {}
            }
        }
        Ok(camera)
    }

    fn parse_cfa(&mut self, node: Node<'_, '_>) -> Result<()> {
        self.cfa.set_size(Point::new(
            attr_int(node, "width", 0),
            attr_int(node, "height", 0),
        ))?;
        for child in node.children().filter(Node::is_element) {
            let y = attr_int(child, "y", -1);
            if child.has_tag_name("ColorRow") {
                let row = value(child).as_bytes();
                if row.len() != self.cfa.size().x as usize || y < 0 || y >= self.cfa.size().y {
                    return Err(metadata_error("Invalid CFA row"));
                }
                for (x, byte) in row.iter().enumerate() {
                    let color = match byte.to_ascii_lowercase() {
                        b'r' => CfaColor::Red,
                        b'g' => CfaColor::Green,
                        b'b' => CfaColor::Blue,
                        b'c' => CfaColor::Cyan,
                        b'm' => CfaColor::Magenta,
                        b'y' => CfaColor::Yellow,
                        b'f' => CfaColor::FujiGreen,
                        _ => return Err(metadata_error("Invalid color in CFA row")),
                    };
                    self.cfa.set_color(Point::new(x as i32, y), color)?;
                }
            } else if child.has_tag_name("Color") {
                let x = attr_int(child, "x", -1);
                if !Rectangle::new(Point::default(), self.cfa.size()).contains(Point::new(x, y)) {
                    return Err(metadata_error("Invalid CFA coordinate"));
                }
                let color = match value(child) {
                    "RED" => CfaColor::Red,
                    "GREEN" => CfaColor::Green,
                    "BLUE" => CfaColor::Blue,
                    "CYAN" => CfaColor::Cyan,
                    "MAGENTA" => CfaColor::Magenta,
                    "YELLOW" => CfaColor::Yellow,
                    "FUJI_GREEN" => CfaColor::FujiGreen,
                    _ => return Err(metadata_error("Invalid color in CFA pattern")),
                };
                self.cfa.set_color(Point::new(x, y), color)?;
            }
        }
        Ok(())
    }

    fn parse_black_areas(&mut self, node: Node<'_, '_>) -> Result<()> {
        for area in node.children().filter(Node::is_element) {
            let (offset, size, vertical) = match area.tag_name().name() {
                "Vertical" => ("x", "width", true),
                "Horizontal" => ("y", "height", false),
                _ => continue,
            };
            let offset = attr_int(area, offset, -1);
            let size = attr_int(area, size, -1);
            if offset < 0 || size < 0 {
                return Err(metadata_error("Invalid black area"));
            }
            self.black_areas.push(BlackArea {
                offset: offset as u32,
                size: size as u32,
                vertical,
            });
        }
        Ok(())
    }

    fn parse_sensor(&mut self, node: Node<'_, '_>) -> Result<()> {
        let sensor = SensorInfo {
            black: attr_int(node, "black", -1),
            white: attr_int(node, "white", 65536),
            min_iso: attr_int(node, "iso_min", 0),
            max_iso: attr_int(node, "iso_max", 0),
            black_colors: int_list(node.attribute("black_colors").unwrap_or_default())?,
        };
        let iso_list = int_list(node.attribute("iso_list").unwrap_or_default())?;
        if iso_list.is_empty() {
            self.sensors.push(sensor);
        } else {
            self.sensors
                .extend(iso_list.into_iter().map(|iso| SensorInfo {
                    min_iso: iso,
                    max_iso: iso,
                    ..sensor.clone()
                }));
        }
        Ok(())
    }

    fn parse_matrices(&mut self, node: Node<'_, '_>) -> Result<()> {
        for matrix in node.children().filter(|n| n.has_tag_name("ColorMatrix")) {
            let raw = attr_int(matrix, "planes", -1);
            let planes = usize::try_from(raw)
                .map_err(|_| metadata_error("Color matrix has unknown number of planes"))?;
            let len = planes
                .checked_mul(3)
                .ok_or_else(|| metadata_error("Color matrix size overflow"))?;
            self.color_matrix
                .try_reserve(len.saturating_sub(self.color_matrix.len()))
                .map_err(|_| metadata_error("Color matrix allocation failed"))?;
            self.color_matrix.resize(len, Rational::new(0, 0));
            for row in matrix
                .children()
                .filter(|n| n.has_tag_name("ColorMatrixRow"))
            {
                let plane = attr_int(row, "plane", -1) as usize;
                if plane >= planes {
                    return Err(metadata_error("Color matrix row is for unknown plane"));
                }
                let cols = int_list(value(row))?;
                if cols.len() != 3 {
                    return Err(metadata_error(
                        "Color matrix row has incorrect number of columns",
                    ));
                }
                for (entry, number) in self.color_matrix[3 * plane..3 * plane + 3]
                    .iter_mut()
                    .zip(cols)
                {
                    *entry = Rational::new(number, 10_000);
                }
            }
        }
        Ok(())
    }

    pub fn sensor_info(&self, iso: i32) -> Option<&SensorInfo> {
        if self.sensors.len() == 1 {
            return self.sensors.first();
        }
        let mut candidates = self
            .sensors
            .iter()
            .filter(|sensor| sensor.contains_iso(iso));
        let first = candidates.next()?;
        if !first.is_default() {
            return Some(first);
        }
        candidates
            .find(|sensor| !sensor.is_default())
            .or(Some(first))
    }
}

type CameraId = (String, String, String);

#[derive(Debug, Default)]
pub struct CameraMetadata {
    data: Arc<CameraDatabase>,
}

#[derive(Debug, Default, Clone)]
struct CameraDatabase {
    cameras: BTreeMap<CameraId, Camera>,
    chdk: BTreeMap<u32, CameraId>,
}

impl CameraMetadata {
    /// Share the bundled database, parsed on first use. Disabling cameras is
    /// local to the returned handle.
    pub fn bundled() -> Result<Self> {
        static DATABASE: OnceLock<Result<CameraMetadata>> = OnceLock::new();
        match DATABASE.get_or_init(|| Self::from_xml(include_str!("../data/cameras.xml"))) {
            Ok(db) => Ok(Self {
                data: Arc::clone(&db.data),
            }),
            Err(error) => Err(error.clone()),
        }
    }

    pub fn load(path: impl AsRef<Path>) -> Result<Self> {
        let contents =
            std::fs::read_to_string(path).map_err(|error| metadata_error(error.to_string()))?;
        Self::from_xml(&contents)
    }

    pub fn from_xml(contents: &str) -> Result<Self> {
        let options = ParsingOptions {
            allow_dtd: true,
            ..ParsingOptions::default()
        };
        let doc = Document::parse_with_options(contents, options)
            .map_err(|error| metadata_error(error.to_string()))?;
        let root = doc.root_element();
        let mut data = CameraDatabase::default();
        if !root.has_tag_name("Cameras") {
            return Ok(Self::default());
        }
        for node in root.children().filter(|node| node.has_tag_name("Camera")) {
            data.add_camera(Camera::parse(node)?)?;
        }
        Ok(Self {
            data: Arc::new(data),
        })
    }

    pub fn camera(&self, make: &str, model: &str, mode: &str) -> Option<&Camera> {
        self.data.cameras.get(&camera_id(make, model, mode))
    }

    pub fn camera_any_mode(&self, make: &str, model: &str) -> Option<&Camera> {
        let id = camera_id(make, model, "");
        self.data
            .cameras
            .range(id.clone()..)
            .next()
            .filter(|(key, _)| key.0 == id.0 && key.1 == id.1)
            .map(|(_, camera)| camera)
    }

    pub fn chdk_camera(&self, size: u32) -> Option<&Camera> {
        self.data
            .chdk
            .get(&size)
            .and_then(|id| self.data.cameras.get(id))
    }

    pub fn cameras(&self) -> impl Iterator<Item = &Camera> {
        self.data.cameras.values()
    }

    pub fn disable_make(&mut self, make: &str) {
        for camera in Arc::make_mut(&mut self.data)
            .cameras
            .values_mut()
            .filter(|camera| camera.make == make)
        {
            camera.support = SupportStatus::Unsupported;
        }
    }

    pub fn disable_camera(&mut self, make: &str, model: &str) {
        for camera in Arc::make_mut(&mut self.data)
            .cameras
            .values_mut()
            .filter(|camera| camera.make == make && camera.model == model)
        {
            camera.support = SupportStatus::Unsupported;
        }
    }
}

impl CameraDatabase {
    fn add_camera(&mut self, mut camera: Camera) -> Result<()> {
        let aliases = std::mem::take(&mut camera.aliases);
        let Some(camera) = Self::insert(&mut self.cameras, &mut self.chdk, camera)? else {
            return Ok(());
        };
        // Insert the base model first so duplicate keys keep their original meaning.
        let entries: Vec<_> = aliases
            .iter()
            .map(|(alias, canonical)| {
                let mut entry = camera.clone();
                entry.model.clone_from(alias);
                entry.canonical_alias.clone_from(canonical);
                entry
            })
            .collect();
        camera.aliases = aliases;
        for entry in entries {
            Self::insert(&mut self.cameras, &mut self.chdk, entry)?;
        }
        Ok(())
    }

    fn insert<'a>(
        cameras: &'a mut BTreeMap<CameraId, Camera>,
        chdk: &mut BTreeMap<u32, CameraId>,
        camera: Camera,
    ) -> Result<Option<&'a mut Camera>> {
        let id = camera_id(&camera.make, &camera.model, &camera.mode);
        let Entry::Vacant(entry) = cameras.entry(id) else {
            return Ok(None);
        };
        if camera.mode.contains("chdk") {
            if let Some(size) = camera.hints.get("filesize").filter(|value| !value.is_empty()) {
                let size =
                    decimal_prefix(size).ok_or_else(|| metadata_error("Invalid CHDK filesize"))?;
                chdk.insert(size as u32, entry.key().clone());
            }
        }
        Ok(Some(entry.insert(camera)))
    }
}

fn camera_id(make: &str, model: &str, mode: &str) -> CameraId {
    (
        make.trim_matches([' ', '\t']).to_owned(),
        model.trim_matches([' ', '\t']).to_owned(),
        mode.trim_matches([' ', '\t']).to_owned(),
    )
}

fn value<'a>(node: Node<'a, '_>) -> &'a str {
    node.children()
        .filter(Node::is_text)
        .filter_map(|text| text.text())
        .find(|text| !text.trim().is_empty())
        .unwrap_or_default()
}

fn required<'a>(node: Node<'a, '_>, key: &str) -> Result<&'a str> {
    node.attribute(key)
        .ok_or_else(|| metadata_error(format!("\"{key}\" attribute not found.")))
}

fn decimal_prefix(text: &str) -> Option<i32> {
    let text = text.trim_start_matches(|ch: char| ch.is_ascii_whitespace());
    let start = usize::from(text.starts_with(['+', '-']));
    let len = start
        + text
            .as_bytes()
            .get(start..)?
            .iter()
            .take_while(|b| b.is_ascii_digit())
            .count();
    text[..len].parse().ok()
}

fn attr_int(node: Node<'_, '_>, key: &str, default: i32) -> i32 {
    node.attribute(key)
        .and_then(decimal_prefix)
        .unwrap_or(default)
}

fn int_list(value: &str) -> Result<Vec<i32>> {
    value
        .split(' ')
        .filter(|word| !word.is_empty())
        .map(|word| {
            decimal_prefix(word).ok_or_else(|| metadata_error(format!("Invalid integer: {word}")))
        })
        .collect()
}

fn metadata_error(message: impl Into<String>) -> Error {
    Error::new(ErrorKind::CameraMetadata, message)
}
fn cfa_error(message: &'static str) -> Error {
    Error::new(ErrorKind::RawDecoder, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_handles_share_data_until_a_camera_is_disabled() {
        let mut first = CameraMetadata::bundled().unwrap();
        let second = CameraMetadata::bundled().unwrap();
        assert!(Arc::ptr_eq(&first.data, &second.data));
        first.disable_make("Canon");
        let supported_canon = |camera: &Camera| {
            camera.make == "Canon" && camera.support == SupportStatus::Supported
        };
        assert!(second.cameras().any(supported_canon));
        assert!(!first.cameras().any(supported_canon));
    }

    #[test]
    fn shipped_camera_xml_loads_and_preserves_bayer_and_xtrans() {
        let db = CameraMetadata::bundled().unwrap();
        assert!(db.cameras().count() > 1000);
        let canon = db.camera("Canon", "Canon EOS 6D", "").unwrap();
        assert_eq!(canon.cfa.size(), Point::new(2, 2));
        assert_eq!(canon.cfa.dcraw_filter().unwrap(), 0x94949494);
        assert_eq!(canon.color_matrix.len(), 9);
        let fuji = db.camera_any_mode("FUJIFILM", "X-T5").unwrap();
        assert_eq!(fuji.cfa.dcraw_filter().unwrap(), 9);
    }

    #[test]
    fn aliases_modes_chdk_and_sensor_selection() {
        let xml = r#"<Cameras><Camera make="M" model="" mode="chdk" supported="no-samples">
            <ID make="Make" model="Model">Canonical ID</ID>
            <Sensor black="100" white="4095"/><Sensor iso_list="100 200" black="21" black_colors="4 5 6 7"/>
            <Aliases><Alias id="Alias ID">Alias</Alias></Aliases>
            <Hints><Hint name="filesize" value="123"/><Hint name="filesize" value="999"/></Hints>
            <BlackAreas><Horizontal y="4" height="5"/><Vertical x="1" width="2"/></BlackAreas>
            </Camera></Cameras>"#;
        let mut db = CameraMetadata::from_xml(xml).unwrap();
        let alias = db.camera(" M ", "Alias", "chdk").unwrap();
        assert_eq!(alias.canonical_id, "Canonical ID");
        assert_eq!(alias.canonical_alias, "Alias ID");
        assert_eq!(alias.sensor_info(200).unwrap().black_colors, [4, 5, 6, 7]);
        assert_eq!(alias.sensor_info(400).unwrap().white, 4095);
        assert_eq!(
            alias.black_areas[0],
            BlackArea {
                offset: 4,
                size: 5,
                vertical: false
            }
        );
        assert_eq!(db.chdk_camera(123).unwrap().model, "Alias");
        db.disable_camera("M", "Alias");
        assert_eq!(
            db.chdk_camera(123).unwrap().support,
            SupportStatus::Unsupported
        );
        assert_eq!(
            db.camera("M", "", "chdk").unwrap().support,
            SupportStatus::SupportedNoSamples
        );
    }
}
