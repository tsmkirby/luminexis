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
        ("exposure", 2..=6, _) => exposure(row.version, old).ok_or(HistoryError::InvalidBlob),
        ("rawprepare", 1, 28) => {
            let mut new = old.to_vec();
            new.extend_from_slice(&0_u32.to_le_bytes());
            Ok(new)
        }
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
