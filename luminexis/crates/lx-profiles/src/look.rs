//! Camera Raw XMP looks and `.cube` RGB LUTs.

use crate::dcp::{LookTable, RgbTable};
use crate::xml::{XmlError, attr, parse_xml};
use crate::{MAX_LUT_EDGE, MAX_TABLE_SAMPLES};

const CRS: &str = "http://ns.adobe.com/camera-raw-settings/1.0/";

#[derive(Debug)]
pub enum LookError {
    Xml(XmlError),
    NotALook,
    Unsupported(&'static str),
    InvalidTable,
    Cube(String),
}

impl std::fmt::Display for LookError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Xml(error) => write!(f, "{error}"),
            Self::NotALook => write!(f, "XMP is not a Camera Raw look"),
            Self::Unsupported(reason) => write!(f, "{reason}"),
            Self::InvalidTable => write!(f, "invalid look table dimensions"),
            Self::Cube(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for LookError {}

#[derive(Clone, Debug)]
pub struct LookProfile {
    pub uuid: Option<String>,
    pub name: String,
    pub group: String,
    pub camera_profile: Option<String>,
    pub amount: f32,
    pub table_amount: f32,
    /// The embedded hue/sat/value look table, already resolved from its `crs:Table_*` payload.
    pub look_table: Option<LookTable>,
    /// The embedded RGB table, already resolved from its `crs:Table_*` payload.
    pub rgb_table: Option<RgbTable>,
    pub tone_curve: Option<Vec<(f32, f32)>>,
    pub monochrome: bool,
    pub adaptive: bool,
    /// Fingerprints of the tables the XMP named but did not carry, so a caller can say why a
    /// look cannot be applied rather than silently rendering it without its colour data.
    pub unresolved_tables: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct CubeLut {
    pub title: String,
    pub size: usize,
    pub domain_min: [f32; 3],
    pub domain_max: [f32; 3],
    pub samples: Vec<[f32; 3]>,
}

pub fn parse_look(bytes: &[u8]) -> Result<LookProfile, LookError> {
    let doc = parse_xml(bytes).map_err(LookError::Xml)?;
    let preset = crs_value(&doc, "PresetType").unwrap_or_default();
    if !preset.eq_ignore_ascii_case("Look") {
        return Err(LookError::NotALook);
    }
    let adaptive = crs_value(&doc, "LookTable")
        .map(|v| v.to_ascii_lowercase().contains("adaptive"))
        .unwrap_or(false)
        || doc.descendants().any(|n| {
            n.tag_name().name().eq_ignore_ascii_case("AdaptiveLookTable")
                || attr(n, "Adaptive").is_some()
        });
    // Camera Raw names its tables rather than inlining them: `crs:LookTable` and `crs:RGBTable`
    // hold the MD5 of the table's bytes, and the bytes live in `crs:Table_<md5>`.
    let mut payloads: Vec<(String, String)> = Vec::new();
    for node in doc.descendants() {
        for attribute in node.attributes() {
            let Some(name) = attribute.name().strip_prefix("Table_") else {
                continue;
            };
            if !name.is_empty() && !attribute.value().is_empty() {
                payloads.push((name.to_ascii_uppercase(), attribute.value().to_string()));
            }
        }
    }
    let mut unresolved_tables = Vec::new();
    let mut look_table = None;
    let mut rgb_table = None;
    for key in ["LookTable", "RGBTable"] {
        let Some(fingerprint) = crs_value(&doc, key) else {
            continue;
        };
        let Some((_, payload)) = payloads
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(&fingerprint))
        else {
            unresolved_tables.push(fingerprint);
            continue;
        };
        match crate::bigtable::decode_big_table(payload) {
            Ok(crate::bigtable::BigTable::Look(table)) => {
                look_table = Some(look_table_from_big(&table)?);
            }
            Ok(crate::bigtable::BigTable::Rgb(table)) => {
                rgb_table = Some(rgb_table_from_big(&table)?);
            }
            Err(crate::bigtable::BigTableError::Unsupported(_)) => {
                unresolved_tables.push(fingerprint);
            }
            Err(_) => return Err(LookError::InvalidTable),
        }
    }
    Ok(LookProfile {
        uuid: crs_value(&doc, "UUID"),
        name: crs_value(&doc, "Name")
            .or_else(|| crs_value(&doc, "LookName"))
            .unwrap_or_else(|| "Look".into()),
        group: crs_value(&doc, "Group")
            .or_else(|| crs_value(&doc, "Cluster"))
            .unwrap_or_else(|| "Profiles".into()),
        camera_profile: crs_value(&doc, "CameraProfile"),
        amount: crs_value(&doc, "Amount")
            .and_then(|v| v.parse().ok())
            .unwrap_or(1.0),
        table_amount: crs_value(&doc, "LookAmount")
            .or_else(|| crs_value(&doc, "RGBTableAmount"))
            .and_then(|v| v.parse().ok())
            .unwrap_or(1.0),
        look_table,
        rgb_table,
        tone_curve: parse_curve(crs_value(&doc, "ToneCurvePV2012").as_deref()),
        monochrome: crs_value(&doc, "ConvertToGrayscale")
            .map(|v| v.eq_ignore_ascii_case("true"))
            .unwrap_or(false),
        adaptive,
        unresolved_tables,
    })
}

/// Convert a decoded big-table look into the flat triples the HSV evaluator reads.
fn look_table_from_big(table: &crate::bigtable::LookTableData) -> Result<LookTable, LookError> {
    let count = table.hue_divs as usize * table.sat_divs as usize * table.val_divs as usize;
    if table.deltas.len() != count || count * 3 > MAX_TABLE_SAMPLES {
        return Err(LookError::InvalidTable);
    }
    let mut data = Vec::with_capacity(count * 3);
    for delta in &table.deltas {
        data.extend_from_slice(delta);
    }
    Ok(LookTable {
        hue_divs: table.hue_divs,
        sat_divs: table.sat_divs,
        val_divs: table.val_divs,
        encoding: table.encoding,
        data,
    })
}

/// Convert a decoded big-table RGB table into the lattice the sampler reads.
fn rgb_table_from_big(table: &crate::bigtable::RgbTableData) -> Result<RgbTable, LookError> {
    if table.dimensions != 3 {
        // A 1D table is a tone curve; it is applied through the curve path, not the lattice.
        return Err(LookError::Unsupported("1D RGB tables are not applied yet"));
    }
    let edge = table.divisions as usize;
    if edge < 2 || edge > MAX_LUT_EDGE || table.samples.len() != edge * edge * edge {
        return Err(LookError::InvalidTable);
    }
    let mut samples = Vec::with_capacity(table.samples.len() * 3);
    for sample in &table.samples {
        samples.extend_from_slice(sample);
    }
    Ok(RgbTable {
        dimensions: table.dimensions,
        divisions: table.divisions,
        primaries: table.primaries,
        gamma: table.gamma,
        samples,
    })
}

fn crs_value(doc: &roxmltree::Document<'_>, name: &str) -> Option<String> {
    doc.descendants().find_map(|node| {
        node.attribute((CRS, name))
            .or_else(|| attr(node, name))
            .map(str::to_string)
            .or_else(|| localized_text(node, name))
            .filter(|v| !v.is_empty())
    })
}

/// Camera Raw writes a look's name, group and sort name as `crs:<Name><rdf:Alt><rdf:li>` rather
/// than as an attribute. Take the `x-default` entry, which is the one the UI shows.
fn localized_text(node: roxmltree::Node<'_, '_>, name: &str) -> Option<String> {
    let child = node
        .children()
        .find(|c| c.is_element() && c.tag_name().name() == name)?;
    // `rdf:Alt` / `rdf:Seq` / a direct text child all resolve to the first usable text.
    if let Some(text) = child.text().map(str::trim).filter(|t| !t.is_empty()) {
        return Some(text.to_string());
    }
    let mut default = None;
    let mut first = None;
    for item in child.descendants().filter(|n| n.is_element() && n.tag_name().name() == "li") {
        let Some(text) = item.text().map(str::trim).filter(|t| !t.is_empty()) else {
            continue;
        };
        if item
            .attribute(("http://www.w3.org/XML/1998/namespace", "lang"))
            .is_some_and(|lang| lang.eq_ignore_ascii_case("x-default"))
        {
            default = Some(text.to_string());
            break;
        }
        first.get_or_insert_with(|| text.to_string());
    }
    default.or(first)
}

/// Every `crs:Table_<fingerprint>` payload in the document, as `(fingerprint, text)`.
///
/// Camera Raw names a table by the MD5 of its uncompressed bytes and writes the encoded table
/// beside it. `crs:LookTable` and `crs:RGBTable` hold that name, not the table itself, so a
/// look that carries a table is only complete once this lookup has resolved it.
pub fn bigtable_payloads(text: &str) -> Vec<(String, String)> {
    let Ok(doc) = crate::xml::parse_xml(text.as_bytes()) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for node in doc.descendants() {
        for attribute in node.attributes() {
            let name = attribute.name();
            let Some(fingerprint) = name.strip_prefix("Table_") else {
                continue;
            };
            if fingerprint.is_empty() || attribute.value().is_empty() {
                continue;
            }
            out.push((fingerprint.to_string(), attribute.value().to_string()));
        }
    }
    out
}

fn parse_curve(payload: Option<&str>) -> Option<Vec<(f32, f32)>> {
    let payload = payload?;
    let values: Vec<f32> = payload
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse().ok())
        .collect();
    if values.len() >= 4 && values.len() % 2 == 0 {
        Some(values.chunks_exact(2).map(|p| (p[0], p[1])).collect())
    } else {
        None
    }
}

pub fn parse_cube(bytes: &[u8]) -> Result<CubeLut, LookError> {
    if bytes.len() as u64 > crate::MAX_FILE_BYTES {
        return Err(LookError::Cube("cube file exceeds the size bound".into()));
    }
    let text = std::str::from_utf8(bytes).map_err(|e| LookError::Cube(e.to_string()))?;
    let mut title = String::from("LUT");
    let mut size = 0usize;
    let mut domain_min = [0.0f32; 3];
    let mut domain_max = [1.0f32; 3];
    let mut samples = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line.strip_prefix("TITLE") {
            title = rest.trim().trim_matches('"').to_string();
            continue;
        }
        if let Some(rest) = line.strip_prefix("LUT_3D_SIZE") {
            size = rest.trim().parse().unwrap_or(0);
            if size < 2 || size > MAX_LUT_EDGE {
                return Err(LookError::InvalidTable);
            }
            continue;
        }
        if line.starts_with("LUT_1D_SIZE") {
            return Err(LookError::Unsupported("1D cube LUTs are not supported"));
        }
        if let Some(rest) = line.strip_prefix("DOMAIN_MIN") {
            domain_min = parse_triple(rest)?;
            continue;
        }
        if let Some(rest) = line.strip_prefix("DOMAIN_MAX") {
            domain_max = parse_triple(rest)?;
            continue;
        }
        let parts: Vec<_> = line.split_whitespace().collect();
        if parts.len() == 3 {
            samples.push(parse_triple(line)?);
        }
    }
    if size == 0 || samples.len() != size * size * size {
        return Err(LookError::InvalidTable);
    }
    Ok(CubeLut {
        title,
        size,
        domain_min,
        domain_max,
        samples,
    })
}

