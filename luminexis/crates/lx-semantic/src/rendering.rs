//! Native parameter metadata for the darktable rendering characters.
//!
//! The tables are the panel: order, labels, ranges, units and grouping follow each
//! module's `gui_init` (`agx.c:2449`, `filmicrgb.c:4338`, `basecurve.c:2077`,
//! `sigmoid.c:887`). A parameter whose `section` is `None` is not built by
//! `gui_init`; it stays in the table because the history still owns the field.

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

    /// The parameter with this history field name, when the table owns it.
    pub fn param(self, field: &str) -> Option<&'static RenderingParam> {
        self.params().iter().find(|p| p.field == field)
    }

    /// The parameters the module's `gui_init` builds a control for.
    pub fn visible_params(self) -> impl Iterator<Item = &'static RenderingParam> {
        self.params().iter().filter(|p| p.section.is_some())
    }

    /// AgX shows its pivot in EV against the black point and the current range.
    pub fn range_param(self, field: &str) -> Option<&'static RenderingParam> {
        (self == AgX).then(|| self.param(field)).flatten()
    }

    /// Section labels in table order, headers included.
    pub fn sections(self) -> Vec<&'static str> {
        let mut out: Vec<&'static str> = Vec::new();
        for p in self.params() {
            if let Some(section) = p.section
                && !out.contains(&section)
            {
                out.push(section);
            }
        }
        out
    }
}

#[derive(Clone, Copy, Debug)]
pub struct RenderingParam {
    pub key: &'static str,
    pub character: RenderingCharacter,
    pub field: &'static str,
    pub label: &'static str,
    /// `gui_init` section. `None` means the module's GUI does not build a control.
    pub section: Option<&'static str>,
    /// Shown only when another field of the same module is on (`true`) or off.
    /// Mirrors `gui_changed`'s `gtk_widget_set_visible`/`set_sensitive` calls.
    pub gate: Option<(&'static str, bool)>,
    pub min: f64,
    pub max: f64,
    /// Source default. The reset value is captured from the loaded module.
    pub neutral: f64,
    pub units: &'static str,
    /// Display = native * display_factor + display_offset, unless the character
    /// overrides it (AgX's pivot is shown in EV against the current range).
    pub display_factor: f64,
    pub display_offset: f64,
    pub step: f64,
    pub choices: &'static [&'static str],
}

impl RenderingParam {
    /// Whether `gui_changed` would show this control for the given value of its
    /// gate field. A control with no gate is always shown.
    pub fn visible(&self, value: impl Fn(&str) -> f64) -> bool {
        self.gate.is_none_or(|(field, on)| (value(field) != 0.0) == on)
    }
}

macro_rules! param {
    ($character:ident, $section:literal, $key:literal, $field:literal, $label:literal,
        $min:expr, $max:expr, $neutral:expr, $unit:literal, $factor:expr, $step:expr) => {
        RenderingParam {
            key: concat!("rendering.", $key, ".", $field),
            character: $character,
            field: $field,
            label: $label,
            section: Some($section),
            gate: None,
            min: $min,
            max: $max,
            neutral: $neutral,
            units: $unit,
            display_factor: $factor,
            display_offset: 0.0,
            step: $step,
            choices: &[],
        }
    };
}

/// A control `gui_changed` hides or disables unless `field` is on (`on` = true)
/// or off (`on` = false).
macro_rules! gated {
    ($base:expr, $field:literal, $on:expr) => {
        RenderingParam { gate: Some(($field, $on)), ..$base }
    };
}

/// A field the module's `gui_init` never builds (legacy or migration only).
macro_rules! legacy_param {
    ($character:ident, $key:literal, $field:literal, $label:literal,
        $min:expr, $max:expr, $neutral:expr, $unit:literal, $factor:expr, $step:expr) => {
        RenderingParam {
            section: None,
            gate: None,
            ..param!($character, "", $key, $field, $label, $min, $max, $neutral, $unit, $factor, $step)
        }
    };
}

const DEGREES: f64 = 180.0 / std::f64::consts::PI;

macro_rules! sigmoid {
    ($section:literal, $field:literal, $label:literal, $min:expr, $max:expr, $neutral:expr,
        $unit:literal, $factor:expr, $step:expr) => {
        param!(Sigmoid, $section, "sigmoid", $field, $label, $min, $max, $neutral, $unit, $factor, $step)
    };
}

