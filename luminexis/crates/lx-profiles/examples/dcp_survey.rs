//! Offscreen diagnostic: parse every DCP under a root and summarise the features found.

use lx_profiles::{parse_dcp, scan_paths};
use std::collections::BTreeMap;

fn main() {
    let args: Vec<std::path::PathBuf> = std::env::args_os().skip(1).map(Into::into).collect();
    let report = if args.is_empty() {
        lx_profiles::scan_roots(&lx_profiles::installed_roots())
    } else {
        scan_paths(&args)
    };
    let mut ok = 0;
    let mut fail: BTreeMap<String, usize> = BTreeMap::new();
    let mut dual = 0;
    let mut huesat = 0;
    let mut look = 0;
    let mut curve = 0;
    let mut baseline = 0;
    let mut fwd = 0;
    let mut calib = 0;
    let mut no_uuid = 0;
    let mut huesat_dims: BTreeMap<String, usize> = BTreeMap::new();
    let mut illuminants: BTreeMap<String, usize> = BTreeMap::new();
    for entry in &report.entries {
        if entry.kind != Some(lx_profiles::ProfileKind::CameraDcp) {
            continue;
        }
        match parse_dcp(&entry.bytes) {
            Ok(profile) => {
                ok += 1;
                if profile.dual_illuminant() {
                    dual += 1;
                }
                if let Some(map) = &profile.huesat {
                    huesat += 1;
                    *huesat_dims
                        .entry(format!("{}x{}x{}", map.hue_divs, map.sat_divs, map.val_divs))
                        .or_default() += 1;
                }
                if profile.look.is_some() {
                    look += 1;
                }
                if profile.tone_curve.is_some() {
                    curve += 1;
                }
                if profile.baseline_exposure_offset != 0.0 {
                    baseline += 1;
                }
                if profile.forward_matrix1.is_some() {
                    fwd += 1;
                }
                if profile.calibration1.is_some() {
                    calib += 1;
                }
                if profile.uuid.is_none() {
                    no_uuid += 1;
                }
                *illuminants
                    .entry(format!("{:?}/{:?}", profile.illuminant1, profile.illuminant2))
                    .or_default() += 1;
            }
            Err(error) => *fail.entry(error.to_string()).or_default() += 1,
        }
    }
    println!("parsed {ok} DCPs");
    println!("  dual-illuminant {dual} · HueSatMap {huesat} · LookTable {look} · tone curve {curve}");
    println!("  baseline offset {baseline} · forward matrix {fwd} · calibration {calib} · no UUID {no_uuid}");
    println!("  huesat dims: {huesat_dims:?}");
    println!("  illuminant pairs: {illuminants:?}");
    println!("  failures: {fail:?}");
}
