use crate::{HistoryError, ImageMetadata, ImportedRow, Module, ModuleDefaults, Result};

pub(crate) fn migrate(
    module: &Module,
    row: &ImportedRow,
    defaults: &ModuleDefaults,
    image: &ImageMetadata,
) -> Result<Vec<u8>> {
    let old = row.params.as_slice();
    if old.is_empty() || row.version > module.version {
        return Ok(defaults.params.clone());
    }
    if row.version == module.version && old.len() == module.params_size() {
        return Ok(old.to_vec());
    }
    match (module.operation, row.version, old.len()) {
        // agx.c resets the unreleased v1–6 layouts to the scene-referred defaults.
        ("agx", 1..=6, _) => Ok(module.baseline.params.clone()),
        ("ashift", 1, 16) | ("ashift", 2, 36) | ("ashift", 3, 56) | ("ashift", 4, 60) => {
            Ok(ashift(old, row.version, module.params_size()))
        }
        ("basecurve" | "tonecurve", 1, 52) => Ok(curve_v1(old, module.operation == "tonecurve")),
        ("basecurve", 2, 504) | ("basecurve", 3..=4, 512) | ("basecurve", 5, 516) => {
            let mut new = old.to_vec();
            new.resize(520, 0);
            let missing_v3_exposure = row.version == 3
                && old[504..508] == [0; 4]
                && f32::from_le_bytes(old[508..512].try_into().unwrap()) == 0.0;
            if row.version == 2 || missing_v3_exposure {
                new[508..512].copy_from_slice(&1.0_f32.to_le_bytes());
            }
            if row.version <= 4 {
                new[512..516].copy_from_slice(&1.0_f32.to_le_bytes());
            }
            Ok(new)
        }
        ("channelmixerrgb", 1..=2, 156) => {
            lx_op_channelmixerrgb::legacy_param_bytes(old, row.version)
                .map(|(bytes, _)| bytes.to_vec())
                .map_err(|_| HistoryError::InvalidBlob)
        }
        ("demosaic", 2, 8) | ("demosaic", 3, 20) | ("demosaic", 4, 24) | ("demosaic", 5, 44) => {
            lx_op_demosaic_rcd::legacy_params(old, row.version)
                .map(|(mut params, version)| {
                    if version < 6 {
                        params.cs_iter = 8;
                        params.cs_enabled = false;
                    }
                    params.to_bytes().to_vec()
                })
                .ok_or(HistoryError::InvalidBlob)
        }
        ("highlights", 1, 20) | ("highlights", 2, 24) | ("highlights", 3, 44) => {
            lx_op_highlights::legacy_params(old, row.version)
                .map(|params| params.to_bytes().to_vec())
                .ok_or(HistoryError::InvalidBlob)
        }
        ("toneequal", 1, 64) => lx_op_toneequal::legacy_params(old, row.version)
            .map(|params| params.to_bytes().to_vec())
            .ok_or(HistoryError::InvalidBlob),
        ("colorcontrast", 1, 16)
        | ("diffuse", 1, 56)
        | ("globaltonemap", 1..=2, 12)
        | ("grain", 1, 12)
        | ("hazeremoval", 2, 12)
        | ("monochrome", 1, 12)
        | ("rawprepare", 1, 28) => Ok(append_word(old, 0)),
        ("atrous", 1, 244) => Ok(append_word(old, 1.0_f32.to_bits())),
        ("basicadj", 1, 40) => Ok([&old[..36], &[0; 4], &old[36..]].concat()),
        ("bilat", 1, 12) => Ok(append_word(&[&[0_u8; 4], old].concat(), 0.2_f32.to_bits())),
        ("bilat", 2, 16) => Ok(append_word(old, 0.2_f32.to_bits())),
        ("borders", 1, 20) | ("borders", 2, 112) | ("borders", 3, 116) => {
            Ok(borders(old, row.version))
        }
        ("cacorrect", 1, _) => Ok(append_word(&[0; 4], 1)),
        ("channelmixer", 1, 84) => {
            let mut new = old.to_vec();
            let mono = old
                .as_chunks::<28>()
                .0
                .iter()
                .any(|channel| f32::from_le_bytes(channel[24..28].try_into().unwrap()) != 0.0);
            if mono {
                for channel in new.as_chunks_mut::<28>().0 {
                    channel[12..24].fill(0);
                }
            }
            Ok(append_word(&new, 0))
        }
        ("colorbalance", 1, 48) => Ok([
            &2_i32.to_le_bytes()[..],
            old,
            &1.0_f32.to_le_bytes(),
            &1.0_f32.to_le_bytes(),
            &18.0_f32.to_le_bytes(),
            &1.0_f32.to_le_bytes(),
        ]
        .concat()),
        ("colorbalance", 2, 64) => Ok(append_word(old, 1.0_f32.to_bits())),
        ("clipping", 2..=3, 28) | ("clipping", 4, 76) => Ok(clipping(old, row.version)),
        ("colorin", 1, 104)
        | ("colorin", 2, 108)
        | ("colorin", 3, 112)
        | ("colorin", 4, 116)
        | ("colorin", 5, 220)
        | ("colorin", 6, 1044) => Ok(colorin(old, row.version, image)),
        ("colorout", 2..=3, 316) | ("colorout", 4, 108) => Ok(colorout(old, row.version)),
        ("colorreconstruct", 1, 12) | ("colorreconstruct", 2, 16) => Ok([
            &old[..12],
            &0.66_f32.to_le_bytes(),
            old.get(12..16).unwrap_or(&[0; 4]),
        ]
        .concat()),
        ("colorize", 1, 16) => Ok(append_word(old, 1)),
        ("crop", 1, 24) | ("crop", 2, 28) => {
            let repair = image
                .processed_size
                .map(|[p_width, p_height]| lx_op_crop::RepairImage {
                    p_width,
                    p_height,
                    orientation: image.orientation,
                });
            // v1 appends an aligned flag which v3 only uses for diagnostic logging.
            match lx_op_crop::legacy_params(old, 2, repair.as_ref()) {
                lx_op_crop::Migration::Done { params, .. } => Ok(params.to_bytes().to_vec()),
                lx_op_crop::Migration::Rejected => Err(HistoryError::InvalidBlob),
            }
        }
        ("dither", 1, 32) => Ok(old.to_vec()),
        ("filmic", 1, 52) | ("filmic", 2, 56) => Ok([
            &old[..44],
            &100.0_f32.to_le_bytes(),
            &old[44..52],
            old.get(52..56).unwrap_or(&[0; 4]),
        ]
        .concat()),
        ("hazeremoval", 1, 8) => Ok(append_word(&append_word(old, 1), 0)),
        ("levels", 1, 16) => Ok([
            &[0_u8; 8][..],
            &50.0_f32.to_le_bytes(),
            &100.0_f32.to_le_bytes(),
            &old[..12],
        ]
        .concat()),
        ("lens", 2, 148)
        | ("lens", 3, 300)
        | ("lens", 4..=5, 304)
        | ("lens", 6..=7, 316)
        | ("lens", 8, 332)
        | ("lens", 9, 336) => lx_op_lens::legacy_params(row.version, old)
            .map(|migration| migration.bytes.to_vec())
            .map_err(|_| HistoryError::InvalidBlob),
        ("lowpass", 1, 16) | ("lowpass", 2, 20) | ("lowpass", 3, 24) => {
            let mut new = old[..12].to_vec();
            let radius = f32::from_le_bytes(old[4..8].try_into().unwrap());
            new[4..8].copy_from_slice(&radius.abs().to_le_bytes());
            if row.version == 1 {
                new.extend_from_slice(&0_u32.to_le_bytes());
            }
            new.extend_from_slice(&old[12..old.len().min(20)]);
            new = append_word(&new, u32::from(radius < 0.0));
            new.extend_from_slice(old.get(20..24).unwrap_or(&[0; 4]));
            Ok(new)
        }
        ("lut3d", 1, 520) => {
            let mut new = vec![0; module.params_size()];
            let length = old[..512].iter().position(|&byte| byte == 0).unwrap_or(511);
            new[..length].copy_from_slice(&old[..length]);
            new[512..520].copy_from_slice(&old[512..]);
            Ok(new)
        }
        ("lut3d", 2, 12944) => Ok(old[..module.params_size()].to_vec()),
        ("mask_manager", 1, _) => Ok(vec![0; 4]),
        ("negadoctor", 1, 96) => Ok([&old[..4], &old[16..88]].concat()),
        ("nlmeans", 1, 8) => {
            Ok([&3.0_f32.to_le_bytes()[..], &100.0_f32.to_le_bytes(), old].concat())
        }
        ("profile_gamma", 1, 8) => Ok([
            &1_i32.to_le_bytes()[..],
            old,
            &10.0_f32.to_le_bytes(),
            &18.0_f32.to_le_bytes(),
            &(-5.0_f32).to_le_bytes(),
            &[0; 4],
        ]
        .concat()),
        ("rawdenoise", 1, 4) => {
            let mut new = module.baseline.params.clone();
            new[..4].copy_from_slice(old);
            Ok(new)
        }
        ("shadhi", 1, 28) | ("shadhi", 2, 36) | ("shadhi", 3, 40) | ("shadhi", 4, 44) => {
            Ok(shadhi(old, row.version))
        }
        ("temperature", 2..=3, 16) => {
            let offset = usize::from(row.version == 2) * 4;
            Ok([
                &old[offset..offset + 12],
                &0x7fc00000_u32.to_le_bytes(),
                &(-1_i32).to_le_bytes(),
            ]
            .concat())
        }
        ("tonecurve", 3, 512) | ("tonecurve", 4, 516) => {
            let mut new = old.to_vec();
            new.resize(520, 0);
            Ok(new)
        }
        ("velvia", 1, 16) => {
            let saturation = f32::from_le_bytes(old[..4].try_into().unwrap());
            let vibrance = f32::from_le_bytes(old[4..8].try_into().unwrap());
            Ok([
                &(saturation * vibrance * 0.01).to_le_bytes()[..],
                &old[8..12],
            ]
            .concat())
        }
        ("vignette", 1, 64) => Ok(vignette(old)),
        ("vignette", 2, 36) => Ok([old, &[0; 8]].concat()),
        ("vignette", 3, 40) => Ok(append_word(old, 0)),
        ("exposure", 2..=6, _) => exposure(row.version, old).ok_or(HistoryError::InvalidBlob),
        ("sigmoid", 1, 24) | ("sigmoid", 2, 52) => {
            let mut new = old.to_vec();
            new.resize(56, 0);
            Ok(new)
        }
        ("denoiseprofile", 1..=11, _) => {
            let profile =
                (row.version <= 3).then(|| crate::defaults::uncompensated_noise_profile(image));
            lx_op_denoiseprofile::Params::from_history(row.version as u32, old, profile)
                .map(|params| params.to_history().to_vec())
                .map_err(|_| HistoryError::InvalidBlob)
        }
        ("flip", 1, 4) => {
            let user = i32::from_le_bytes(old.try_into().unwrap());
            let raw = image.orientation;
            let orientation = if user & 4 != 0 {
                (raw & !3) | ((raw & 1) << 1) | ((raw & 2) >> 1)
            } else {
                raw
            };
            Ok((orientation ^ user).to_le_bytes().to_vec())
        }
        _ => Err(HistoryError::UnsupportedVersion {
            operation: module.operation.into(),
            version: row.version,
        }),
    }
}