fn parse_triple(text: &str) -> Result<[f32; 3], LookError> {
    let values: Vec<f32> = text
        .split_whitespace()
        .filter_map(|v| v.parse().ok())
        .collect();
    if values.len() != 3 {
        return Err(LookError::Cube("expected three floats".into()));
    }
    Ok([values[0], values[1], values[2]])
}

impl CubeLut {
    pub fn sample(&self, rgb: [f32; 3]) -> [f32; 3] {
        let n = (self.size - 1) as f32;
        let mut coord = [0.0f32; 3];
        for i in 0..3 {
            let span = (self.domain_max[i] - self.domain_min[i]).max(1e-8);
            coord[i] = ((rgb[i] - self.domain_min[i]) / span).clamp(0.0, 1.0) * n;
        }
        let i0 = coord.map(|v| v.floor() as usize);
        let i1 = [
            (i0[0] + 1).min(self.size - 1),
            (i0[1] + 1).min(self.size - 1),
            (i0[2] + 1).min(self.size - 1),
        ];
        let t = [
            coord[0] - i0[0] as f32,
            coord[1] - i0[1] as f32,
            coord[2] - i0[2] as f32,
        ];
        let at = |r: usize, g: usize, b: usize| self.samples[r + g * self.size + b * self.size * self.size];
        let c000 = at(i0[0], i0[1], i0[2]);
        let c100 = at(i1[0], i0[1], i0[2]);
        let c010 = at(i0[0], i1[1], i0[2]);
        let c110 = at(i1[0], i1[1], i0[2]);
        let c001 = at(i0[0], i0[1], i1[2]);
        let c101 = at(i1[0], i0[1], i1[2]);
        let c011 = at(i0[0], i1[1], i1[2]);
        let c111 = at(i1[0], i1[1], i1[2]);
        let mut out = [0.0f32; 3];
        for k in 0..3 {
            let c00 = c000[k] * (1.0 - t[0]) + c100[k] * t[0];
            let c10 = c010[k] * (1.0 - t[0]) + c110[k] * t[0];
            let c01 = c001[k] * (1.0 - t[0]) + c101[k] * t[0];
            let c11 = c011[k] * (1.0 - t[0]) + c111[k] * t[0];
            let c0 = c00 * (1.0 - t[1]) + c10 * t[1];
            let c1 = c01 * (1.0 - t[1]) + c11 * t[1];
            out[k] = c0 * (1.0 - t[2]) + c1 * t[2];
        }
        out
    }
}

