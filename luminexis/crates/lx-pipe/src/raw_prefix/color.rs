use lx_history::{History, Instance};
use lx_op_channelmixerrgb as cat;
use lx_op_colorin::{self as colorin, CommitRequest, MatrixSource, Normalize, ProfileKind};
use lx_op_filmicrgb::color::LIN_REC2020;

use super::{CameraRgb, RawSource, late_white_balance, word};

/// Commit the camera matrix and convert an exposed Bayer frame to packed Lab.
pub fn colorin_lab(
    source: &RawSource,
    history: &History,
    input: &CameraRgb,
) -> Result<Vec<f32>, String> {
    let (piece, correction) = commit_colorin(source, history)?;
    let mut output = vec![0.0; input.pixels.len()];
    if !piece.process(&input.pixels, &mut output, correction) {
        return Err("colorin could not process the camera input profile matrix".into());
    }
    Ok(output)
}

pub(super) fn commit_colorin(
    source: &RawSource,
    history: &History,
) -> Result<(colorin::Piece, [f32; 4]), String> {
    let state = history
        .effective(&Instance::base("colorin"))
        .map_err(|error| error.to_string())?;
    let bytes: &[u8; 1044] = state
        .params
        .as_slice()
        .try_into()
        .map_err(|_| "invalid colorin v7 parameter size")?;
    if !state.enabled {
        return Err("camera RGB requires an enabled colorin instance".into());
    }
    let image = &source.metadata;
    let standard = image
        .standard_camera_matrix
        .map(|m| std::array::from_fn(|i| m[i]));
    let normalize = match word(bytes, 520) {
        0 => Normalize::Off,
        1 => Normalize::Srgb,
        2 => Normalize::AdobeRgb,
        3 => Normalize::LinRec709,
        4 => Normalize::LinRec2020,
        kind => return Err(format!("unsupported colorin normalization {kind}")),
    };
    let work = match word(bytes, 528) {
        1 => ProfileKind::Srgb,
        2 => ProfileKind::AdobeRgb,
        3 => ProfileKind::LinRec709,
        4 => ProfileKind::LinRec2020,
        kind => return Err(format!("unsupported colorin working profile type {kind}")),
    };
    let kind = word(bytes, 0);
    if image.ldr && !image.raw_prepare && kind == ProfileKind::EmbeddedIcc as u32 {
        let data = source.raster_profile.as_ref().ok_or("missing embedded raster profile")?;
        let profile = lx_cms::Profile::from_bytes(data).map_err(|error| error.to_string())?;
        let norm = match normalize {
            Normalize::Off => None,
            _ => return Err("native ICC input normalization is unsupported".into()),
        };
        let piece = colorin::commit_icc(
            &profile, lx_cms::Format::Rgba, norm, lx_cms::Intent::RelativeColorimetric,
            false, false,
        ).map_err(|error| error.to_string())?;
        return Ok((piece, [1.0; 4]));
    }
    let matrix_source = if image.ldr && !image.raw_prepare && kind == ProfileKind::Srgb as u32 {
        MatrixSource::Builtin(ProfileKind::Srgb)
    } else if image.four_bayer && kind == ProfileKind::LinRec2020 as u32 {
        // The four-plane demosaic already applies the CYGM camera matrix.
        MatrixSource::Builtin(ProfileKind::LinRec2020)
    } else {
        let matrix = match kind {
            kind if kind == ProfileKind::EmbeddedMatrix as u32 => image
                .embedded_camera_matrix
                .filter(|matrix| matrix[0].is_finite())
                .or(standard),
            kind if kind == ProfileKind::StandardMatrix as u32 => standard,
            kind => return Err(format!("unsupported native colorin profile type {kind}")),
        }
        .filter(|matrix| matrix[0].is_finite() && matrix.iter().any(|&v| v != 0.0))
        .ok_or("missing camera input profile matrix")?;
        MatrixSource::XyzToCam(matrix)
    };
    let piece = colorin::commit(&CommitRequest {
        source: matrix_source,
        work,
        normalize,
        blue_mapping: word(bytes, 524) != 0,
        matrix_correction_supported: image.matrix_correction,
    });
    let temperature = history
        .effective(&Instance::base("temperature"))
        .map_err(|error| error.to_string())?;
    let late = temperature.enabled
        && word(&temperature.params, 16) as i32 == lx_op_temperature::TEMP_PRESET_D65_LATE;
    let correction = if late {
        let (d65, as_shot) = late_white_balance(source)?;
        std::array::from_fn(|c| (d65[c] / as_shot[c]) as f32)
    } else {
        [1.0; 4]
    };
    Ok((piece, correction))
}