fn colorout(old: &[u8], version: i32) -> Vec<u8> {
    use lx_camdata::profiles::ProfileKind;
    let (name, intent) = if version == 4 {
        (&old[4..104], &old[104..108])
    } else {
        (&old[..100], &old[200..204])
    };
    let end = name.iter().position(|&b| b == 0).unwrap_or(name.len());
    let name = &name[..end];
    let mut current = vec![0; 520];
    if version == 4 {
        current[..4].copy_from_slice(&old[..4]);
        current[4..4 + end].copy_from_slice(name);
    } else {
        let kind = match name {
            b"sRGB" => ProfileKind::Srgb,
            b"adobergb" => ProfileKind::AdobeRgb,
            b"linear_rec709_rgb" | b"linear_rgb" => ProfileKind::LinearRec709,
            b"linear_rec2020_rgb" => ProfileKind::LinearRec2020,
            b"X profile" => ProfileKind::Display,
            _ => {
                current[4..4 + end].copy_from_slice(name);
                ProfileKind::File
            }
        };
        current[..4].copy_from_slice(&(kind as i32).to_le_bytes());
    }
    current[516..520].copy_from_slice(intent);
    current
}

fn colorin(old: &[u8], version: i32, image: &ImageMetadata) -> Vec<u8> {
    use lx_camdata::profiles::ProfileKind;
    let mut new = vec![0; 1044];
    if version == 6 {
        new.copy_from_slice(old);
    } else if version >= 4 {
        new[..4].copy_from_slice(&old[..4]);
        copy_profile_name(&mut new[4..516], &old[4..104]);
        new[516..528].copy_from_slice(&old[104..116]);
        if version == 5 {
            new[528..532].copy_from_slice(&old[116..120]);
            copy_profile_name(&mut new[532..], &old[120..220]);
        }
    } else {
        let name = &old[..100];
        let kind = match fixed_name(name) {
            b"eprofile" => ProfileKind::EmbeddedIcc,
            b"ematrix" => ProfileKind::EmbeddedMatrix,
            b"cmatrix" => ProfileKind::StandardMatrix,
            b"darktable" => ProfileKind::EnhancedMatrix,
            b"vendor" => ProfileKind::VendorMatrix,
            b"alternate" => ProfileKind::AlternateMatrix,
            b"sRGB" => ProfileKind::Srgb,
            b"adobergb" => ProfileKind::AdobeRgb,
            b"linear_rec709_rgb" | b"linear_rgb" => ProfileKind::LinearRec709,
            b"linear_rec2020_rgb" => ProfileKind::LinearRec2020,
            b"infrared" => ProfileKind::Infrared,
            b"XYZ" => ProfileKind::Xyz,
            b"Lab" => ProfileKind::Lab,
            _ => {
                copy_profile_name(&mut new[4..516], name);
                ProfileKind::File
            }
        };
        new[..4].copy_from_slice(&(kind as i32).to_le_bytes());
        new[516..516 + old.len() - 100].copy_from_slice(&old[100..]);
        if version <= 2 {
            new[524..528].copy_from_slice(&1_u32.to_le_bytes());
        }
    }
    if version <= 4 {
        new[528..532].copy_from_slice(&(ProfileKind::LinearRec709 as i32).to_le_bytes());
    } else {
        let working_type = i32::from_le_bytes(new[528..532].try_into().unwrap());
        let name = fixed_name(&new[532..]);
        let eligible_file = working_type == ProfileKind::File as i32
            && image.working_icc_profiles.iter().any(|path| {
                let registered = if name.iter().any(|&b| b == b'/' || b == b'\\') {
                    path
                } else {
                    path.rsplit(['/', '\\']).next().unwrap_or(path)
                };
                registered.as_bytes() == name
            });
        // colorspaces.c assigns work_pos to the built-in RGB working profiles.
        if !matches!(working_type, 1..=4 | 20..=26) && !eligible_file {
            new[528..532].copy_from_slice(&(ProfileKind::LinearRec2020 as i32).to_le_bytes());
            new[532] = 0;
        }
    }
    new
}