/// The colour space an RGB lattice was authored in, from the DNG specification's `primaries_enum`
/// and `gamma_enum`. A table's samples only mean anything in its own space.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RgbTableSpace {
    pub primaries: u32,
    pub gamma: u32,
}

impl RgbTableSpace {
    /// `primaries_enum`: sRGB, Adobe, ProPhoto, P3, Rec.2020.
    pub fn primaries_name(self) -> &'static str {
        match self.primaries {
            0 => "sRGB",
            1 => "Adobe RGB",
            2 => "ProPhoto RGB",
            3 => "Display P3",
            4 => "Rec.2020",
            _ => "unknown",
        }
    }

    /// `gamma_enum`: linear, sRGB, 1.8, 2.2, Rec.2020.
    pub fn gamma_name(self) -> &'static str {
        match self.gamma {
            0 => "linear",
            1 => "sRGB",
            2 => "gamma 1.8",
            3 => "gamma 2.2",
            4 => "Rec.2020",
            _ => "unknown",
        }
    }

    /// Decode one sample from the table's transfer function to linear.
    pub fn decode(self, value: f32) -> f32 {
        match self.gamma {
            0 => value,
            1 => srgb_to_linear(value),
            2 => value.max(0.0).powf(1.8),
            3 => value.max(0.0).powf(2.2),
            4 => rec2020_to_linear(value),
            _ => value,
        }
    }

    /// Encode one linear value back through the table's transfer function.
    pub fn encode(self, value: f32) -> f32 {
        match self.gamma {
            0 => value,
            1 => linear_to_srgb(value),
            2 => value.max(0.0).powf(1.0 / 1.8),
            3 => value.max(0.0).powf(1.0 / 2.2),
            4 => linear_to_rec2020(value),
            _ => value,
        }
    }

    /// The 3x3 matrix from this space's linear RGB to linear Rec.2020, which is the working space.
    pub fn to_working(self) -> [[f32; 3]; 3] {
        match self.primaries {
            0 => [[0.6274, 0.3293, 0.0433], [0.0691, 0.9195, 0.0114], [0.0164, 0.0880, 0.8956]],
            1 => [[0.7150, 0.2494, 0.0356], [0.0647, 0.9363, -0.0010], [0.0145, 0.0725, 0.9130]],
            2 => [[0.6745, 0.2828, 0.0427], [0.0514, 0.9455, 0.0031], [-0.0053, 0.0218, 0.9835]],
            3 => [[0.7538, 0.2082, 0.0380], [0.0680, 0.9200, 0.0120], [0.0205, 0.0755, 0.9040]],
            4 => [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            _ => [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        }
    }

    /// The inverse of [`Self::to_working`].
    pub fn from_working(self) -> [[f32; 3]; 3] {
        invert3(self.to_working())
    }
}

impl RgbTable {
    /// Whether this table is the identity, so applying it can be skipped.
    pub fn is_identity(&self) -> bool {
        let edge = self.divisions as usize;
        if self.dimensions != 3 || edge < 2 || self.samples.len() != edge * edge * edge * 3 {
            return false;
        }
        let ramp = |index: usize| (index as f32) / (edge - 1) as f32;
        let tolerance = 1.5 / 65535.0;
        for r in 0..edge {
            for g in 0..edge {
                for b in 0..edge {
                    let index = (r + g * edge + b * edge * edge) * 3;
                    let sample = [self.samples[index], self.samples[index + 1], self.samples[index + 2]];
                    let wanted = [ramp(r), ramp(g), ramp(b)];
                    for channel in 0..3 {
                        if (sample[channel] - wanted[channel]).abs() > tolerance {
                            return false;
                        }
                    }
                }
            }
        }
        true
    }

    pub fn space(&self) -> RgbTableSpace {
        RgbTableSpace { primaries: self.primaries, gamma: self.gamma }
    }

    /// Sample the lattice in the table's own encoded domain, as the DNG SDK does.
    pub fn sample_encoded(&self, encoded: [f32; 3]) -> [f32; 3] {
        let edge = self.divisions.max(2) as usize;
        let n = (edge - 1) as f32;
        let coord = encoded.map(|v| v.clamp(0.0, 1.0) * n);
        let i0 = coord.map(|v| v.floor() as usize);
        let i1 = [
            (i0[0] + 1).min(edge - 1),
            (i0[1] + 1).min(edge - 1),
            (i0[2] + 1).min(edge - 1),
        ];
        let t = [
            coord[0] - i0[0] as f32,
            coord[1] - i0[1] as f32,
            coord[2] - i0[2] as f32,
        ];
        let at = |r: usize, g: usize, b: usize| -> [f32; 3] {
            let index = (r + g * edge + b * edge * edge) * 3;
            match self.samples.get(index..index + 3) {
                Some(triple) => [triple[0], triple[1], triple[2]],
                None => [0.0; 3],
            }
        };
        let c000 = at(i0[0], i0[1], i0[2]);
        let c100 = at(i1[0], i0[1], i0[2]);
        let c010 = at(i0[0], i1[1], i0[2]);
        let c110 = at(i1[0], i1[1], i0[2]);
        let c001 = at(i0[0], i0[1], i1[2]);
        let c101 = at(i1[0], i0[1], i1[2]);
        let c011 = at(i0[0], i1[1], i1[2]);
        let c111 = at(i1[0], i1[1], i1[2]);
        let mut out = [0.0f32; 3];
        for k in 0..3 {
            let c00 = c000[k] * (1.0 - t[0]) + c100[k] * t[0];
            let c10 = c010[k] * (1.0 - t[0]) + c110[k] * t[0];
            let c01 = c001[k] * (1.0 - t[0]) + c101[k] * t[0];
            let c11 = c011[k] * (1.0 - t[0]) + c111[k] * t[0];
            let c0 = c00 * (1.0 - t[1]) + c10 * t[1];
            let c1 = c01 * (1.0 - t[1]) + c11 * t[1];
            out[k] = c0 * (1.0 - t[2]) + c1 * t[2];
        }
        out
    }

    /// Apply the lattice to a working-space (linear Rec.2020) pixel.
    ///
    /// A table's samples live in its own primaries and transfer function, so the pixel is moved
    /// into that space, encoded, sampled, decoded and moved back. That is the same sampler a
    /// `.cube` goes through once its domain is known, and it keeps the two formats on one path.
    pub fn sample(&self, rgb: [f32; 3]) -> [f32; 3] {
        let space = self.space();
        let to_table = space.from_working();
        let table_rgb = multiply(to_table, rgb);
        let encoded = table_rgb.map(|v| space.encode(v));
        let sampled = self.sample_encoded(encoded);
        let linear = sampled.map(|v| space.decode(v));
        multiply(space.to_working(), linear)
    }
}

fn multiply(m: [[f32; 3]; 3], v: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|row| m[row][0] * v[0] + m[row][1] * v[1] + m[row][2] * v[2])
}

