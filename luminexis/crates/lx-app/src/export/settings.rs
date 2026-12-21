use super::{Metadata, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Format {
    Jpeg {
        quality: u8,
        #[serde(default)]
        subsampling: JpegSubsampling,
    },
    Tiff {
        depth: TiffDepth,
        compression: TiffCompression,
    },
    Png {
        sixteen_bit: bool,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum JpegSubsampling {
    #[default]
    Auto,
    S444,
    S440,
    S422,
    S420,
}

impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Jpeg { .. } => "jpg",
            Self::Tiff { .. } => "tif",
            Self::Png { .. } => "png",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TiffDepth {
    Eight,
    Sixteen,
    Float,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TiffCompression {
    None,
    Deflate,
    Lzw,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Size {
    Original,
    LongEdge(u32),
    ShortEdge(u32),
    Fit(u32, u32),
    Megapixels(f64),
    Percent(f64),
}

impl Size {
    /// Return the dimensions and the original isotropic scale used by finalscale.
    pub fn dimensions(
        self,
        width: u32,
        height: u32,
        dont_enlarge: bool,
    ) -> Result<(u32, u32, f32)> {
        if width == 0 || height == 0 {
            return Err("Missing input dimensions".into());
        }
        let (w, h) = (f64::from(width), f64::from(height));
        let mut scale = match self {
            Self::Original => 1.0,
            Self::LongEdge(edge) => f64::from(edge) / w.max(h),
            Self::ShortEdge(edge) => f64::from(edge) / w.min(h),
            Self::Fit(x, y) => (f64::from(x) / w).min(f64::from(y) / h),
            Self::Megapixels(mp) => (mp * 1_000_000.0 / (w * h)).sqrt(),
            Self::Percent(percent) => percent / 100.0,
        };
        if !scale.is_finite() || scale <= 0.0 {
            return Err("Export size must be finite and positive".into());
        }
        if dont_enlarge {
            scale = scale.min(1.0);
        }
        let (ow, oh) = ((w * scale).floor(), (h * scale).floor());
        if ow < 1.0 || oh < 1.0 || ow > f64::from(i32::MAX) || oh > f64::from(i32::MAX) {
            return Err("Export dimensions are out of range".into());
        }
        Ok((ow as u32, oh as u32, scale as f32))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OutputProfile {
    Srgb,
    DisplayP3,
    AdobeRgb,
    Rec2020,
    ProPhoto,
    Custom(PathBuf),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Intent {
    Perceptual,
    Relative,
    Saturation,
    Absolute,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MetadataMode {
    All,
    CopyrightAndContact,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Medium {
    Screen,
    Matte,
    Glossy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Strength {
    Low,
    Standard,
    High,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    pub format: Format,
    pub profile: OutputProfile,
    pub intent: Intent,
    pub size: Size,
    pub dont_enlarge: bool,
    pub ppi: u32,
    pub sharpening: Option<(Medium, Strength)>,
    pub metadata: MetadataMode,
    pub strip_gps: bool,
    pub strip_people: bool,
    pub filename: String,
    pub subfolder: String,
    pub destination: PathBuf,
    pub open_folder: bool,
    #[serde(default)]
    pub add_to_library: bool,
}

impl Default for Settings {
    fn default() -> Self {
        let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
        Self {
            format: Format::Jpeg {
                quality: 95,
                subsampling: JpegSubsampling::Auto,
            },
            profile: OutputProfile::Srgb,
            intent: Intent::Perceptual,
            size: Size::Original,
            dont_enlarge: true,
            ppi: 300,
            sharpening: None,
            metadata: MetadataMode::All,
            strip_gps: false,
            strip_people: false,
            filename: "{original}".into(),
            subfolder: String::new(),
            destination: home
                .map(PathBuf::from)
                .unwrap_or_default()
                .join("Pictures/LUMINEXIS Export"),
            open_folder: false,
            add_to_library: false,
        }
    }
}

pub fn built_in_presets() -> [(&'static str, Settings); 4] {
    let jpeg = Settings::default();
    let tiff = Settings {
        format: Format::Tiff {
            depth: TiffDepth::Sixteen,
            compression: TiffCompression::Deflate,
        },
        profile: OutputProfile::ProPhoto,
        ..jpeg.clone()
    };
    [
        (
            "Web JPEG sRGB 2048 px",
            Settings {
                size: Size::LongEdge(2048),
                ..jpeg.clone()
            },
        ),
        ("Full-size JPEG", jpeg),
        ("16-bit TIFF ProPhoto", tiff.clone()),
        (
            "Print TIFF",
            Settings {
                sharpening: Some((Medium::Glossy, Strength::Standard)),
                ..tiff
            },
        ),
    ]
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub previous: Option<Settings>,
    pub presets: std::collections::BTreeMap<String, Settings>,
    pub creator: String,
    pub copyright: String,
    pub contact: String,
}

impl Preferences {
    pub fn load(path: &Path) -> Result<Self> {
        match std::fs::File::open(path) {
            Ok(file) => Ok(serde_json::from_reader(file)?),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error.into()),
        }
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let folder = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        std::fs::create_dir_all(folder)?;
        let file = tempfile::NamedTempFile::new_in(folder)?;
        serde_json::to_writer_pretty(file.as_file(), self)?;
        file.as_file().sync_all()?;
        file.persist(path)?;
        Ok(())
    }
}

/// Expand a single portable path component. Custom text can be written literally.
pub fn expand_name(
    template: &str,
    source: &Path,
    metadata: &Metadata,
    sequence: usize,
) -> Result<String> {
    let date = metadata.capture_time();
    let mut name = String::new();
    let mut tail = template;
    while let Some((literal, token)) = tail.split_once('{') {
        if literal.contains('}') {
            return Err("Unexpected closing brace in export name".into());
        }
        name.push_str(literal);
        let (token, rest) = token.split_once('}').ok_or("Unclosed export name token")?;
        tail = rest;
        match token {
            "original" => name.push_str(
                &source
                    .file_stem()
                    .ok_or("Source has no filename")?
                    .to_string_lossy(),
            ),
            "date" => name.push_str(
                &date
                    .map(|d| d.format("%Y-%m-%d").to_string())
                    .unwrap_or_default(),
            ),
            "time" => name.push_str(
                &date
                    .map(|d| d.format("%H-%M-%S").to_string())
                    .unwrap_or_default(),
            ),
            "sequence" => name.push_str(&format!("{sequence:03}")),
            "rating" => name.push_str(&metadata.rating.unwrap_or(0).to_string()),
            "camera" => name.push_str(&metadata.photo.camera),
            _ => return Err(format!("Unknown export name token {{{token}}}").into()),
        }
    }
    if tail.contains('}') {
        return Err("Unexpected closing brace in export name".into());
    }
    name.push_str(tail);
    let safe: String = name
        .chars()
        .map(|c| {
            if c.is_control() || "<>:\"/\\|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let safe = safe.trim_matches([' ', '.']);
    if safe.is_empty() || safe.len() > 220 {
        return Err("Export name must contain 1 to 220 bytes".into());
    }
    let first = safe
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    let device = matches!(
        first.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || first
        .strip_prefix("COM")
        .or_else(|| first.strip_prefix("LPT"))
        .is_some_and(|suffix| {
            matches!(
                suffix,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        });
    Ok(if device {
        format!("_{safe}")
    } else {
        safe.to_owned()
    })
}