fn fixed_name(slot: &[u8]) -> &[u8] {
    let end = slot
        .iter()
        .position(|&byte| byte == 0)
        .unwrap_or(slot.len());
    &slot[..end]
}

fn copy_profile_name(destination: &mut [u8], source: &[u8]) {
    let name = fixed_name(source);
    destination[..name.len()].copy_from_slice(name);
}

fn clipping(old: &[u8], version: i32) -> Vec<u8> {
    let mut new = old.to_vec();
    if version <= 3 {
        if version == 2 {
            let encoded = u32::from_le_bytes(old[20..24].try_into().unwrap());
            let horizontal = encoded & 0x40000000 != 0;
            let skew = (encoded & !0x40000000).to_le_bytes();
            let offset = if horizontal { 20 } else { 24 };
            new[20..28].fill(0);
            new[offset..offset + 4].copy_from_slice(&skew);
        }
        let skew_active = [20, 24]
            .into_iter()
            .any(|i| f32::from_le_bytes(new[i..i + 4].try_into().unwrap()) != 0.0);
        let quad = [0.2_f32, 0.2, 0.8, 0.2, 0.8, 0.8, 0.2, 0.8];
        new.extend(quad.into_iter().flat_map(f32::to_le_bytes));
        for word in [if skew_active { 4_i32 } else { 0 }, 0, 0, 1] {
            new.extend_from_slice(&word.to_le_bytes());
        }
    }
    new.extend_from_slice(&(-2_i32).to_le_bytes());
    new.extend_from_slice(&(-2_i32).to_le_bytes());
    new
}

