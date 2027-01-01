//! Pixelpipe cache hashes keyed like darktable 5.6.2.
//!
//! Each enabled piece contributes `op`, instance, params and blend
//! (`imageop.c` `dt_iop_commit_params`, piece hash). A cache line for stage N
//! is the hash of every upstream piece plus the ROI (`pixelpipe_cache.c`
//! `dt_dev_pixelpipe_cache_hash`). A change to stage N therefore leaves every
//! earlier cache line valid.

use lx_history::{History, Instance, ModuleDefaults};

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

pub fn mix_bytes(mut hash: u64, bytes: &[u8]) -> u64 {
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
}

pub fn mix_u64(hash: u64, value: u64) -> u64 {
    mix_bytes(hash, &value.to_le_bytes())
}

pub fn start_hash() -> u64 {
    FNV_OFFSET
}

/// Darktable piece hash: operation, instance, params, and blend when present.
pub fn piece_hash(history: &History, instance: &Instance, state: &ModuleDefaults) -> u64 {
    let mut hash = start_hash();
    hash = mix_bytes(hash, instance.operation.as_bytes());
    hash = mix_u64(hash, instance.priority as u32 as u64);
    hash = mix_bytes(hash, &[u8::from(state.enabled)]);
    if state.enabled {
        hash = mix_bytes(hash, &state.params);
        hash = mix_bytes(hash, &state.blend);
    }
    if instance.operation == "exposure" && !history.retouch.is_empty() {
        use std::hash::Hasher;
        let mut repairs = std::collections::hash_map::DefaultHasher::new();
        history.retouch.hash_into(&mut repairs);
        hash = mix_u64(hash, repairs.finish());
    }
    if history.structure != 0. && instance.operation == "channelmixerrgb" && instance.priority == 0 {
        hash = mix_bytes(hash, &history.structure.to_le_bytes());
        hash = mix_bytes(hash, &history.structure_gain.to_le_bytes());
        hash = mix_bytes(hash, &history.structure_input.to_le_bytes());
    }
    if history.geometry_drag && instance.operation == "ashift" && state.enabled {
        hash = mix_bytes(hash, b"geometry preview");
    }
    if let Some(rect) = history.near_mixer && instance.operation == "colorequal" && state.enabled {
        hash = mix_bytes(hash, b"near mixer");
        for n in rect { hash = mix_u64(hash, n.into()); }
    }
    if instance.operation == "demosaic" && let Some(ai) = &history.ai_camera {
        hash = mix_bytes(hash, &ai.pair.key);
        for amount in ai.amounts { hash = mix_bytes(hash, &amount.to_le_bytes()); }
    }
    if let Some((digest, _)) = &history.lens_profile
        && instance.operation == "lens" && instance.priority == 0 {
        hash = mix_bytes(hash, digest);
        hash = mix_bytes(hash,&history.lens_flags.map(u8::from));
    }
    if let Some((digest,_,amount))=&history.look && matches!(instance.operation.as_str(),"sigmoid"|"agx"|"filmicrgb"|"basecurve"|"colorout") {
        hash=mix_bytes(mix_bytes(hash,digest),&amount.to_le_bytes());
    }
    if instance.operation == "channelmixerrgb" && instance.priority == 0
        && let Some((digest, _, amount)) = history.scene_look() {
        hash = mix_bytes(mix_bytes(hash, digest), &amount.to_le_bytes());
    }
    if let Some((digest, _)) = &history.camera_profile
        && instance.operation == "channelmixerrgb" && instance.priority == 0 {
        hash = mix_bytes(hash, digest);
    }
    if instance.operation == "channelmixerrgb" && instance.priority == 0
        && let Some(values) = history.calibration {
        for value in values { hash = mix_bytes(hash, &value.to_le_bytes()); }
    }
    if history.effects.selected_glow().amount>0. && state.enabled && matches!(instance.operation.as_str(),"sigmoid"|"agx"|"filmicrgb"|"basecurve"|"colorout") {
        let g=history.effects.selected_glow();
        for x in [g.amount,g.size,g.highlights,history.effects.glow_style as u32 as f32] {hash=mix_bytes(hash,&x.to_le_bytes());}
    }
    if history.effects.vignette_amount != 0. && state.enabled && matches!(instance.operation.as_str(),"sigmoid"|"agx"|"filmicrgb"|"basecurve"|"colorout") {
        let v=history.effects;
        for x in [v.vignette_amount,v.midpoint,v.roundness,v.feather,v.vignette_highlights,v.vignette_style as u32 as f32] {hash=mix_bytes(hash,&x.to_le_bytes());}
    }
    if instance.operation == "sigmoid" && history.uses_profile_curve() {
        hash = mix_bytes(hash, b"profile-curve");
    }
    hash
}

