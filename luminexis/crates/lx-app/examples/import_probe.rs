//! P8-34: measure the import scan and verified copy against a large folder.
use lx_library::{Catalogue, Exiv2, ImportSource};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let store = PathBuf::from(&args[0]);
    let exiv2 = PathBuf::from(&args[1]);
    let source = PathBuf::from(&args[2]);
    let recursive = args.iter().any(|a| a == "--recursive");
    let catalogue = Catalogue::open(&store)?;
    let reader = Exiv2::new(&exiv2);
    let cancel = AtomicBool::new(false);
    let started = Instant::now();
    let mut last = 0usize;
    let preview = catalogue.preview_import(
        &[ImportSource {
            path: source.clone(),
            card: false,
        }],
        recursive,
        &reader,
        &cancel,
        |count| {
            if count >= last + 500 {
                last = count;
                eprintln!("  ... {count} files at {:.3}s", started.elapsed().as_secs_f64());
            }
        },
    )?;
    let scan = started.elapsed();
    let already = preview.items.iter().filter(|i| i.already_imported()).count();
    println!(
        "scan {:.3}s: {} items, {} files, {} already imported, {} pairs, {} issues",
        scan.as_secs_f64(),
        preview.items.len(),
        preview.items.iter().map(|i| i.members.len()).sum::<usize>(),
        already,
        preview.items.iter().filter(|i| i.members.len() > 1).count(),
        preview.issues.len(),
    );
    for issue in preview.issues.iter().take(5) {
        println!("  issue: {issue}");
    }
    if args.iter().any(|a| a == "--commit") {
        let started = Instant::now();
        let mut catalogue = Catalogue::open(&store)?;
        let report = catalogue.commit_import(
            &preview.items,
            &lx_library::ImportMode::InPlace,
            &reader,
            &cancel,
            |_, _| {},
        )?;
        println!(
            "commit {:.3}s: {} imported, {} duplicates, {} cancelled, {} issues",
            started.elapsed().as_secs_f64(),
            report.imported,
            report.duplicates,
            report.cancelled,
            report.issues.len(),
        );
    }
    Ok(())
}
