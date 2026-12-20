// Port of Lensfun database.cpp and auxfun.cpp.
// Copyright (C) 2007 by Andrew Zabolotny
// SPDX-License-Identifier: LGPL-3.0-only

use std::fmt::{self, Write};

use crate::*;

struct General(f32);

impl fmt::Display for General {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if !self.0.is_finite() {
            if self.0.is_sign_negative() {
                f.write_char('-')?;
            }
            return f.write_str(if self.0.is_nan() { "nan" } else { "inf" });
        }
        // printf's default %g uses six significant digits and selects fixed
        // or scientific notation using the exponent after rounding.
        let scientific = format!("{:.5e}", self.0);
        let (mantissa, exponent) = scientific.split_once('e').unwrap();
        let exponent = exponent.parse::<i32>().unwrap();
        if !(-4..6).contains(&exponent) {
            return write!(f, "{}e{:+03}", strip_zeros(mantissa), exponent);
        }
        let fixed = format!("{:.*}", (5 - exponent) as usize, self.0);
        f.write_str(strip_zeros(&fixed))
    }
}

fn strip_zeros(value: &str) -> &str {
    if value.contains('.') {
        value.trim_end_matches('0').trim_end_matches('.')
    } else {
        value
    }
}

struct Escaped<'a>(&'a str);

impl fmt::Display for Escaped<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for ch in self.0.chars() {
            match ch {
                '&' => f.write_str("&amp;")?,
                '<' => f.write_str("&lt;")?,
                '>' => f.write_str("&gt;")?,
                '\'' => f.write_str("&apos;")?,
                '"' => f.write_str("&quot;")?,
                '\u{1}'..='\u{8}'
                | '\u{b}'
                | '\u{c}'
                | '\u{e}'..='\u{1f}'
                | '\u{7f}'..='\u{84}'
                | '\u{86}'..='\u{9f}' => write!(f, "&#x{:x};", ch as u32)?,
                _ => f.write_char(ch)?,
            }
        }
        Ok(())
    }
}

fn text(out: &mut String, element: &str, value: &str) {
    writeln!(out, "\t\t<{element}>{}</{element}>", Escaped(value)).unwrap();
}

fn localized(out: &mut String, element: &str, value: &LocalizedString) {
    if let Some(default) = value.default_text() {
        text(out, element, default);
        for (language, translation) in value.translations() {
            writeln!(
                out,
                "\t\t<{element} lang=\"{}\">{}</{element}>",
                Escaped(language),
                Escaped(translation)
            )
            .unwrap();
        }
    }
}

fn range(out: &mut String, element: &str, min: f32, max: f32) {
    if min == 0.0 {
        return;
    }
    if min == max {
        writeln!(out, "\t\t<{element} value=\"{}\" />", General(min)).unwrap();
    } else {
        writeln!(
            out,
            "\t\t<{element} min=\"{}\" max=\"{}\" />",
            General(min),
            General(max)
        )
        .unwrap();
    }
}

fn calibration(
    out: &mut String,
    element: &str,
    focal: f32,
    model: Option<(&str, &str)>,
    terms: &[(&str, f32)],
) {
    write!(out, "\t\t\t<{element} focal=\"{}\"", General(focal)).unwrap();
    if let Some((name, value)) = model {
        write!(out, " {name}=\"{value}\"").unwrap();
    }
    for (name, value) in terms {
        write!(out, " {name}=\"{}\"", General(*value)).unwrap();
    }
    out.push_str(" />\n");
}

