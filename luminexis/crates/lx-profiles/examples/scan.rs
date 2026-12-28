//! Offscreen diagnostic: scan the roots this machine actually has and print a summary.
//! Run with `cargo run -p lx-profiles --example scan -- [root ...]`.

use lx_profiles::{ProfileStatus, scan_paths, scan_roots};
use std::path::PathBuf;

fn main() {
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let report = if args.is_empty() {
        scan_roots(&lx_profiles::installed_roots())
    } else {
        scan_paths(&args)
    };
    let mut ready = 0;
    let mut missing = 0;
    let mut unsupported = 0;
    let mut invalid = 0;
    for entry in &report.entries {
        match entry.status {
            ProfileStatus::Ready => ready += 1,
            ProfileStatus::Missing => missing += 1,
            ProfileStatus::Unsupported => unsupported += 1,
            ProfileStatus::Invalid => invalid += 1,
        }
    }
    println!(
        "{} files · {ready} ready · {missing} missing · {unsupported} unsupported · {invalid} invalid",
        report.entries.len()
    );
    for entry in &report.entries {
        if entry.status != ProfileStatus::Ready {
            println!(
                "{} [{}] {} — {}",
                entry.display_name,
                entry.kind.map(|k| k.as_str()).unwrap_or("file"),
                entry.status.as_str(),
                entry.reason
            );
        }
    }
    let mut cubes = 0;
    let mut looks = 0;
    let mut dcps = 0;
    let mut lcps = 0;
    for entry in &report.entries {
        match entry.kind {
            Some(lx_profiles::ProfileKind::Cube) => cubes += 1,
            Some(lx_profiles::ProfileKind::LookXmp) => looks += 1,
            Some(lx_profiles::ProfileKind::CameraDcp) => dcps += 1,
            Some(lx_profiles::ProfileKind::LensLcp) => lcps += 1,
            None => {}
        }
    }
    println!("dcp {dcps} · lcp {lcps} · look {looks} · cube {cubes}");
}
