//! Offscreen diagnostic: apply a real installed look's RGB table to a neutral ramp.

use lx_profiles::{BigTable, decode_big_table, parse_look};

fn main() {
    let path = match std::env::args_os().nth(1) {
        Some(path) => std::path::PathBuf::from(path),
        None => {
            eprintln!("usage: look_probe <look.xmp>");
            return;
        }
    };
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) => {
            eprintln!("read {}: {error}", path.display());
            return;
        }
    };
    let look = match parse_look(&bytes) {
        Ok(look) => look,
        Err(error) => {
            eprintln!("parse {}: {error}", path.display());
            return;
        }
    };
    println!("{} / {} · amount {} · table amount {}", look.name, look.group, look.amount, look.table_amount);
    println!(
        "  camera profile {:?} · monochrome {} · adaptive {}",
        look.camera_profile, look.monochrome, look.adaptive
    );
    println!("  unresolved tables: {:?}", look.unresolved_tables);
    if let Some(table) = &look.rgb_table {
        let space = table.space();
        println!(
            "  RGB table {}D {}³ · primaries {} · gamma {} · identity {}",
            table.dimensions,
            table.divisions,
            space.primaries_name(),
            space.gamma_name(),
            table.is_identity()
        );
        for step in 0..=4 {
            let v = step as f32 / 4.0;
            let out = table.sample([v, v, v]);
            println!("    neutral {v:.2} -> {:.4} {:.4} {:.4}", out[0], out[1], out[2]);
        }
        let warm = table.sample([0.6, 0.3, 0.1]);
        println!("    warm (0.60,0.30,0.10) -> {:.4} {:.4} {:.4}", warm[0], warm[1], warm[2]);
    }
    if let Some(table) = &look.look_table {
        println!(
            "  HSV look table {}x{}x{} · encoding {}",
            table.hue_divs, table.sat_divs, table.val_divs, table.encoding
        );
        for rgb in [[0.5f32, 0.5, 0.5], [0.8, 0.1, 0.1], [0.1, 0.6, 0.1], [0.1, 0.1, 0.8]] {
            let out = lx_profiles::apply_look_table(table, rgb);
            println!(
                "    {rgb:?} -> [{:.4}, {:.4}, {:.4}]",
                out[0], out[1], out[2]
            );
        }
    }
    // Re-decode each payload so a caller can see the structures this build reads.
    if let Ok(text) = std::str::from_utf8(&bytes) {
        for (fingerprint, payload) in lx_profiles::bigtable_payloads(text) {
            match decode_big_table(&payload) {
                Ok(BigTable::Look(table)) => println!(
                    "  payload {fingerprint}: look {}x{}x{}, encoding {}, monochrome {}",
                    table.hue_divs, table.sat_divs, table.val_divs, table.encoding, table.monochrome
                ),
                Ok(BigTable::Rgb(table)) => println!(
                    "  payload {fingerprint}: rgb {}D {}, {} samples",
                    table.dimensions,
                    table.divisions,
                    table.samples.len()
                ),
                Err(error) => println!("  payload {fingerprint}: {error}"),
            }
        }
    }
}
