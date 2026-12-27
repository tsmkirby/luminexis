use super::word;

/// Color Balance settings, and our own Vibrance and Saturation. Those two
/// sliders are stored in Color Balance's fields of the same names, but
/// `lx-vibrance` replaces darktable's formulas for them (P8-33).
pub(super) fn color_balance(bytes: &[u8]) -> Result<(lx_op_colorbalancergb::Params, lx_vibrance::Controls), String> {
    let mut params = color_balance_fields(bytes)?;
    let controls = lx_vibrance::Controls {
        vibrance: std::mem::take(&mut params.vibrance),
        saturation: std::mem::take(&mut params.saturation_global),
    };
    Ok((params, controls))
}

fn color_balance_fields(bytes: &[u8]) -> Result<lx_op_colorbalancergb::Params, String> {
    let bytes: &[u8; 132] = bytes
        .try_into()
        .map_err(|_| "invalid colorbalancergb v5 parameters")?;
    let float = |index: usize| f32::from_bits(word(bytes, index * 4));
    Ok(lx_op_colorbalancergb::Params {
        shadows_Y: float(0),
        shadows_C: float(1),
        shadows_H: float(2),
        midtones_Y: float(3),
        midtones_C: float(4),
        midtones_H: float(5),
        highlights_Y: float(6),
        highlights_C: float(7),
        highlights_H: float(8),
        global_Y: float(9),
        global_C: float(10),
        global_H: float(11),
        shadows_weight: float(12),
        white_fulcrum: float(13),
        highlights_weight: float(14),
        chroma_shadows: float(15),
        chroma_highlights: float(16),
        chroma_global: float(17),
        chroma_midtones: float(18),
        saturation_global: float(19),
        saturation_highlights: float(20),
        saturation_midtones: float(21),
        saturation_shadows: float(22),
        hue_angle: float(23),
        brilliance_global: float(24),
        brilliance_highlights: float(25),
        brilliance_midtones: float(26),
        brilliance_shadows: float(27),
        mask_grey_fulcrum: float(28),
        vibrance: float(29),
        grey_fulcrum: float(30),
        contrast: float(31),
        saturation_formula: match word(bytes, 128) {
            0 => lx_op_colorbalancergb::SaturationFormula::JzAzBz,
            1 => lx_op_colorbalancergb::SaturationFormula::DtUcs,
            _ => return Err("invalid colorbalancergb saturation formula".into()),
        },
    })
}

pub(super) fn agx(bytes: &[u8]) -> Result<lx_op_agx::Params, String> {
    let bytes: &[u8; 144] = bytes.try_into().map_err(|_| "invalid agx v7 parameters")?;
    let float = |index: usize| f32::from_bits(word(bytes, index * 4));
    Ok(lx_op_agx::Params {
        look_lift: float(0),
        look_slope: float(1),
        look_brightness: float(2),
        look_saturation: float(3),
        look_original_hue_mix_ratio: float(4),
        range_black_relative_ev: float(5),
        range_white_relative_ev: float(6),
        dynamic_range_scaling: float(7),
        curve_pivot_x: float(8),
        curve_pivot_y_linear_output: float(9),
        curve_contrast_around_pivot: float(10),
        curve_linear_ratio_below_pivot: float(11),
        curve_linear_ratio_above_pivot: float(12),
        curve_toe_power: float(13),
        curve_shoulder_power: float(14),
        curve_gamma: float(15),
        auto_gamma: word(bytes, 64) as i32,
        curve_target_display_black_ratio: float(17),
        curve_target_display_white_ratio: float(18),
        base_primaries: word(bytes, 76) as i32,
        disable_primaries_adjustments: word(bytes, 80) as i32,
        red_inset: float(21),
        red_rotation: float(22),
        green_inset: float(23),
        green_rotation: float(24),
        blue_inset: float(25),
        blue_rotation: float(26),
        master_outset_ratio: float(27),
        master_unrotation_ratio: float(28),
        red_outset: float(29),
        red_unrotation: float(30),
        green_outset: float(31),
        green_unrotation: float(32),
        blue_outset: float(33),
        blue_unrotation: float(34),
        completely_reverse_primaries: word(bytes, 140) as i32,
    })
}

pub(super) fn color_equalizer(bytes: &[u8]) -> Result<lx_op_colorequal::Params, String> {
    let bytes: &[u8; 128] = bytes
        .try_into()
        .map_err(|_| "invalid colorequal v4 parameters")?;
    let float = |index: usize| f32::from_bits(word(bytes, index * 4));
    Ok(lx_op_colorequal::Params {
        threshold: float(0),
        smoothing_hue: float(1),
        contrast: float(2),
        white_level: float(3),
        chroma_size: float(4),
        param_size: float(5),
        use_filter: word(bytes, 24) as i32,
        saturation: std::array::from_fn(|i| float(7 + i)),
        hue: std::array::from_fn(|i| float(15 + i)),
        brightness: std::array::from_fn(|i| float(23 + i)),
        hue_shift: float(31),
    })
}