// sigmoid.c:39-73, 887-973. `gui_init` order: look and colour handling, then the
// primaries section, then display luminance.
pub static SIGMOID: [RenderingParam; 14] = [
    sigmoid!("Look", "middle_grey_contrast", "Contrast", 0.1, 10.0, 1.5, "", 1.0, 0.1),
    sigmoid!("Look", "contrast_skewness", "Skew", -1.0, 1.0, 0.0, "", 1.0, 0.01),
    RenderingParam {
        choices: &["Per channel", "RGB ratio"],
        ..sigmoid!("Look", "color_processing", "Color processing", 0.0, 1.0, 0.0, "", 1.0, 1.0)
    },
    sigmoid!("Look", "hue_preservation", "Preserve hue", 0.0, 100.0, 100.0, "%", 1.0, 1.0),
    RenderingParam {
        choices: &["Working profile", "Rec2020", "Display P3", "Adobe RGB (compatible)", "sRGB"],
        ..sigmoid!("Primaries", "base_primaries", "Base primaries", 0.0, 4.0, 0.0, "", 1.0, 1.0)
    },
    sigmoid!("Primaries", "red_inset", "Red attenuation", 0.0, 0.99, 0.0, "%", 100.0, 0.005),
    sigmoid!("Primaries", "red_rotation", "Red rotation", -0.4, 0.4, 0.0, "°", DEGREES, 0.1 / DEGREES),
    sigmoid!("Primaries", "green_inset", "Green attenuation", 0.0, 0.99, 0.0, "%", 100.0, 0.005),
    sigmoid!("Primaries", "green_rotation", "Green rotation", -0.4, 0.4, 0.0, "°", DEGREES, 0.1 / DEGREES),
    sigmoid!("Primaries", "blue_inset", "Blue attenuation", 0.0, 0.99, 0.0, "%", 100.0, 0.005),
    sigmoid!("Primaries", "blue_rotation", "Blue rotation", -0.4, 0.4, 0.0, "°", DEGREES, 0.1 / DEGREES),
    sigmoid!("Primaries", "purity", "Recover purity", 0.0, 1.0, 0.0, "%", 100.0, 0.01),
    sigmoid!("Display luminance", "display_black_target", "Target black", 0.0, 15.0, 0.0152, "%", 1.0, 0.1),
    sigmoid!("Display luminance", "display_white_target", "Target white", 20.0, 1600.0, 100.0, "%", 1.0, 1.0),
];

// Base curve's nested arrays are native curve data. Keep them opaque in the
// panel until the curve editor is built. Its defaults can be camera-specific
// (basecurve.c:489-525), so switching never rewrites the arrays.
pub const BASE_CURVE_ARRAYS: [&str; 3] = ["basecurve", "basecurve_nodes", "basecurve_type"];

// basecurve.c:2077-2139. `gui_init` builds the graph, then preserve colours,
// fusion, exposure shift and bias; the last two appear only with fusion on.
static BASE_CURVE: [RenderingParam; 4] = [
    RenderingParam {
        choices: &["None", "Luminance", "Max RGB", "Average RGB", "Sum RGB", "Norm RGB", "Basic power"],
        ..param!(BaseCurve, "Curve", "basecurve", "preserve_colors", "Preserve colors", 0.0, 6.0, 1.0, "", 1.0, 1.0)
    },
    RenderingParam {
        choices: &["None", "Two exposures", "Three exposures"],
        ..param!(BaseCurve, "Curve", "basecurve", "exposure_fusion", "Fusion", 0.0, 2.0, 0.0, "", 1.0, 1.0)
    },
    // basecurve.c:2108-2122: the two fusion controls appear only with fusion on.
    gated!(param!(BaseCurve, "Curve", "basecurve", "exposure_stops", "Exposure shift", 0.01, 4.0, 1.0, " EV", 1.0, 0.05),
        "exposure_fusion", true),
    gated!(param!(BaseCurve, "Curve", "basecurve", "exposure_bias", "Exposure bias", -1.0, 1.0, 1.0, "", 1.0, 0.01),
        "exposure_fusion", true),
];

