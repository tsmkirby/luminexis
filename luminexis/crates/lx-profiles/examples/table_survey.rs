//! Offscreen diagnostic: decode every `crs:Table_*` payload under the installed roots.

use lx_profiles::{BigTable, decode_big_table, scan_roots, table_fingerprint};
use std::collections::BTreeMap;

fn main() {
    let roots = match std::env::args_os().nth(1) {
        Some(root) => vec![std::path::PathBuf::from(root)],
        None => lx_profiles::installed_roots(),
    };
    let report = scan_roots(&roots);
    let mut looks = 0;
    let mut ok = 0;
    let mut named = 0;
    let mut renamed = 0;
    let mut fail: BTreeMap<String, usize> = BTreeMap::new();
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    let mut dims: BTreeMap<String, usize> = BTreeMap::new();
    let mut encodings: BTreeMap<u32, usize> = BTreeMap::new();
    let mut primaries: BTreeMap<String, usize> = BTreeMap::new();
    for entry in &report.entries {
        if entry.kind != Some(lx_profiles::ProfileKind::LookXmp) {
            continue;
        }
        looks += 1;
        let text = match std::str::from_utf8(&entry.bytes) {
            Ok(text) => text,
            Err(_) => continue,
        };
        for (fingerprint, payload) in lx_profiles::bigtable_payloads(text) {
            if table_fingerprint(&payload)
                .is_ok_and(|actual| actual.eq_ignore_ascii_case(&fingerprint))
            {
                named += 1;
            } else {
                renamed += 1;
            }
            match decode_big_table(&payload) {
                Ok(BigTable::Look(table)) => {
                    ok += 1;
                    *kinds.entry("look".into()).or_default() += 1;
                    *dims
                        .entry(format!(
                            "look {}x{}x{}",
                            table.hue_divs, table.sat_divs, table.val_divs
                        ))
                        .or_default() += 1;
                    *encodings.entry(table.encoding).or_default() += 1;
                }
                Ok(BigTable::Rgb(table)) => {
                    ok += 1;
                    *kinds.entry("rgb".into()).or_default() += 1;
                    *dims
                        .entry(format!("rgb {}D {}", table.dimensions, table.divisions))
                        .or_default() += 1;
                    *primaries
                        .entry(format!("p{}g{}m{}", table.primaries, table.gamma, table.gamut))
                        .or_default() += 1;
                }
                Err(error) => *fail.entry(error.to_string()).or_default() += 1,
            }
        }
    }
    println!("{looks} look XMPs · {ok} tables decoded · {named} named as their content · {renamed} renamed");
    println!("  kinds: {kinds:?}");
    println!("  dims: {dims:?}");
    println!("  look encodings: {encodings:?}");
    println!("  rgb colour metadata (primaries/gamma/gamut): {primaries:?}");
    println!("  failures: {fail:?}");
}