fn append_word(old: &[u8], value: u32) -> Vec<u8> {
    let mut new = old.to_vec();
    new.extend_from_slice(&value.to_le_bytes());
    new
}

fn curve_v1(old: &[u8], tonecurve: bool) -> Vec<u8> {
    const CHANNEL_BYTES: usize = 20 * 8;
    let mut new = vec![0; 520];
    for i in 0..6 {
        new[i * 8..i * 8 + 4].copy_from_slice(&old[i * 4..i * 4 + 4]);
        new[i * 8 + 4..i * 8 + 8].copy_from_slice(&old[i * 4 + 24..i * 4 + 28]);
    }
    const NODES_AND_TYPES: [i32; 6] = [6, 3, 3, 0, 2, 2];
    for (field, value) in new[480..504]
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(NODES_AND_TYPES)
    {
        *field = value.to_le_bytes();
    }
    if tonecurve {
        for offset in [CHANNEL_BYTES, 2 * CHANNEL_BYTES] {
            for (field, value) in new[offset + 8..offset + 24]
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip([0.5_f32, 0.5, 1.0, 1.0])
            {
                *field = value.to_le_bytes();
            }
        }
        new[504..508].copy_from_slice(&1_i32.to_le_bytes());
        new[508..512].copy_from_slice(&old[48..52]);
    } else {
        new[508..512].copy_from_slice(&1.0_f32.to_le_bytes());
        new[512..516].copy_from_slice(&1.0_f32.to_le_bytes());
    }
    new
}