// agx.c:98-154, 2449-2483. `gui_init` order: the input exposure range, the basic
// curve, the look, the advanced curve, then the primaries page (before and after
// tone mapping). Steps follow Bauhaus' native-range stepping.
static AGX: [RenderingParam; 36] = [
    param!(AgX, "Input exposure range", "agx", "range_white_relative_ev", "White relative exposure", 0.1, 20.0, 6.5, " EV", 1.0, 0.1),
    param!(AgX, "Input exposure range", "agx", "range_black_relative_ev", "Black relative exposure", -20.0, -0.1, -10.0, " EV", 1.0, 0.1),
    param!(AgX, "Input exposure range", "agx", "dynamic_range_scaling", "Dynamic range scaling", -0.5, 2.0, 0.1, "%", 100.0, 0.01),
    // Native fraction, displayed in EV against the current black point and range
    // (agx.c:1002-1018, 1021-1041).
    param!(AgX, "Basic curve parameters", "agx", "curve_pivot_x", "Pivot relative exposure", 0.0, 1.0, 0.606060606061, " EV", 16.5, 0.1 / 16.5),
    param!(AgX, "Basic curve parameters", "agx", "curve_pivot_y_linear_output", "Pivot target output", 0.0, 1.0, 0.18, "%", 100.0, 0.01),
    param!(AgX, "Basic curve parameters", "agx", "curve_contrast_around_pivot", "Contrast", 0.1, 10.0, 3.0, "", 1.0, 0.1),
    param!(AgX, "Basic curve parameters", "agx", "curve_shoulder_power", "Shoulder power", 0.0, 10.0, 3.3, "", 1.0, 0.1),
    param!(AgX, "Basic curve parameters", "agx", "curve_toe_power", "Toe power", 0.0, 10.0, 1.5, "", 1.0, 0.1),
    param!(AgX, "Look", "agx", "look_slope", "Slope", 0.0, 10.0, 1.0, "", 1.0, 0.1),
    param!(AgX, "Look", "agx", "look_lift", "Lift", -1.0, 1.0, 0.0, "", 1.0, 0.01),
    param!(AgX, "Look", "agx", "look_brightness", "Brightness", 0.0, 100.0, 1.0, "", 1.0, 1.0),
    param!(AgX, "Look", "agx", "look_saturation", "Saturation", 0.0, 10.0, 1.0, "%", 100.0, 0.1),
    param!(AgX, "Look", "agx", "look_original_hue_mix_ratio", "Preserve hue", 0.0, 1.0, 0.6, "%", 100.0, 0.01),
    param!(AgX, "Advanced curve parameters", "agx", "curve_linear_ratio_above_pivot", "Shoulder start", 0.0, 1.0, 0.0, "%", 100.0, 0.01),
    param!(AgX, "Advanced curve parameters", "agx", "curve_target_display_white_ratio", "Target white", 0.2, 1.0, 1.0, "%", 100.0, 0.01),
    param!(AgX, "Advanced curve parameters", "agx", "curve_linear_ratio_below_pivot", "Toe start", 0.0, 1.0, 0.0, "%", 100.0, 0.01),
    param!(AgX, "Advanced curve parameters", "agx", "curve_target_display_black_ratio", "Target black", 0.0, 0.15, 0.0, "%", 100.0, 0.001),
    RenderingParam { choices: &["Off", "On"], ..param!(AgX, "Advanced curve parameters", "agx", "auto_gamma", "Keep the pivot on the diagonal", 0.0, 1.0, 0.0, "", 1.0, 1.0) },
    // agx.c:1743: the gamma slider hides while the pivot is kept on the diagonal.
    gated!(param!(AgX, "Advanced curve parameters", "agx", "curve_gamma", "Curve y gamma", 0.01, 100.0, 2.2, "", 1.0, 1.0), "auto_gamma", false),
    RenderingParam { choices: &["Export profile", "Working profile", "Rec2020", "Display P3", "Adobe RGB (compatible)", "sRGB"], ..param!(AgX, "Primaries", "agx", "base_primaries", "Base primaries", 0.0, 5.0, 2.0, "", 1.0, 1.0) },
    RenderingParam { choices: &["Off", "On"], ..param!(AgX, "Primaries", "agx", "disable_primaries_adjustments", "Disable adjustments", 0.0, 1.0, 0.0, "", 1.0, 1.0) },
    // agx.c:1744: the "before tone mapping" group hides with the adjustments.
    gated!(param!(AgX, "Before tone mapping", "agx", "red_inset", "Red attenuation", 0.0, 0.99, 0.0, "%", 100.0, 0.01), "disable_primaries_adjustments", false),
    gated!(param!(AgX, "Before tone mapping", "agx", "red_rotation", "Red rotation", -0.5236, 0.5236, 0.0, "°", DEGREES, 0.1 / DEGREES), "disable_primaries_adjustments", false),
    gated!(param!(AgX, "Before tone mapping", "agx", "green_inset", "Green attenuation", 0.0, 0.99, 0.0, "%", 100.0, 0.01), "disable_primaries_adjustments", false),
    gated!(param!(AgX, "Before tone mapping", "agx", "green_rotation", "Green rotation", -0.5236, 0.5236, 0.0, "°", DEGREES, 0.1 / DEGREES), "disable_primaries_adjustments", false),
    gated!(param!(AgX, "Before tone mapping", "agx", "blue_inset", "Blue attenuation", 0.0, 0.99, 0.0, "%", 100.0, 0.01), "disable_primaries_adjustments", false),
    gated!(param!(AgX, "Before tone mapping", "agx", "blue_rotation", "Blue rotation", -0.5236, 0.5236, 0.0, "°", DEGREES, 0.1 / DEGREES), "disable_primaries_adjustments", false),
    RenderingParam { choices: &["Off", "On"], ..param!(AgX, "After tone mapping", "agx", "completely_reverse_primaries", "Reverse all", 0.0, 1.0, 0.0, "", 1.0, 1.0) },
    // agx.c:1745: the "after tone mapping" controls hide when reverse-all is on.
    gated!(param!(AgX, "After tone mapping", "agx", "master_outset_ratio", "Master purity boost", 0.0, 2.0, 1.0, "%", 100.0, 0.01), "completely_reverse_primaries", false),
    gated!(param!(AgX, "After tone mapping", "agx", "master_unrotation_ratio", "Master rotation reversal", 0.0, 2.0, 1.0, "%", 100.0, 0.01), "completely_reverse_primaries", false),
    gated!(param!(AgX, "After tone mapping", "agx", "red_outset", "Red purity boost", 0.0, 0.99, 0.0, "%", 100.0, 0.01), "completely_reverse_primaries", false),
    gated!(param!(AgX, "After tone mapping", "agx", "red_unrotation", "Red reverse rotation", -0.5236, 0.5236, 0.0, "°", DEGREES, 0.1 / DEGREES), "completely_reverse_primaries", false),
    gated!(param!(AgX, "After tone mapping", "agx", "green_outset", "Green purity boost", 0.0, 0.99, 0.0, "%", 100.0, 0.01), "completely_reverse_primaries", false),
    gated!(param!(AgX, "After tone mapping", "agx", "green_unrotation", "Green reverse rotation", -0.5236, 0.5236, 0.0, "°", DEGREES, 0.1 / DEGREES), "completely_reverse_primaries", false),
    gated!(param!(AgX, "After tone mapping", "agx", "blue_outset", "Blue purity boost", 0.0, 0.99, 0.0, "%", 100.0, 0.01), "completely_reverse_primaries", false),
    gated!(param!(AgX, "After tone mapping", "agx", "blue_unrotation", "Blue reverse rotation", -0.5236, 0.5236, 0.0, "°", DEGREES, 0.1 / DEGREES), "completely_reverse_primaries", false),
];

