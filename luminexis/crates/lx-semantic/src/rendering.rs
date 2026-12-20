//! Native parameter metadata for the darktable rendering characters.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum RenderingCharacter {
    AgX,
    #[default]
    Sigmoid,
    Filmic,
    BaseCurve,
}

use RenderingCharacter::*;

impl RenderingCharacter {
    pub const ALL: [Self; 4] = [AgX, Sigmoid, Filmic, BaseCurve];

    pub const fn module(self) -> &'static str {
        match self {
            AgX => "agx",
            Sigmoid => "sigmoid",
            Filmic => "filmicrgb",
            BaseCurve => "basecurve",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            AgX => "AgX",
            Sigmoid => "Sigmoid",
            Filmic => "Filmic rgb",
            BaseCurve => "Base curve",
        }
    }

    pub fn params(self) -> &'static [RenderingParam] {
        match self {
            AgX => &AGX,
            Sigmoid => &SIGMOID,
            Filmic => &FILMIC,
            BaseCurve => &BASE_CURVE,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct RenderingParam {
    pub key: &'static str,
    pub character: RenderingCharacter,
    pub field: &'static str,
    pub label: &'static str,
    pub min: f64,
    pub max: f64,
    /// Source default. The reset value is captured from the loaded module.
    pub neutral: f64,
    pub units: &'static str,
    pub display_factor: f64,
    pub step: f64,
    pub choices: &'static [&'static str],
}

macro_rules! param {
    ($character:ident, $key:literal, $field:literal, $label:literal,
        $min:expr, $max:expr, $neutral:expr, $unit:literal, $factor:expr, $step:expr) => {
        RenderingParam {
            key: concat!("rendering.", $key, ".", $field),
            character: $character,
            field: $field,
            label: $label,
            min: $min,
            max: $max,
            neutral: $neutral,
            units: $unit,
            display_factor: $factor,
            step: $step,
            choices: &[],
        }
    };
}

const DEGREES: f64 = 180.0 / std::f64::consts::PI;

macro_rules! sigmoid {
    ($field:literal, $label:literal, $min:expr, $max:expr, $neutral:expr,
        $unit:literal, $factor:expr, $step:expr) => {
        param!(Sigmoid, "sigmoid", $field, $label, $min, $max, $neutral, $unit, $factor, $step)
    };
}

// sigmoid.c:39-73, 864-975. Order matches gui_init, including the sections:
// look and color handling (0..4), primaries (4..12), display luminance (12..14).
// Steps follow Bauhaus' native-range stepping (bauhaus.c:3241-3273).
pub static SIGMOID: [RenderingParam; 14] = [
    sigmoid!("middle_grey_contrast", "Contrast", 0.1, 10.0, 1.5, "", 1.0, 0.1),
    sigmoid!("contrast_skewness", "Skew", -1.0, 1.0, 0.0, "", 1.0, 0.01),
    RenderingParam {
        choices: &["Per channel", "RGB ratio"],
        ..sigmoid!("color_processing", "Color processing", 0.0, 1.0, 0.0, "", 1.0, 1.0)
    },
    sigmoid!("hue_preservation", "Preserve hue", 0.0, 100.0, 100.0, "%", 1.0, 1.0),
    RenderingParam {
        choices: &["Working profile", "Rec2020", "Display P3", "Adobe RGB (compatible)", "sRGB"],
        ..sigmoid!("base_primaries", "Base primaries", 0.0, 4.0, 0.0, "", 1.0, 1.0)
    },
    sigmoid!("red_inset", "Red attenuation", 0.0, 0.99, 0.0, "%", 100.0, 0.005),
    sigmoid!("red_rotation", "Red rotation", -0.4, 0.4, 0.0, "°", DEGREES, 0.1 / DEGREES),
    sigmoid!("green_inset", "Green attenuation", 0.0, 0.99, 0.0, "%", 100.0, 0.005),
    sigmoid!("green_rotation", "Green rotation", -0.4, 0.4, 0.0, "°", DEGREES, 0.1 / DEGREES),
    sigmoid!("blue_inset", "Blue attenuation", 0.0, 0.99, 0.0, "%", 100.0, 0.005),
    sigmoid!("blue_rotation", "Blue rotation", -0.4, 0.4, 0.0, "°", DEGREES, 0.1 / DEGREES),
    sigmoid!("purity", "Recover purity", 0.0, 1.0, 0.0, "%", 100.0, 0.01),
    sigmoid!("display_black_target", "Target black", 0.0, 15.0, 0.0152, "%", 1.0, 0.1),
    sigmoid!("display_white_target", "Target white", 20.0, 1600.0, 100.0, "%", 1.0, 1.0),
];