/// Cumulative cache hash through `include`, plus optional ROI / Fit bounds.
pub fn cache_hash(
    history: &History,
    roi: Option<[u32; 2]>,
    include: impl Fn(&str) -> bool,
) -> Result<u64, String> {
    let mut hash = start_hash();
    if !history.retouch.is_empty() && include("cacorrectrgb") && !include("exposure") {
        use std::hash::Hasher;
        let mut repairs = std::collections::hash_map::DefaultHasher::new();
        history.retouch.hash_into(&mut repairs);
        hash = mix_u64(hash, repairs.finish());
    }
    hash = mix_bytes(hash, format!("{:?}", history.order()).as_bytes());
    for form in history.active_forms() {
        hash = mix_bytes(hash, format!("{form:?}").as_bytes());
    }
    for instance in history.order().entries() {
        if !include(&instance.operation) {
            continue;
        }
        let state = history
            .render_effective(instance)
            .map_err(|error| error.to_string())?;
        hash = mix_u64(hash, piece_hash(history, instance, &state));
    }
    if let Some([width, height]) = roi {
        hash = mix_u64(hash, u64::from(width));
        hash = mix_u64(hash, u64::from(height));
    }
    Ok(hash)
}

pub fn through_camera(name: &str) -> bool {
    matches!(
        name,
        "rawprepare"
            | "temperature"
            | "highlights"
            | "hotpixels"
            | "cacorrect"
            | "demosaic"
            | "denoiseprofile"
            | "rotatepixels"
            | "lens"
            | "ashift"
            | "flip"
    )
}

pub fn through_crop(name: &str) -> bool {
    through_camera(name) || matches!(name, "cacorrectrgb" | "exposure" | "toneequal" | "hazeremoval" | "crop")
}

pub fn through_stage<'a>(history: &'a History, last: &'a Instance) -> impl Fn(&str) -> bool + 'a {
    let order = history.order().entries();
    let prefix = order.iter().position(|id| id == last)
        .map_or(&order[..0], |last| &order[..=last]);
    // Preserve the existing duplicate-name rule: all instances of a name
    // are hashed when its first occurrence is in this prefix.
    move |name| prefix.iter().any(|id| id.operation == name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::raw_input;

    #[test]
    fn every_pre_colour_stage_is_in_the_prefix_key() {
        // Each of these runs before the colour-in checkpoint. One missing from the
        // key serves another edit's picture: Dehaze +100 was shown again at -100.
        for name in [
            "rawprepare", "temperature", "highlights", "cacorrect", "hotpixels", "demosaic", "denoiseprofile",
            "rotatepixels", "lens", "cacorrectrgb", "ashift", "flip", "exposure", "toneequal", "hazeremoval", "crop",
        ] {
            assert!(through_crop(name), "{name} is missing from the colour-in cache key");
        }
        assert!(!through_crop("sigmoid"));
    }

    #[test]
    fn repair_invalidates_output_but_not_demosaic() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../bench/work/corpus/d750.nef");
        let source = raw_input::open(&path, 1).unwrap();
        let mut history = source.history(Default::default()).unwrap();
        let camera = cache_hash(&history,None,through_camera).unwrap();
        let plain = cache_hash(&history,None,through_crop).unwrap();
        history.retouch.patches.push(lx_gc_retouch::Patch {
            points: vec![[0.4,0.25]], source: Some([0.1,0.]), ..Default::default()
        });
        let edited = cache_hash(&history,None,through_crop).unwrap();
        assert_ne!(plain,edited);
        assert_eq!(camera,cache_hash(&history,None,through_camera).unwrap());
        history.retouch.patches[0].source = Some([0.2,0.]);
        assert_ne!(edited,cache_hash(&history,None,through_crop).unwrap());
        history.retouch.enabled = false;
        assert_eq!(plain,cache_hash(&history,None,through_crop).unwrap());
    }

    #[test]
    fn later_stage_does_not_change_upstream_hash() {
        let path = std::path::Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            r"\..\..\..\bench\work\corpus\d750.nef"
        ));
        let source = raw_input::open(path, 1).expect("open D750");
        let mut history = source.history(Default::default()).expect("history");
        let camera = cache_hash(&history, Some([100, 80]), through_camera).unwrap();
        let crop = cache_hash(&history, Some([100, 80]), through_crop).unwrap();
        if history.get_param("sigmoid", "middle_grey_contrast").is_ok() {
            history
                .set_param("sigmoid", "middle_grey_contrast", 1.8)
                .unwrap();
        } else {
            history
                .set_param("colorbalancergb", "contrast", 0.2)
                .unwrap();
        }
        assert_eq!(
            cache_hash(&history, Some([100, 80]), through_camera).unwrap(),
            camera
        );
        assert_eq!(
            cache_hash(&history, Some([100, 80]), through_crop).unwrap(),
            crop
        );
        history.set_param("exposure", "exposure", 1.0).unwrap();
        assert_eq!(
            cache_hash(&history, Some([100, 80]), through_camera).unwrap(),
            camera
        );
        assert_ne!(
            cache_hash(&history, Some([100, 80]), through_crop).unwrap(),
            crop
        );
    }
}
