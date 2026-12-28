// SPDX-License-Identifier: GPL-3.0-or-later
//! Adapted from RawTherapee 5.13 rtengine/lcp.cc, Copyright (c) 2012 Oliver Duis.
//! Adobe Lens Correction Profile (LCP) XML reader.

use crate::xml::{XmlError, attr, find_attr, parse_xml};

#[derive(Debug)]
pub enum LcpError {
    Xml(XmlError),
    MissingIdentity,
    Unsupported(&'static str),
}

impl std::fmt::Display for LcpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Xml(error) => write!(f, "{error}"),
            Self::MissingIdentity => write!(f, "LCP is missing lens identity"),
            Self::Unsupported(reason) => write!(f, "{reason}"),
        }
    }
}

impl std::error::Error for LcpError {}

#[derive(Clone, Copy, Debug, Default)]
pub struct Optical {
    pub version: i32,
    pub focal_length_x: f64,
    pub focal_length_y: f64,
    pub image_x_center: f64,
    pub image_y_center: f64,
    pub radial: [f64; 3],
    pub tangential: [f64; 2],
    pub scale_factor: f64,
}
#[derive(Clone, Copy, Debug, Default)]
pub struct PerspectiveModel {
    pub distortion: Option<Optical>,
    pub vignette: Option<Optical>,
    pub ca: Option<[Optical; 3]>,
}
impl PerspectiveModel {
    pub fn has_geometry(&self) -> bool {
        self.distortion.is_some()
    }
    pub fn has_ca(&self) -> bool {
        self.ca.is_some()
    }
    pub fn has_vignette(&self) -> bool {
        self.vignette.is_some_and(|m| m.radial != [0.; 3])
    }
    pub fn radial_scale(&self, r: f64) -> f64 {
        self.distortion.map_or(1., |m| m.radial_scale(r))
    }
    pub fn vignette_scale(&self, r: f64) -> f64 {
        self.vignette.map_or(1., |m| m.radial_scale(r))
    }
    pub fn ca_scales(&self, r: f64) -> (f64, f64) {
        self.ca.map_or((1., 1.), |[a, _, b]| {
            (
                a.scale_factor * a.radial_scale(r),
                b.scale_factor * b.radial_scale(r),
            )
        })
    }
}
#[derive(Clone, Debug, Default)]
pub struct CalibrationSample {
    pub focal_length: f64,
    /// APEX exposure value, 2 * log2(f-number).
    pub aperture: f64,
    pub focus_distance: Option<f64>,
    pub model: PerspectiveModel,
}

#[derive(Clone, Debug)]
pub struct LensProfile {
    pub make: String,
    pub camera_model: String,
    pub unique_camera_model: String,
    pub alternate_names: Vec<String>,
    pub lens_id: Option<String>,
    pub alternate_ids: Vec<String>,
    pub lens: String,
    pub pretty_lens: String,
    pub name: String,
    pub uuid: Option<String>,
    pub sensor_format_factor: f64,
    pub raw_profile: bool,
    pub fisheye: bool,
    pub samples: Vec<CalibrationSample>,
}

impl LensProfile {
    pub fn rectilinear_raw(&self) -> bool {
        self.raw_profile && !self.fisheye
    }
}