// Base curve's nested arrays are native curve data. Keep them opaque in the
// bridge until the curve editor is built. Its defaults can be camera-specific
// (basecurve.c:489-525), so switching never rewrites the arrays.
pub const BASE_CURVE_ARRAYS: [&str; 3] = ["basecurve", "basecurve_nodes", "basecurve_type"];

static BASE_CURVE: [RenderingParam; 4] = [
    RenderingParam {
        choices: &["None", "Two exposures", "Three exposures"],
        ..param!(BaseCurve, "basecurve", "exposure_fusion", "Fusion", 0.0, 2.0, 0.0, "", 1.0, 1.0)
    },
    param!(BaseCurve, "basecurve", "exposure_stops", "Exposure shift", 0.01, 4.0, 1.0, "EV", 1.0, 0.05),
    param!(BaseCurve, "basecurve", "exposure_bias", "Exposure bias", -1.0, 1.0, 1.0, "", 1.0, 0.01),
    RenderingParam {
        choices: &["None", "Luminance", "Max RGB", "Average RGB", "Sum RGB", "Norm RGB", "Basic power"],
        ..param!(BaseCurve, "basecurve", "preserve_colors", "Preserve colors", 0.0, 6.0, 1.0, "", 1.0, 1.0)
    },
];

// agx.c:98-154. Steps follow Bauhaus' native-range stepping.
static AGX: [RenderingParam; 36] = [
    param!(AgX, "agx", "look_lift", "Lift", -1.0, 1.0, 0.0, "", 1.0, 0.01),
    param!(AgX, "agx", "look_slope", "Slope", 0.0, 10.0, 1.0, "", 1.0, 0.1),
    param!(AgX, "agx", "look_brightness", "Brightness", 0.0, 100.0, 1.0, "", 1.0, 1.0),
    param!(AgX, "agx", "look_saturation", "Saturation", 0.0, 10.0, 1.0, "%", 100.0, 0.1),
    param!(AgX, "agx", "look_original_hue_mix_ratio", "Preserve hue", 0.0, 1.0, 0.6, "%", 100.0, 0.01),
    param!(AgX, "agx", "range_black_relative_ev", "Black relative exposure", -20.0, -0.1, -10.0, "EV", 1.0, 0.1),
    param!(AgX, "agx", "range_white_relative_ev", "White relative exposure", 0.1, 20.0, 6.5, "EV", 1.0, 0.1),
    param!(AgX, "agx", "dynamic_range_scaling", "Dynamic range scaling", -0.5, 2.0, 0.1, "%", 100.0, 0.01),
    // Its native fraction is displayed in EV using the current black point
    // and dynamic range (agx.c:1005-1012). 16.5 EV is the default span.
    param!(AgX, "agx", "curve_pivot_x", "Pivot relative exposure", 0.0, 1.0, 0.606060606061, "EV", 16.5, 0.1 / 16.5),
    param!(AgX, "agx", "curve_pivot_y_linear_output", "Pivot target output", 0.0, 1.0, 0.18, "%", 100.0, 0.01),
    param!(AgX, "agx", "curve_contrast_around_pivot", "Contrast", 0.1, 10.0, 3.0, "", 1.0, 0.1),
    param!(AgX, "agx", "curve_linear_ratio_below_pivot", "Toe start", 0.0, 1.0, 0.0, "%", 100.0, 0.01),
    param!(AgX, "agx", "curve_linear_ratio_above_pivot", "Shoulder start", 0.0, 1.0, 0.0, "%", 100.0, 0.01),
    param!(AgX, "agx", "curve_toe_power", "Toe power", 0.0, 10.0, 1.5, "", 1.0, 0.1),
    param!(AgX, "agx", "curve_shoulder_power", "Shoulder power", 0.0, 10.0, 3.3, "", 1.0, 0.1),
    param!(AgX, "agx", "curve_gamma", "Curve y gamma", 0.01, 100.0, 2.2, "", 1.0, 1.0),
    RenderingParam { choices: &["Off", "On"], ..param!(AgX, "agx", "auto_gamma", "Keep the pivot on the diagonal", 0.0, 1.0, 0.0, "", 1.0, 1.0) },
    param!(AgX, "agx", "curve_target_display_black_ratio", "Target black", 0.0, 0.15, 0.0, "%", 100.0, 0.001),
    param!(AgX, "agx", "curve_target_display_white_ratio", "Target white", 0.2, 1.0, 1.0, "%", 100.0, 0.01),
    RenderingParam { choices: &["Export profile", "Working profile", "Rec2020", "Display P3", "Adobe RGB (compatible)", "sRGB"], ..param!(AgX, "agx", "base_primaries", "Base primaries", 0.0, 5.0, 2.0, "", 1.0, 1.0) },
    RenderingParam { choices: &["Off", "On"], ..param!(AgX, "agx", "disable_primaries_adjustments", "Disable adjustments", 0.0, 1.0, 0.0, "", 1.0, 1.0) },
    param!(AgX, "agx", "red_inset", "Red attenuation", 0.0, 0.99, 0.0, "%", 100.0, 0.01),
    param!(AgX, "agx", "red_rotation", "Red rotation", -0.5236, 0.5236, 0.0, "°", DEGREES, 0.1 / DEGREES),
    param!(AgX, "agx", "green_inset", "Green attenuation", 0.0, 0.99, 0.0, "%", 100.0, 0.01),
    param!(AgX, "agx", "green_rotation", "Green rotation", -0.5236, 0.5236, 0.0, "°", DEGREES, 0.1 / DEGREES),
    param!(AgX, "agx", "blue_inset", "Blue attenuation", 0.0, 0.99, 0.0, "%", 100.0, 0.01),
    param!(AgX, "agx", "blue_rotation", "Blue rotation", -0.5236, 0.5236, 0.0, "°", DEGREES, 0.1 / DEGREES),
    param!(AgX, "agx", "master_outset_ratio", "Master purity boost", 0.0, 2.0, 1.0, "%", 100.0, 0.01),
    param!(AgX, "agx", "master_unrotation_ratio", "Master rotation reversal", 0.0, 2.0, 1.0, "%", 100.0, 0.01),
    param!(AgX, "agx", "red_outset", "Red purity boost", 0.0, 0.99, 0.0, "%", 100.0, 0.01),
    param!(AgX, "agx", "red_unrotation", "Red reverse rotation", -0.5236, 0.5236, 0.0, "°", DEGREES, 0.1 / DEGREES),
    param!(AgX, "agx", "green_outset", "Green purity boost", 0.0, 0.99, 0.0, "%", 100.0, 0.01),
    param!(AgX, "agx", "green_unrotation", "Green reverse rotation", -0.5236, 0.5236, 0.0, "°", DEGREES, 0.1 / DEGREES),
    param!(AgX, "agx", "blue_outset", "Blue purity boost", 0.0, 0.99, 0.0, "%", 100.0, 0.01),
    param!(AgX, "agx", "blue_unrotation", "Blue reverse rotation", -0.5236, 0.5236, 0.0, "°", DEGREES, 0.1 / DEGREES),
    RenderingParam { choices: &["Off", "On"], ..param!(AgX, "agx", "completely_reverse_primaries", "Reverse all", 0.0, 1.0, 0.0, "", 1.0, 1.0) },
];

