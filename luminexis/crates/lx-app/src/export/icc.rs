//! ICC v2.4 profile serialization for the darktable 5.6.2 Windows export profiles.
use chrono::{DateTime, Datelike, Timelike, Utc};
use lx_op_colorout::{
    CurveSpec, ProfileType, builtin_curve, builtin_spec,
    colorspaces::{D50_XYZ, adaptation_to_d50, curve_table16, rgb_to_xyz_d50},
};

pub(super) fn builtin(kind: ProfileType, created: DateTime<Utc>) -> Option<Vec<u8>> {
    let (description, model) = match kind {
        ProfileType::Srgb => ("sRGB", "sRGB"),
        ProfileType::AdobeRgb => ("Adobe RGB (compatible)", "Adobe RGB"),
        ProfileType::LinRec2020 => ("Linear Rec2020 RGB", "Linear Rec2020 RGB"),
        ProfileType::DisplayP3 => ("Display P3 RGB", "Display P3 RGB"),
        ProfileType::ProphotoRgb => ("Linear ProPhoto RGB", "Linear ProPhoto RGB"),
        _ => return None,
    };
    let spec = builtin_spec(kind)?;
    let chad = adaptation_to_d50(spec.white)?;
    let colorants = rgb_to_xyz_d50(spec.white, spec.primaries)?;
    let mut curve = tag(b"curv");
    let transfer = builtin_curve(kind)?;
    match transfer {
        CurveSpec::Linear => write_gamma(&mut curve, 1.0),
        CurveSpec::Gamma(gamma) => write_gamma(&mut curve, gamma),
        CurveSpec::Parametric4(_) | CurveSpec::Sampled(_) => {
            let table = curve_table16(transfer)?;
            curve.extend_from_slice(&(table.len() as u32).to_be_bytes());
            curve.extend(table.into_iter().flat_map(u16::to_be_bytes));
        }
    }
    let mut chromaticity = tag(b"chrm");
    chromaticity.extend_from_slice(&[0, 3, 0, 0]);
    for (x, y) in spec.primaries {
        chromaticity.extend_from_slice(&fixed(x));
        chromaticity.extend_from_slice(&fixed(y));
    }
    let mut copyright = tag(b"text");
    copyright.extend_from_slice(b"Public Domain\0");
    // LittleCMS links the green and blue TRCs to the red TRC when the input curve is shared.
    let tags = [
        (b"desc", Some(text_description(description))),
        (b"cprt", Some(copyright)),
        (b"wtpt", Some(fixed_tag(b"XYZ ", D50_XYZ))),
        (
            b"chad",
            Some(fixed_tag(b"sf32", chad.into_iter().flatten())),
        ),
        (
            b"rXYZ",
            Some(fixed_tag(b"XYZ ", colorants.map(|row| row[0]))),
        ),
        (
            b"bXYZ",
            Some(fixed_tag(b"XYZ ", colorants.map(|row| row[2]))),
        ),
        (
            b"gXYZ",
            Some(fixed_tag(b"XYZ ", colorants.map(|row| row[1]))),
        ),
        (b"rTRC", Some(curve)),
        (b"gTRC", None),
        (b"bTRC", None),
        (b"chrm", Some(chromaticity)),
        (b"dmdd", Some(text_description(model))),
        (b"dmnd", Some(text_description("darktable"))),
    ];
    let mut bytes = vec![0; 132 + tags.len() * 12];
    bytes[4..24].copy_from_slice(b"lcms\x02\x40\0\0mntrRGB XYZ ");
    let date = [
        u16::try_from(created.year()).ok()?,
        created.month() as u16,
        created.day() as u16,
        created.hour() as u16,
        created.minute() as u16,
        created.second() as u16,
    ];
    for (dst, value) in bytes[24..36].chunks_exact_mut(2).zip(date) {
        dst.copy_from_slice(&value.to_be_bytes());
    }
    bytes[36..44].copy_from_slice(b"acspMSFT");
    bytes[47] = 1; // Embedded profile flag.
    for (dst, value) in bytes[68..80].chunks_exact_mut(4).zip(D50_XYZ) {
        dst.copy_from_slice(&fixed(value));
    }
    bytes[80..84].copy_from_slice(b"lcms");
    // Built-in darktable profiles leave the 16-byte ICC profile ID zeroed.
    bytes[128..132].copy_from_slice(&(tags.len() as u32).to_be_bytes());
    let mut red_trc = (0, 0);
    for (index, (signature, data)) in tags.into_iter().enumerate() {
        let (offset, len) = if let Some(data) = data {
            let entry = (bytes.len() as u32, data.len() as u32);
            if signature == b"rTRC" {
                red_trc = entry;
            }
            bytes.extend_from_slice(&data);
            bytes.resize(bytes.len().next_multiple_of(4), 0);
            entry
        } else {
            red_trc
        };
        let entry = &mut bytes[132 + index * 12..144 + index * 12];
        entry[..4].copy_from_slice(signature);
        entry[4..8].copy_from_slice(&offset.to_be_bytes());
        entry[8..].copy_from_slice(&len.to_be_bytes());
    }
    let size = bytes.len() as u32;
    bytes[..4].copy_from_slice(&size.to_be_bytes());
    Some(bytes)
}

fn tag(signature: &[u8; 4]) -> Vec<u8> {
    [*signature, [0; 4]].concat()
}

fn fixed(value: f64) -> [u8; 4] {
    ((value * 65536.0 + 0.5).floor() as i32).to_be_bytes()
}

fn fixed_tag(signature: &[u8; 4], values: impl IntoIterator<Item = f64>) -> Vec<u8> {
    let mut bytes = tag(signature);
    bytes.extend(values.into_iter().flat_map(fixed));
    bytes
}

fn write_gamma(bytes: &mut Vec<u8>, gamma: f64) {
    bytes.extend_from_slice(&1u32.to_be_bytes());
    bytes.extend_from_slice(&fixed(gamma)[1..3]);
}

fn text_description(text: &str) -> Vec<u8> {
    let mut bytes = tag(b"desc");
    let count = (text.len() as u32 + 1).to_be_bytes();
    bytes.extend_from_slice(&count);
    bytes.extend_from_slice(text.as_bytes());
    bytes.extend_from_slice(&[0; 5]); // ASCII terminator and Unicode language code.
    bytes.extend_from_slice(&count);
    bytes.extend(text.encode_utf16().chain([0]).flat_map(u16::to_be_bytes));
    bytes.resize((bytes.len() + 70).next_multiple_of(4), 0);
    bytes
}