// filmicrgb.c:167-198, 4338-4628. `gui_init` order: scene, reconstruct, look,
// display, options. `compensate_icc_black` and `spline_version` are migrated in
// `legacy_params` and have no control in 5.6.2.
static FILMIC: [RenderingParam; 29] = [
    // filmicrgb.c:4667-4671: the middle-gray source hides unless custom grey is on.
    gated!(param!(Filmic, "Scene", "filmicrgb", "grey_point_source", "Middle gray luminance", 0.0, 100.0, 18.45, "%", 1.0, 1.0), "custom_grey", true),
    param!(Filmic, "Scene", "filmicrgb", "white_point_source", "White relative exposure", 0.1, 16.0, 4.0, " EV", 1.0, 0.1),
    param!(Filmic, "Scene", "filmicrgb", "black_point_source", "Black relative exposure", -16.0, -0.1, -8.0, " EV", 1.0, 0.1),
    param!(Filmic, "Scene", "filmicrgb", "security_factor", "Dynamic range scaling", -50.0, 200.0, 0.0, "%", 1.0, 1.0),
    RenderingParam { choices: &["Off", "On"], ..param!(Filmic, "Reconstruct", "filmicrgb", "enable_highlight_reconstruction", "Enable highlight reconstruction", 0.0, 1.0, 0.0, "", 1.0, 1.0) },
    param!(Filmic, "Reconstruct", "filmicrgb", "reconstruct_threshold", "Threshold", -6.0, 6.0, 0.0, " EV", 1.0, 0.05),
    param!(Filmic, "Reconstruct", "filmicrgb", "reconstruct_feather", "Transition", 0.25, 6.0, 3.0, " EV", 1.0, 0.05),
    // filmicrgb.c:4689-4714: the three balances are insensitive without reconstruction.
    gated!(param!(Filmic, "Reconstruct", "filmicrgb", "reconstruct_structure_vs_texture", "Structure ↔ texture", -100.0, 100.0, 0.0, "%", 1.0, 1.0), "enable_highlight_reconstruction", true),
    gated!(param!(Filmic, "Reconstruct", "filmicrgb", "reconstruct_bloom_vs_details", "Bloom ↔ reconstruct", -100.0, 100.0, 100.0, "%", 1.0, 1.0), "enable_highlight_reconstruction", true),
    gated!(param!(Filmic, "Reconstruct", "filmicrgb", "reconstruct_grey_vs_color", "Gray ↔ colorful details", -100.0, 100.0, 100.0, "%", 1.0, 1.0), "enable_highlight_reconstruction", true),
    param!(Filmic, "Look", "filmicrgb", "contrast", "Contrast", 0.0, 5.0, 1.0, "", 1.0, 0.05),
    // filmicrgb.c:4670: the hardness hides while it is computed automatically.
    gated!(param!(Filmic, "Look", "filmicrgb", "output_power", "Hardness", 1.0, 10.0, 4.0, "", 1.0, 0.1), "auto_hardness", false),
    param!(Filmic, "Look", "filmicrgb", "latitude", "Linear region", 0.01, 99.0, 0.01, "%", 1.0, 1.0),
    param!(Filmic, "Look", "filmicrgb", "balance", "Shadows ↔ highlights balance", -50.0, 50.0, 0.0, "%", 1.0, 0.5),
    param!(Filmic, "Look", "filmicrgb", "saturation", "Extreme luminance saturation", -200.0, 200.0, 0.0, "%", 1.0, 1.0),
    param!(Filmic, "Display", "filmicrgb", "black_point_target", "Target black luminance", 0.0, 20.0, 0.01517634, "%", 1.0, 0.1),
    // filmicrgb.c:4666-4669: the target middle gray hides unless custom grey is on.
    gated!(param!(Filmic, "Display", "filmicrgb", "grey_point_target", "Target middle gray", 1.0, 50.0, 18.45, "%", 1.0, 0.5), "custom_grey", true),
    param!(Filmic, "Display", "filmicrgb", "white_point_target", "Target white luminance", 0.0, 1600.0, 100.0, "%", 1.0, 1.0),
    RenderingParam { choices: &["v3", "v4", "v5", "v6", "v7"], ..param!(Filmic, "Options", "filmicrgb", "version", "Color science", 0.0, 4.0, 4.0, "", 1.0, 1.0) },
    // filmicrgb.c:4719-4725: color science v7 keeps saturation itself and hides this.
    gated!(RenderingParam { choices: &["None", "Max RGB", "Luminance Y", "RGB power norm", "RGB euclidean norm (legacy)", "RGB euclidean norm"], ..param!(Filmic, "Options", "filmicrgb", "preserve_color", "Preserve chrominance", 0.0, 5.0, 3.0, "", 1.0, 1.0) }, "version", false),
    RenderingParam { choices: &["Hard", "Soft", "Safe"], ..param!(Filmic, "Options", "filmicrgb", "highlights", "Contrast in highlights", 0.0, 2.0, 0.0, "", 1.0, 1.0) },
    RenderingParam { choices: &["Hard", "Soft", "Safe"], ..param!(Filmic, "Options", "filmicrgb", "shadows", "Contrast in shadows", 0.0, 2.0, 0.0, "", 1.0, 1.0) },
    RenderingParam { choices: &["Off", "On"], ..param!(Filmic, "Options", "filmicrgb", "custom_grey", "Use custom middle-gray values", 0.0, 1.0, 0.0, "", 1.0, 1.0) },
    RenderingParam { choices: &["Off", "On"], ..param!(Filmic, "Options", "filmicrgb", "auto_hardness", "Auto adjust hardness", 0.0, 1.0, 1.0, "", 1.0, 1.0) },
    param!(Filmic, "Options", "filmicrgb", "high_quality_reconstruction", "Iterations of high-quality reconstruction", 0.0, 10.0, 1.0, "", 1.0, 1.0),
    param!(Filmic, "Options", "filmicrgb", "noise_level", "Add noise in highlights", 0.0, 6.0, 0.2, "", 1.0, 0.05),
    RenderingParam { choices: &["Uniform", "Gaussian", "Poissonian"], ..param!(Filmic, "Options", "filmicrgb", "noise_distribution", "Type of noise", 0.0, 2.0, 1.0, "", 1.0, 1.0) },
    legacy_param!(Filmic, "filmicrgb", "compensate_icc_black", "Compensate output ICC profile black point", 0.0, 1.0, 0.0, "", 1.0, 1.0),
    legacy_param!(Filmic, "filmicrgb", "spline_version", "Spline handling", 0.0, 2.0, 2.0, "", 1.0, 1.0),
];