fn save_lens(out: &mut String, lens: &Lens) {
    out.push_str("\t<lens>\n");
    localized(out, "maker", &lens.maker);
    localized(out, "model", &lens.model);
    range(out, "focal", lens.min_focal, lens.max_focal);
    range(out, "aperture", lens.min_aperture, lens.max_aperture);
    for mount in &lens.mounts {
        text(out, "mount", mount);
    }
    if lens.lens_type != LensType::Rectilinear {
        let name = match lens.lens_type {
            LensType::Unknown | LensType::Rectilinear => "rectilinear",
            LensType::Fisheye => "fisheye",
            LensType::Panoramic => "panoramic",
            LensType::Equirectangular => "equirectangular",
            LensType::Orthographic => "orthographic",
            LensType::Stereographic => "stereographic",
            LensType::Equisolid => "equisolid",
            LensType::Thoby => "fisheye_thoby",
        };
        text(out, "type", name);
    }
    if lens.center_x != 0.0 || lens.center_y != 0.0 {
        writeln!(
            out,
            "\t\t<center x=\"{}\" y=\"{}\" />",
            General(lens.center_x),
            General(lens.center_y)
        )
        .unwrap();
    }
    writeln!(
        out,
        "\t\t<cropfactor>{}</cropfactor>",
        General(lens.crop_factor)
    )
    .unwrap();
    writeln!(
        out,
        "\t\t<aspect-ratio>{}</aspect-ratio>",
        General(lens.aspect_ratio)
    )
    .unwrap();

    let has_calibration = !lens.distortion.is_empty()
        || !lens.tca.is_empty()
        || !lens.vignetting.is_empty()
        || !lens.crop.is_empty()
        || !lens.fov.is_empty()
        || !lens.real_focal.is_empty();
    if has_calibration {
        out.push_str("\t\t<calibration>\n");
    }
    for c in &lens.distortion {
        let [a, b, c3] = c.terms;
        let (model, terms): (_, &[(_, _)]) = match c.model {
            DistortionModel::None => ("none", &[]),
            DistortionModel::Poly3 => ("poly3", &[("k1", a)]),
            DistortionModel::Poly5 => ("poly5", &[("k1", a), ("k2", b)]),
            DistortionModel::PtLens => ("ptlens", &[("a", a), ("b", b), ("c", c3)]),
        };
        calibration(out, "distortion", c.focal, Some(("model", model)), terms);
    }
    for c in &lens.tca {
        let [r, b, cr, cb, br, bb] = c.terms;
        let (model, terms): (_, &[(_, _)]) = match c.model {
            TcaModel::None => ("none", &[]),
            TcaModel::Linear => ("linear", &[("kr", r), ("kb", b)]),
            TcaModel::Poly3 => (
                "poly3",
                &[
                    ("vr", r),
                    ("vb", b),
                    ("cr", cr),
                    ("cb", cb),
                    ("br", br),
                    ("bb", bb),
                ],
            ),
        };
        calibration(out, "tca", c.focal, Some(("model", model)), terms);
    }
    for c in &lens.vignetting {
        let model = if c.model == VignettingModel::Pa {
            "pa"
        } else {
            "none"
        };
        write!(
            out,
            "\t\t\t<vignetting focal=\"{}\" aperture=\"{}\" distance=\"{}\" model=\"{model}\"",
            General(c.focal),
            General(c.aperture),
            General(c.distance)
        )
        .unwrap();
        if c.model == VignettingModel::Pa {
            let [a, b, c] = c.terms;
            write!(
                out,
                " k1=\"{}\" k2=\"{}\" k3=\"{}\"",
                General(a),
                General(b),
                General(c)
            )
            .unwrap();
        }
        out.push_str(" />\n");
    }
    for c in &lens.crop {
        let [left, right, top, bottom] = c.bounds;
        let (mode, bounds): (_, &[(_, _)]) = match c.mode {
            CropMode::None => ("no_crop", &[]),
            CropMode::Circle => (
                "crop_circle",
                &[
                    ("left", left),
                    ("right", right),
                    ("top", top),
                    ("bottom", bottom),
                ],
            ),
            CropMode::Rectangle => (
                "crop_rectangle",
                &[
                    ("left", left),
                    ("right", right),
                    ("top", top),
                    ("bottom", bottom),
                ],
            ),
        };
        calibration(out, "crop", c.focal, Some(("mode", mode)), bounds);
    }
    for c in lens.fov.iter().filter(|c| c.field_of_view > 0.0) {
        calibration(
            out,
            "field_of_view",
            c.focal,
            None,
            &[("fov", c.field_of_view)],
        );
    }
    for c in lens.real_focal.iter().filter(|c| c.real_focal > 0.0) {
        calibration(
            out,
            "real-focal-length",
            c.focal,
            None,
            &[("real-focal", c.real_focal)],
        );
    }
    if has_calibration {
        out.push_str("\t\t</calibration>\n");
    }
    out.push_str("\t</lens>\n\n");
}

pub(crate) fn xml(mounts: &[Mount], cameras: &[Camera], lenses: &[Lens]) -> String {
    let mut out = String::from("<lensdatabase>\n\n");
    for mount in mounts {
        out.push_str("\t<mount>\n");
        localized(&mut out, "name", &mount.name);
        for name in &mount.compatible {
            text(&mut out, "compat", name);
        }
        out.push_str("\t</mount>\n\n");
    }
    for camera in cameras {
        out.push_str("\t<camera>\n");
        localized(&mut out, "maker", &camera.maker);
        localized(&mut out, "model", &camera.model);
        localized(&mut out, "variant", &camera.variant);
        text(
            &mut out,
            "mount",
            camera.mount.as_deref().unwrap_or("(null)"),
        );
        writeln!(
            &mut out,
            "\t\t<cropfactor>{}</cropfactor>",
            General(camera.crop_factor)
        )
        .unwrap();
        out.push_str("\t</camera>\n\n");
    }
    for lens in lenses {
        save_lens(&mut out, lens);
    }
    out.push_str("</lensdatabase>\n");
    out
}