fn ashift(old: &[u8], version: i32, size: usize) -> Vec<u8> {
    let mut new = vec![0; size];
    new[44..48].copy_from_slice(&1.0_f32.to_le_bytes());
    new[52..56].copy_from_slice(&1.0_f32.to_le_bytes());
    if version == 4 {
        new[..36].copy_from_slice(&old[..36]);
        new[36..56].copy_from_slice(&old[40..60]);
    } else {
        new[..12].copy_from_slice(&old[..12]);
        if version == 1 {
            for (i, value) in [28.0_f32, 1.0, 100.0, 1.0].into_iter().enumerate() {
                new[16 + i * 4..20 + i * 4].copy_from_slice(&value.to_le_bytes());
            }
        } else {
            new[16..36].copy_from_slice(&old[12..32]);
        }
        if version == 3 {
            new[36..56].copy_from_slice(&old[36..56]);
        }
    }
    new
}

fn borders(old: &[u8], version: i32) -> Vec<u8> {
    let mut new = vec![0; 120];
    if version == 1 {
        new[..12].copy_from_slice(&old[..12]);
        let aspect = f32::from_le_bytes(old[12..16].try_into().unwrap());
        let size = f32::from_le_bytes(old[16..20].try_into().unwrap());
        let portrait = if aspect > 1.0 { 2_i32 } else { 1_i32 };
        let ratio = if aspect < 1.0 { 1.0 / aspect } else { aspect };
        new[12..16].copy_from_slice(&ratio.to_le_bytes());
        new[36..40].copy_from_slice(&portrait.to_le_bytes());
        new[40..44].copy_from_slice(&size.abs().to_le_bytes());
        for offset in [16, 48, 72] {
            new[offset..offset + 19].fill(b' ');
        }
        for offset in [44, 68, 96] {
            new[offset..offset + 4].copy_from_slice(&0.5_f32.to_le_bytes());
        }
    } else {
        new[..old.len()].copy_from_slice(old);
    }
    let aspect = f32::from_le_bytes(new[12..16].try_into().unwrap());
    let constant_width = aspect == -1.0 && new[112..116] == [0; 4];
    new[116..120].copy_from_slice(&u32::from(constant_width).to_le_bytes());
    new
}