impl RenderingParam {
    pub fn basic(&self) -> bool {
        match self.character {
            AgX => matches!(self.field,"range_white_relative_ev"|"range_black_relative_ev"|"curve_contrast_around_pivot"|"curve_shoulder_power"|"curve_toe_power"|"look_saturation"),
            Filmic => matches!(self.field,"white_point_source"|"black_point_source"|"contrast"|"latitude"|"balance"|"saturation"),
            Sigmoid => self.section == Some("Look"),
            BaseCurve => self.section.is_some(),
        }
    }

    pub fn soft_limits(&self) -> (f64,f64) {
        match self.field {
            "range_white_relative_ev" => (1.,10.),
            "range_black_relative_ev" => (-20.,-1.),
            "dynamic_range_scaling" => (-0.5,0.5),
            "curve_contrast_around_pivot" => (0.1,5.),
            "curve_shoulder_power"|"curve_toe_power"|"curve_gamma" => (1.,5.),
            "look_slope"|"look_brightness"|"look_saturation" => (0.,2.),
            "look_lift" => (-0.5,0.5),
            "curve_target_display_white_ratio" => (0.5,1.),
            "curve_target_display_black_ratio" => (0.,0.025),
            "middle_grey_contrast" => (0.7,3.),
            "red_inset"|"green_inset"|"blue_inset" if self.character==Sigmoid => (0.,0.5),
            "display_black_target" => (0.,1.),
            "display_white_target" => (50.,100.),
            "grey_point_source" => (0.1,36.),
            "white_point_source" => (2.,8.),
            "black_point_source" => (-14.,-3.),
            "security_factor"|"saturation" => (-50.,50.),
            "contrast" => (0.5,3.),
            "latitude" => (0.1,90.),
            "white_point_target" => (0.,100.),
            _ => (self.min,self.max),
        }
    }
}

#[test]
fn mapper_folds_units_and_persistence() {
    use crate::SemanticState;
    let mut state = SemanticState::default();
    for c in RenderingCharacter::ALL {
        state.set_character(c);
        assert!((1..=6).contains(&c.visible_params().filter(|p| p.basic()).count()));
        for p in c.visible_params() {
            let (lo, hi) = p.soft_limits();
            assert!(p.min <= lo && lo < hi && hi <= p.max, "{}",p.key);
            let sample = lo + (hi-lo)*0.4;
            let display = state.rendering_to_display(p,sample);
            assert!((state.rendering_from_display(p,display)-sample).abs()<1e-9);
            state.set_rendering(p,sample);
        }
    }
    let saved = state.encode_edit(None).unwrap();
    let copy = SemanticState::decode_edit(&saved,None).unwrap();
    assert!(state.same_rendering(&copy));
    for c in RenderingCharacter::ALL {
        for p in c.params() { state.reset_rendering(p); }
    }
    state.set_character(Sigmoid);
    assert_eq!(state.rendering_edit_count(),0);
}
