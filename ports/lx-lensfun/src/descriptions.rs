// Port of Lensfun lens.cpp.
// Copyright (C) 2007 by Andrew Zabolotny
// SPDX-License-Identifier: LGPL-3.0-only

use crate::{CropMode, DistortionModel, LensType, TcaModel, VignettingModel};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Parameter {
    pub name: &'static str,
    pub min: f32,
    pub max: f32,
    pub default: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModelDescription {
    pub name: &'static str,
    pub details: &'static str,
    pub parameters: &'static [Parameter],
}

const fn parameter(name: &'static str, min: f32, max: f32, default: f32) -> Parameter {
    Parameter {
        name,
        min,
        max,
        default,
    }
}

const fn description(
    name: &'static str,
    details: &'static str,
    parameters: &'static [Parameter],
) -> ModelDescription {
    ModelDescription {
        name,
        details,
        parameters,
    }
}

impl DistortionModel {
    pub const fn description(self) -> ModelDescription {
        const POLY3: &[Parameter] = &[parameter("k1", -0.2, 0.2, 0.0)];
        const POLY5: &[Parameter] = &[POLY3[0], parameter("k2", -0.2, 0.2, 0.0)];
        const PTLENS: &[Parameter] = &[
            parameter("a", -0.2, 0.2, 0.0),
            parameter("b", -0.2, 0.2, 0.0),
            parameter("c", -0.2, 0.2, 0.0),
        ];
        match self {
            Self::None => description("None", "No distortion model", &[]),
            Self::Poly3 => description("3rd order polynomial",
                "Rd = Ru * (1 - k1 + k1 * Ru^2)\nRef: http://www.imatest.com/docs/distortion.html", POLY3),
            Self::Poly5 => description("5th order polynomial",
                "Rd = Ru * (1 + k1 * Ru^2 + k2 * Ru^4)\nRef: http://www.imatest.com/docs/distortion.html", POLY5),
            Self::PtLens => description("PanoTools lens model",
                "Rd = Ru * (a * Ru^3 + b * Ru^2 + c * Ru + 1 - (a + b + c))\nRef: http://wiki.panotools.org/Lens_correction_model", PTLENS),
        }
    }
}

impl TcaModel {
    pub const fn description(self) -> ModelDescription {
        const LINEAR: &[Parameter] = &[
            parameter("kr", 0.99, 1.01, 1.0),
            parameter("kb", 0.99, 1.01, 1.0),
        ];
        const POLY3: &[Parameter] = &[
            parameter("vr", 0.99, 1.01, 1.0),
            parameter("vb", 0.99, 1.01, 1.0),
            parameter("cr", -0.01, 0.01, 0.0),
            parameter("cb", -0.01, 0.01, 0.0),
            parameter("br", -0.01, 0.01, 0.0),
            parameter("bb", -0.01, 0.01, 0.0),
        ];
        match self {
            Self::None => description("None", "No transversal chromatic aberration model", &[]),
            Self::Linear => description(
                "Linear",
                "Cd = Cs * k\nRef: http://cipa.icomos.org/fileadmin/papers/Torino2005/403.pdf",
                LINEAR,
            ),
            Self::Poly3 => description(
                "3rd order polynomial",
                "Cd = Cs^3 * b + Cs^2 * c + Cs * v\nRef: http://wiki.panotools.org/Tca_correct",
                POLY3,
            ),
        }
    }
}

impl VignettingModel {
    pub const fn description(self) -> ModelDescription {
        const PA: &[Parameter] = &[
            parameter("k1", -1.0, 2.0, 0.0),
            parameter("k2", -1.0, 2.0, 0.0),
            parameter("k3", -1.0, 2.0, 0.0),
        ];
        match self {
            Self::None => description("None", "No vignetting model", &[]),
            Self::Pa => description(
                "6th order polynomial",
                "Pablo D'Angelo vignetting model\n\
                (which is a more general variant of the cos^4 law):\n\
                Cd = Cs * (1 + k1 * R^2 + k2 * R^4 + k3 * R^6)\n\
                Ref: http://hugin.sourceforge.net/tech/",
                PA,
            ),
        }
    }
}

impl CropMode {
    pub const fn description(self) -> ModelDescription {
        const BOUNDS: &[Parameter] = &[
            parameter("left", -1.0, 1.0, 0.0),
            parameter("right", 0.0, 2.0, 0.0),
            parameter("top", -1.0, 1.0, 0.0),
            parameter("bottom", 0.0, 2.0, 0.0),
        ];
        match self {
            Self::None => description("No crop", "No crop", &[]),
            Self::Rectangle => description("rectangular crop", "Rectangular crop area", BOUNDS),
            Self::Circle => description("circular crop", "Circular crop area", BOUNDS),
        }
    }
}

impl LensType {
    pub const fn description(self) -> ModelDescription {
        const FISHEYE: &str = "Ref: http://wiki.panotools.org/Fisheye_Projection";
        let (name, details) = match self {
            Self::Unknown => ("Unknown", ""),
            Self::Rectilinear => ("Rectilinear", "Ref: http://wiki.panotools.org/Rectilinear_Projection"),
            Self::Fisheye => ("Fish-Eye", FISHEYE),
            Self::Panoramic => ("Panoramic", "Ref: http://wiki.panotools.org/Cylindrical_Projection"),
            Self::Equirectangular => ("Equirectangular", "Ref: http://wiki.panotools.org/Equirectangular_Projection"),
            Self::Orthographic => ("Fisheye, orthographic", FISHEYE),
            Self::Stereographic => ("Fisheye, stereographic", "Ref: http://wiki.panotools.org/Stereographic_Projection"),
            Self::Equisolid => ("Fisheye, equisolid", FISHEYE),
            Self::Thoby => ("Thoby-Fisheye", "Ref: http://groups.google.com/group/hugin-ptx/browse_thread/thread/bd822d178e3e239d"),
        };
        description(name, details, &[])
    }
}