fn vignette(old: &[u8]) -> Vec<u8> {
    let double = |offset| f64::from_le_bytes(old[offset..offset + 8].try_into().unwrap());
    let strength = double(16) * 0.01;
    let balance = double(32);
    let mut brightness = ((balance.max(0.0) - 1.0) * strength) as f32;
    let mut saturation = (-(1.0 + balance.min(0.0)) * strength) as f32;
    if old[40..44] != [0; 4] {
        brightness = -brightness;
    }
    if old[44..48] != [0; 4] {
        saturation *= -2.0;
    }
    let words = [
        (double(0) as f32).to_bits(),
        (double(8) as f32).to_bits(),
        brightness.to_bits(),
        saturation.to_bits(),
        (double(48) as f32).to_bits(),
        (double(56) as f32).to_bits(),
        1,
        1.0_f32.to_bits(),
        1.0_f32.to_bits(),
        0,
        0,
    ];
    words.into_iter().flat_map(u32::to_le_bytes).collect()
}

fn shadhi(old: &[u8], version: i32) -> Vec<u8> {
    let mut new = old.to_vec();
    let float = |offset| f32::from_le_bytes(old[offset..offset + 4].try_into().unwrap());
    let radius = float(4);
    new[4..8].copy_from_slice(&radius.abs().to_le_bytes());
    if version == 1 {
        new[8..12].copy_from_slice(&(0.5 * float(8)).to_le_bytes());
        new[16..20].copy_from_slice(&(-0.5 * float(16)).to_le_bytes());
        new.extend_from_slice(&100.0_f32.to_le_bytes());
        new.extend_from_slice(&[0; 4]);
    }
    if version <= 2 {
        new.extend_from_slice(&[0; 4]);
    }
    if version <= 3 {
        new.extend_from_slice(&0.01_f32.to_le_bytes());
    }
    new.extend_from_slice(&u32::from(radius < 0.0).to_le_bytes());
    new
}

// exposure.c:157–305: versions 2–5 become v6 and v6 gains an off flag in v7.
fn exposure(version: i32, old: &[u8]) -> Option<Vec<u8>> {
    let mut bytes = Vec::with_capacity(28);
    match (version, old.len()) {
        (2, 12) => {
            bytes.extend_from_slice(&0_i32.to_le_bytes());
            bytes.extend_from_slice(&old[..8]);
            bytes.extend_from_slice(&50.0_f32.to_le_bytes());
            bytes.extend_from_slice(&(-4.0_f32).to_le_bytes());
        }
        (3, 20) => {
            let mode = i32::from(i32::from_le_bytes(old[8..12].try_into().unwrap()) != 0);
            bytes.extend_from_slice(&mode.to_le_bytes());
            bytes.extend_from_slice(&old[..8]);
            bytes.extend_from_slice(&old[12..20]);
        }
        (4, 24) | (5, 20) => bytes.extend_from_slice(&old[..20]),
        (6, 24) => bytes.extend_from_slice(old),
        _ => return None,
    }
    bytes.resize(28, 0);
    Some(bytes)
}