pub fn parse_lcp(bytes: &[u8]) -> Result<LensProfile, LcpError> {
    let doc = parse_xml(bytes).map_err(LcpError::Xml)?;
    let lens = find_attr(&doc, "LensPrettyName")
        .or_else(|| find_attr(&doc, "Lens"))
        .unwrap_or("")
        .to_string();
    if lens.is_empty() {
        return Err(LcpError::MissingIdentity);
    }
    let fisheye = find_attr(&doc, "CameraRawProfile")
        .map(|v| v.eq_ignore_ascii_case("false"))
        .unwrap_or(false)
        && find_attr(&doc, "FisheyeModel").is_some()
        || doc
            .descendants()
            .any(|n| n.tag_name().name() == "FisheyeModel");
    let raw_profile = find_attr(&doc, "CameraRawProfile")
        .map(|v| !v.eq_ignore_ascii_case("false"))
        .unwrap_or(true);

    let list = |key: &str| {
        let mut values = Vec::<String>::new();
        for v in doc
            .descendants()
            .filter(|n| n.tag_name().name() == key)
            .flat_map(|n| n.descendants())
            .filter(|n| n.tag_name().name() == "li")
            .filter_map(|n| n.text())
            .map(str::trim)
        {
            if !v.is_empty() && !values.iter().any(|x| x == v) {
                values.push(v.to_owned())
            }
        }
        values
    };

    let sensor_format_factor = find_attr(&doc, "SensorFormatFactor")
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|x| x.is_finite() && *x > 0.)
        .unwrap_or(1.);
    let mut samples = vec![];
    for node in doc
        .descendants()
        .filter(|n| n.tag_name().name() == "PerspectiveModel")
    {
        let model = description(node);
        let shot = node.parent().unwrap_or(node);
        let get = |k| num(shot, k).or_else(|| num(model, k));
        let focal_length = get("FocalLength")
            .filter(|v| *v > 0.)
            .or_else(|| focal_from_name(&lens))
            .unwrap_or(0.);
        let aperture = get("ApertureValue")
            .or_else(|| get("FNumber").filter(|x| *x > 0.).map(|x| 2. * x.log2()))
            .unwrap_or(0.);
        let focus_distance = get("FocusDistance").filter(|x| *x > 0.);
        let read = |n, prefix: &str| {
            let model_node = description(n);
            let fx = num(model_node, "FocalLengthX")
                .filter(|x| *x > 0.)
                .unwrap_or(focal_length * sensor_format_factor / 35.);
            let radial = std::array::from_fn(|i| {
                num(model_node, &format!("{prefix}{}", i + 1)).unwrap_or(0.)
            });
            Optical {
                version: num(model_node, "Version").unwrap_or(1.0) as i32,
                focal_length_x: fx,
                focal_length_y: num(model_node, "FocalLengthY")
                    .filter(|x| *x > 0.)
                    .unwrap_or(fx),
                image_x_center: num(model_node, "ImageXCenter").unwrap_or(0.5),
                image_y_center: num(model_node, "ImageYCenter").unwrap_or(0.5),
                radial,
                tangential: [
                    num(model_node, "TangentialDistortParam1").unwrap_or(0.0),
                    num(model_node, "TangentialDistortParam2").unwrap_or(0.0),
                ],
                scale_factor: num(model_node, "ScaleFactor").unwrap_or(1.0),
            }
        };
        let nested = |k: &str| model.children().find(|n| n.tag_name().name() == k);
        let distortion = [
            "RadialDistortParam1",
            "RadialDistortParam2",
            "RadialDistortParam3",
            "TangentialDistortParam1",
            "TangentialDistortParam2",
        ]
        .iter()
        .any(|k| num(model, k).is_some())
        .then(|| read(model, "RadialDistortParam"));
        let vignette = nested("VignetteModel")
            .or_else(|| num(model, "VignetteModelParam1").map(|_| model))
            .map(|n| read(n, "VignetteModelParam"));
        let ca = match [
            "ChromaticRedGreenModel",
            "ChromaticGreenModel",
            "ChromaticBlueGreenModel",
        ]
        .map(nested)
        {
            [Some(r), Some(g), Some(b)] => Some([r, g, b].map(|n| read(n, "RadialDistortParam"))),
            _ => None,
        };
        if distortion.is_some() || vignette.is_some() || ca.is_some() {
            samples.push(CalibrationSample {
                focal_length,
                aperture,
                focus_distance,
                model: PerspectiveModel {
                    distortion,
                    vignette,
                    ca,
                },
            });
        }
    }
    Ok(LensProfile {
        make: find_attr(&doc, "Make").unwrap_or("").to_string(),
        camera_model: find_attr(&doc, "Model")
            .or_else(|| find_attr(&doc, "CameraPrettyName"))
            .unwrap_or("")
            .to_string(),
        unique_camera_model: find_attr(&doc, "UniqueCameraModel")
            .unwrap_or("")
            .to_string(),
        pretty_lens: lens.clone(),
        lens: find_attr(&doc, "Lens").unwrap_or(&lens).to_owned(),
        alternate_names: list("AlternateLensNames"),
        lens_id: find_attr(&doc, "LensID").map(str::to_owned),
        alternate_ids: list("AlternateLensIDs"),
        name: find_attr(&doc, "ProfileName")
            .unwrap_or("Lens profile")
            .to_string(),
        uuid: find_attr(&doc, "UUID").map(str::to_string),

        sensor_format_factor,
        raw_profile,
        fisheye,
        samples,
    })
}
fn description<'a>(n: roxmltree::Node<'a, 'a>) -> roxmltree::Node<'a, 'a> {
    n.children()
        .find(|c| c.tag_name().name() == "Description")
        .unwrap_or(n)
}
fn num(node: roxmltree::Node<'_, '_>, name: &str) -> Option<f64> {
    attr(node, name)
        .or_else(|| {
            node.children()
                .find(|c| c.tag_name().name() == name)
                .and_then(|c| c.text())
        })
        .and_then(|v| v.trim().parse::<f64>().ok())
        .filter(|x| x.is_finite())
}