fn invert3(m: [[f32; 3]; 3]) -> [[f32; 3]; 3] {
    let det = m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
        - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
        + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
    if !det.is_finite() || det.abs() < 1e-12 {
        return [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    }
    let inv = 1.0 / det;
    [
        [
            (m[1][1] * m[2][2] - m[1][2] * m[2][1]) * inv,
            (m[0][2] * m[2][1] - m[0][1] * m[2][2]) * inv,
            (m[0][1] * m[1][2] - m[0][2] * m[1][1]) * inv,
        ],
        [
            (m[1][2] * m[2][0] - m[1][0] * m[2][2]) * inv,
            (m[0][0] * m[2][2] - m[0][2] * m[2][0]) * inv,
            (m[0][2] * m[1][0] - m[0][0] * m[1][2]) * inv,
        ],
        [
            (m[1][0] * m[2][1] - m[1][1] * m[2][0]) * inv,
            (m[0][1] * m[2][0] - m[0][0] * m[2][1]) * inv,
            (m[0][0] * m[1][1] - m[0][1] * m[1][0]) * inv,
        ],
    ]
}

fn rec2020_to_linear(x: f32) -> f32 {
    const ALPHA: f32 = 1.09929682680944;
    const BETA: f32 = 0.018053968510807;
    if x < BETA * 4.5 {
        x / 4.5
    } else {
        ((x + ALPHA - 1.0) / ALPHA).max(0.0).powf(1.0 / 0.45)
    }
}

fn linear_to_rec2020(x: f32) -> f32 {
    const ALPHA: f32 = 1.09929682680944;
    const BETA: f32 = 0.018053968510807;
    if x < BETA {
        x * 4.5
    } else {
        ALPHA * x.max(0.0).powf(0.45) - (ALPHA - 1.0)
    }
}

fn srgb_to_linear(x: f32) -> f32 {
    if x <= 0.04045 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb(x: f32) -> f32 {
    if x <= 0.0031308 {
        12.92 * x
    } else {
        1.055 * x.powf(1.0 / 2.4) - 0.055
    }
}

pub fn apply_amount(identity: [f32; 3], looked: [f32; 3], amount: f32) -> [f32; 3] {
    let a = amount.clamp(0.0, 2.0);
    [
        identity[0] + (looked[0] - identity[0]) * a,
        identity[1] + (looked[1] - identity[1]) * a,
        identity[2] + (looked[2] - identity[2]) * a,
    ]
}