/// Convert Lab to the linear Rec.2020 working profile and run the base CAT.
pub fn camera_adaptation(
    source: &RawSource,
    history: &History,
    lab: &[f32],
    observe_working: impl FnOnce(&[f32]),
) -> Result<Vec<f32>, String> {
    let input = history
        .effective(&Instance::base("colorin"))
        .map_err(|error| error.to_string())?;
    if word(&input.params, 528) != ProfileKind::LinRec2020 as u32 {
        return Err("camera adaptation checkpoint requires linear Rec.2020".into());
    }
    let working = lab_to_working(lab);
    observe_working(&working);
    mix_channels(
        source,
        history,
        &Instance::base("channelmixerrgb"),
        &working,
    )
}

pub(super) fn mix_channels(
    source: &RawSource,
    history: &History,
    instance: &Instance,
    working: &[f32],
) -> Result<Vec<f32>, String> {
    let mut output = vec![0.0; working.len()];
    mix_channels_into(source, history, instance, working, &mut output)?;
    Ok(output)
}

pub(super) fn mix_channels_into(
    source: &RawSource,
    history: &History,
    instance: &Instance,
    working: &[f32],
    output: &mut [f32],
) -> Result<(), String> {
    let (params, context, profiles) = commit_channel_context(source, history, instance)?;
    let piece = cat::commit_params(&params, &context);
    cat::process(&piece, &context, &profiles, working, output).map_err(|error| error.to_string())
}

pub(super) fn commit_channel_context(
    source: &RawSource,
    history: &History,
    instance: &Instance,
) -> Result<(cat::Params, cat::CommitContext, cat::Profiles), String> {
    let state = history
        .effective(instance)
        .map_err(|error| error.to_string())?;
    if !state.enabled {
        return Err("camera adaptation checkpoint requires channelmixerrgb".into());
    }
    let params = cat::Params::from_bytes(&state.params).map_err(|error| error.to_string())?;
    let metadata = &source.metadata;
    let raster = metadata.ldr && !metadata.raw_prepare;
    let (d65, as_shot) = if raster {
        ([1.0; 4], [1.0; 4])
    } else {
        late_white_balance(source)?
    };
    let temperature = history
        .effective(&Instance::base("temperature"))
        .map_err(|error| error.to_string())?;
    let coeffs = if temperature.enabled {
        std::array::from_fn(|c| f32::from_bits(word(&temperature.params, c * 4)))
    } else {
        [1.0; 4]
    };
    let context = cat::CommitContext {
        chroma: cat::Chroma {
            wb_coeffs: coeffs,
            d65_coeffs: d65,
            as_shot,
            late_correction: temperature.enabled
                && word(&temperature.params, 16) as i32 == lx_op_temperature::TEMP_PRESET_D65_LATE,
        },
        image: if raster { None } else { Some(cat::CameraImage {
            wb_coeffs: metadata.camera_white_balance.ok_or("missing camera white balance")?,
            adobe_xyz_to_cam: std::array::from_fn(|r| {
                std::array::from_fn(|c| {
                    metadata.standard_camera_matrix.unwrap_or([f32::NAN; 12])[3 * r + c]
                })
            }),
            d65_color_matrix: metadata.embedded_camera_matrix.unwrap_or([f32::NAN; 9]),
            four_bayer: metadata.four_bayer,
            matrix_correction_supported: metadata.matrix_correction,
        }) },
    };
    let profiles = cat::Profiles {
        rgb_to_xyz: LIN_REC2020.matrix_in,
        xyz_to_rgb: LIN_REC2020.matrix_out,
    };
    Ok((params, context, profiles))
}

pub(super) fn lab_to_working(lab: &[f32]) -> Vec<f32> {
    let mut working = vec![0.0; lab.len()];
    lab_to_working_into(lab, &mut working);
    working
}

pub(super) fn lab_to_working_into(lab: &[f32], working: &mut [f32]) {
    let columns: [[f32; 4]; 3] =
        std::array::from_fn(|c| std::array::from_fn(|r| LIN_REC2020.matrix_out[r][c]));
    lx_par::par_bands_mut(working, 4, 1_024, |i0, band| {
        for (i, rgb) in band.chunks_exact_mut(4).enumerate() {
            let src = &lab[(i0 + i) * 4..(i0 + i) * 4 + 4];
            let pixel = [src[0], src[1], src[2], src[3]];
            let converted =
                lx_op_colorout::lab_to_linear_rgb(pixel, &columns[0], &columns[1], &columns[2]);
            rgb[..3].copy_from_slice(&converted[..3]);
            rgb[3] = src[3];
        }
    });
}