/// The focal length a fixed-focal lens name states, in millimetres.
///
/// Adobe writes a prime's profile without a per-sample `FocalLength` and puts the value in the
/// lens name instead, for example "Bower 14mm f/2.8 ED AS IF UMC".
fn focal_from_name(name: &str) -> Option<f64> {
    let lowered = name.to_ascii_lowercase();
    let bytes = lowered.as_bytes();
    let mut index = 0;
    while index + 1 < bytes.len() {
        if bytes[index] == b'm' && bytes[index + 1] == b'm' {
            // Walk back over the number that precedes "mm".
            let end = index;
            let mut start = end;
            while start > 0 && (bytes[start - 1].is_ascii_digit() || bytes[start - 1] == b'.') {
                start -= 1;
            }
            if start < end
                && let Ok(value) = lowered[start..end].parse::<f64>()
                && value > 0.0
            {
                return Some(value);
            }
            index += 2;
        } else {
            index += 1;
        }
    }
    None
}

impl LensProfile {
    pub fn calibrated_on(&self, camera: &str) -> bool {
        let named = if self.unique_camera_model.is_empty() {
            &self.camera_model
        } else {
            &self.unique_camera_model
        };
        named.trim().is_empty() || names_match(named, camera)
    }

    /// Whether the profile was made for the same kind of image (RAW versus rendered).
    pub fn matches_kind(&self, raw: bool) -> bool {
        self.raw_profile == raw
    }
}

fn blend(a: &Optical, b: &Optical, t: f64) -> Optical {
    let lerp = |x: f64, y: f64| x + (y - x) * t;
    Optical {
        version: a.version,
        focal_length_x: lerp(a.focal_length_x, b.focal_length_x),
        focal_length_y: lerp(a.focal_length_y, b.focal_length_y),
        image_x_center: lerp(a.image_x_center, b.image_x_center),
        image_y_center: lerp(a.image_y_center, b.image_y_center),
        radial: std::array::from_fn(|i| lerp(a.radial[i], b.radial[i])),
        tangential: std::array::from_fn(|i| lerp(a.tangential[i], b.tangential[i])),
        scale_factor: lerp(a.scale_factor, b.scale_factor),
    }
}
/// Whether a profile's declared lens identity matches the shot's EXIF lens name.
pub fn lens_matches(profile: &LensProfile, exif_lens: &str) -> bool {
    if exif_lens.trim().is_empty() {
        return false;
    }
    names_match(&profile.pretty_lens, exif_lens)
        || names_match(&profile.lens, exif_lens)
        || profile
            .alternate_names
            .iter()
            .any(|n| names_match(n, exif_lens))
}