// filmicrgb.c:167-198. Steps follow Bauhaus' native-range stepping.
static FILMIC: [RenderingParam; 29] = [
    param!(Filmic, "filmicrgb", "grey_point_source", "Middle gray luminance", 0.0, 100.0, 18.45, "%", 1.0, 1.0),
    param!(Filmic, "filmicrgb", "black_point_source", "Black relative exposure", -16.0, -0.1, -8.0, "EV", 1.0, 0.1),
    param!(Filmic, "filmicrgb", "white_point_source", "White relative exposure", 0.1, 16.0, 4.0, "EV", 1.0, 0.1),
    param!(Filmic, "filmicrgb", "reconstruct_threshold", "Threshold", -6.0, 6.0, 0.0, "EV", 1.0, 0.05),
    param!(Filmic, "filmicrgb", "reconstruct_feather", "Transition", 0.25, 6.0, 3.0, "EV", 1.0, 0.05),
    param!(Filmic, "filmicrgb", "reconstruct_bloom_vs_details", "Bloom ↔ reconstruct", -100.0, 100.0, 100.0, "%", 1.0, 1.0),
    param!(Filmic, "filmicrgb", "reconstruct_grey_vs_color", "Gray ↔ colorful details", -100.0, 100.0, 100.0, "%", 1.0, 1.0),
    param!(Filmic, "filmicrgb", "reconstruct_structure_vs_texture", "Structure ↔ texture", -100.0, 100.0, 0.0, "%", 1.0, 1.0),
    param!(Filmic, "filmicrgb", "security_factor", "Dynamic range scaling", -50.0, 200.0, 0.0, "%", 1.0, 1.0),
    param!(Filmic, "filmicrgb", "grey_point_target", "Target middle gray", 1.0, 50.0, 18.45, "%", 1.0, 0.5),
    param!(Filmic, "filmicrgb", "black_point_target", "Target black luminance", 0.0, 20.0, 0.01517634, "%", 1.0, 0.1),
    param!(Filmic, "filmicrgb", "white_point_target", "Target white luminance", 0.0, 1600.0, 100.0, "%", 1.0, 1.0),
    param!(Filmic, "filmicrgb", "output_power", "Hardness", 1.0, 10.0, 4.0, "", 1.0, 0.1),
    param!(Filmic, "filmicrgb", "latitude", "Linear region", 0.01, 99.0, 0.01, "%", 1.0, 1.0),
    param!(Filmic, "filmicrgb", "contrast", "Contrast", 0.0, 5.0, 1.0, "", 1.0, 0.05),
    param!(Filmic, "filmicrgb", "saturation", "Extreme luminance saturation", -200.0, 200.0, 0.0, "%", 1.0, 1.0),
    param!(Filmic, "filmicrgb", "balance", "Shadows ↔ highlights balance", -50.0, 50.0, 0.0, "%", 1.0, 0.5),
    param!(Filmic, "filmicrgb", "noise_level", "Add noise in highlights", 0.0, 6.0, 0.2, "", 1.0, 0.05),
    RenderingParam { choices: &["None", "Max RGB", "Luminance Y", "RGB power norm", "RGB euclidean norm (legacy)", "RGB euclidean norm"], ..param!(Filmic, "filmicrgb", "preserve_color", "Preserve chrominance", 0.0, 5.0, 3.0, "", 1.0, 1.0) },
    RenderingParam { choices: &["v3", "v4", "v5", "v6", "v7"], ..param!(Filmic, "filmicrgb", "version", "Color science", 0.0, 4.0, 4.0, "", 1.0, 1.0) },
    RenderingParam { choices: &["Off", "On"], ..param!(Filmic, "filmicrgb", "auto_hardness", "Auto adjust hardness", 0.0, 1.0, 1.0, "", 1.0, 1.0) },
    RenderingParam { choices: &["Off", "On"], ..param!(Filmic, "filmicrgb", "custom_grey", "Use custom middle-gray values", 0.0, 1.0, 0.0, "", 1.0, 1.0) },
    param!(Filmic, "filmicrgb", "high_quality_reconstruction", "Iterations of high-quality reconstruction", 0.0, 10.0, 1.0, "", 1.0, 1.0),
    RenderingParam { choices: &["Uniform", "Gaussian", "Poissonian"], ..param!(Filmic, "filmicrgb", "noise_distribution", "Type of noise", 0.0, 2.0, 1.0, "", 1.0, 1.0) },
    RenderingParam { choices: &["Hard", "Soft", "Safe"], ..param!(Filmic, "filmicrgb", "shadows", "Contrast in shadows", 0.0, 2.0, 0.0, "", 1.0, 1.0) },
    RenderingParam { choices: &["Hard", "Soft", "Safe"], ..param!(Filmic, "filmicrgb", "highlights", "Contrast in highlights", 0.0, 2.0, 0.0, "", 1.0, 1.0) },
    RenderingParam { choices: &["Off", "On"], ..param!(Filmic, "filmicrgb", "compensate_icc_black", "Compensate output ICC profile black point", 0.0, 1.0, 0.0, "", 1.0, 1.0) },
    RenderingParam { choices: &["v1", "v2", "v3"], ..param!(Filmic, "filmicrgb", "spline_version", "Spline handling", 0.0, 2.0, 2.0, "", 1.0, 1.0) },
    RenderingParam { choices: &["Off", "On"], ..param!(Filmic, "filmicrgb", "enable_highlight_reconstruction", "Enable highlight reconstruction", 0.0, 1.0, 0.0, "", 1.0, 1.0) },
];