pub(super) fn filmic(bytes: &[u8]) -> Result<lx_op_filmicrgb::Params, String> {
    let bytes: &[u8; 116] = bytes
        .try_into()
        .map_err(|_| "invalid filmicrgb parameters")?;
    let float = |index: usize| f32::from_bits(word(bytes, index * 4));
    Ok(lx_op_filmicrgb::Params {
        grey_point_source: float(0),
        black_point_source: float(1),
        white_point_source: float(2),
        reconstruct_threshold: float(3),
        reconstruct_feather: float(4),
        reconstruct_bloom_vs_details: float(5),
        reconstruct_grey_vs_color: float(6),
        reconstruct_structure_vs_texture: float(7),
        security_factor: float(8),
        grey_point_target: float(9),
        black_point_target: float(10),
        white_point_target: float(11),
        output_power: float(12),
        latitude: float(13),
        contrast: float(14),
        saturation: float(15),
        balance: float(16),
        noise_level: float(17),
        preserve_color: word(bytes, 72) as i32,
        version: word(bytes, 76) as i32,
        auto_hardness: word(bytes, 80) as i32,
        custom_grey: word(bytes, 84) as i32,
        high_quality_reconstruction: word(bytes, 88) as i32,
        noise_distribution: word(bytes, 92) as i32,
        shadows: word(bytes, 96) as i32,
        highlights: word(bytes, 100) as i32,
        compensate_icc_black: word(bytes, 104) as i32,
        spline_version: word(bytes, 108) as i32,
        enable_highlight_reconstruction: word(bytes, 112) as i32,
    })
}

pub(super) fn rgbcurve(bytes: &[u8]) -> Result<lx_op_rgbcurve::Params, String> {
    use lx_op_rgbcurve::{Autoscale, CurveType, MAX_NODES, Node, Params, PreserveColors};
    let bytes: &[u8; 516] = bytes
        .try_into()
        .map_err(|_| "invalid rgbcurve v1 parameters")?;
    let code = |offset| word(bytes, offset) as usize;
    let counts = std::array::from_fn(|channel| code(480 + channel * 4) as i32);
    if counts.iter().any(|&n| !(2..=MAX_NODES as i32).contains(&n)) {
        return Err("invalid rgbcurve node count".into());
    }
    // See darktable common/curve_tools.h for the history tags.
    let types = [
        CurveType::CubicSpline,
        CurveType::Centripetal,
        CurveType::MonotoneHermite,
    ];
    let mut curve_type = [CurveType::MonotoneHermite; 3];
    for (channel, kind) in curve_type.iter_mut().enumerate() {
        *kind = *types
            .get(code(492 + channel * 4))
            .ok_or("invalid rgbcurve curve type")?;
    }
    let curve_autoscale = match code(504) {
        0 => Autoscale::AutomaticRgb,
        1 => Autoscale::ManualRgb,
        _ => return Err("invalid rgbcurve autoscale".into()),
    };
    let preserve_colors = [
        PreserveColors::None,
        PreserveColors::Luminance,
        PreserveColors::Max,
        PreserveColors::Average,
        PreserveColors::Sum,
        PreserveColors::Norm,
        PreserveColors::Power,
    ];
    Ok(Params {
        curve_nodes: std::array::from_fn(|channel| {
            std::array::from_fn(|node| {
                let offset = (channel * MAX_NODES + node) * 8;
                Node {
                    x: f32::from_bits(word(bytes, offset)),
                    y: f32::from_bits(word(bytes, offset + 4)),
                }
            })
        }),
        curve_num_nodes: counts,
        curve_type,
        curve_autoscale,
        compensate_middle_grey: code(508) != 0,
        preserve_colors: *preserve_colors
            .get(code(512))
            .ok_or("invalid rgbcurve color preservation")?,
    })
}

pub(super) fn basecurve(bytes: &[u8]) -> Result<lx_op_basecurve::Params, String> {
    use lx_op_basecurve::{MAXNODES, Node, Params};
    let bytes: &[u8; 520] = bytes
        .try_into()
        .map_err(|_| "invalid basecurve v6 parameters")?;
    let float = |offset| f32::from_bits(word(bytes, offset));
    let nodes = std::array::from_fn(|channel| word(bytes, 480 + channel * 4) as i32);
    if !(2..=MAXNODES as i32).contains(&nodes[0]) {
        return Err("invalid basecurve node count".into());
    }
    Ok(Params {
        basecurve: std::array::from_fn(|channel| {
            std::array::from_fn(|node| {
                let offset = (channel * MAXNODES + node) * 8;
                Node {
                    x: float(offset),
                    y: float(offset + 4),
                }
            })
        }),
        basecurve_nodes: nodes,
        basecurve_type: std::array::from_fn(|channel| word(bytes, 492 + channel * 4) as i32),
        exposure_fusion: word(bytes, 504) as i32,
        exposure_stops: float(508),
        exposure_bias: float(512),
        preserve_colors: word(bytes, 516) as i32,
    })
}
pub(super) fn local_contrast(bytes: &[u8]) -> Result<lx_op_bilat::Params, String> {
    use lx_op_bilat::{Mode, Params};
    let bytes: &[u8; 20] = bytes.try_into().map_err(|_| "invalid local contrast parameters")?;
    let word = |offset| u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap());
    let value = |offset| f32::from_bits(word(offset));
    let mode = match word(0) {
        0 => Mode::Bilateral,
        1 => Mode::LocalLaplacian,
        _ => return Err("invalid local contrast mode".into()),
    };
    Ok(Params { mode, sigma_r: value(4), sigma_s: value(8), detail: value(12), midtone: value(16) })
}