fn names_match(left: &str, right: &str) -> bool {
    let norm = |s: &str| {
        s.chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(|c| c.to_lowercase())
            .collect::<String>()
    };
    let a = norm(left);
    let b = norm(right);
    !a.is_empty() && !b.is_empty() && a == b
}

impl Optical {
    /// The radial distortion scale at normalised radius `r`, following Adobe's polynomial:
    /// `1 + k1 r² + k2 r⁴ + k3 r⁶`.
    pub fn radial_scale(&self, r: f64) -> f64 {
        let r2 = r * r;
        1.0 + self.radial[0] * r2 + self.radial[1] * r2 * r2 + self.radial[2] * r2 * r2 * r2
    }
}

impl LensProfile {
    /// Bracket only frames containing the requested correction. With unknown
    /// focus prefer the most distant shot. Aperture breaks equal-focus ties.
    fn select(
        &self,
        focal: f64,
        av: f64,
        focus: Option<f64>,
        vig: bool,
        has: fn(&PerspectiveModel) -> bool,
    ) -> Option<(&PerspectiveModel, &PerspectiveModel, f64)> {
        let axis = |s: &CalibrationSample| {
            if vig {
                s.aperture
            } else {
                s.focus_distance.unwrap_or(0.)
            }
        };
        let target = if vig {
            av
        } else {
            focus.unwrap_or(f64::INFINITY)
        };
        let rank = |s: &CalibrationSample, low: bool| {
            let f = s.focal_length;
            let d = axis(s);
            (
                if low { f > focal } else { f < focal },
                (f - focal).abs(),
                if low { d > target } else { d < target },
                if target.is_finite() {
                    (d - target).abs()
                } else {
                    -d
                },
                (s.aperture - av).abs(),
            )
        };
        let pick = |low| {
            self.samples
                .iter()
                .filter(|s| has(&s.model))
                .min_by(|a, b| {
                    rank(a, low)
                        .partial_cmp(&rank(b, low))
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
        };
        let a = pick(true)?;
        let b = pick(false)?;
        let log_weight = |l: f64, h: f64, v: f64| (v / l).ln() / (h / l).ln();
        let zoom = a.focal_length > 0. && a.focal_length < b.focal_length;
        let mut t = if zoom {
            log_weight(a.focal_length, b.focal_length, focal)
        } else {
            0.
        };
        let (l, h) = (axis(a), axis(b));
        if l < target && target < h && (vig || l > 0.) {
            let u = if vig {
                (target - l) / (h - l)
            } else {
                log_weight(l, h, target)
            };
            t = if !zoom {
                u
            } else if vig {
                0.5 * (t + u)
            } else {
                0.8 * t + 0.2 * u
            };
        }
        Some((&a.model, &b.model, t.clamp(0., 1.)))
    }
    pub fn model_at(
        &self,
        focal: f64,
        aperture: f64,
        focus: Option<f64>,
    ) -> Option<PerspectiveModel> {
        if self.fisheye || self.samples.is_empty() || !focal.is_finite() || focal <= 0. {
            return None;
        }
        let av = if aperture.is_finite() && aperture > 0. {
            2. * aperture.log2()
        } else {
            0.
        };
        let pick = |vig, has| self.select(focal, av, focus.filter(|v| *v > 0.), vig, has);
        let distortion = pick(false, PerspectiveModel::has_geometry)
            .map(|(a, b, t)| blend(&a.distortion.unwrap(), &b.distortion.unwrap(), t));
        let vignette = pick(true, |m| m.vignette.is_some())
            .map(|(a, b, t)| blend(&a.vignette.unwrap(), &b.vignette.unwrap(), t));
        let ca = pick(false, PerspectiveModel::has_ca).map(|(a, b, t)| {
            std::array::from_fn(|i| blend(&a.ca.unwrap()[i], &b.ca.unwrap()[i], t))
        });
        Some(PerspectiveModel {
            distortion,
            vignette,
            ca,
        })
    }
}
