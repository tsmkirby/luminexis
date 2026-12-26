//! `scan_speed scan|import PHOTO-FOLDER NEW-STORE`: one timed scan or in-place
//! import, and a hash over everything it stored. The photos are only read.

use lx_library::{Catalogue, Exiv2, Filter, ImportMode, ImportSource};
use std::{path::Path, sync::atomic::AtomicBool, time::Instant};

fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let args: Vec<_> = std::env::args().collect();
    let (root, store) = (Path::new(&args[2]), Path::new(&args[3]));
    let reader = Exiv2::new(r"C:\msys64\ucrt64\bin\exiv2.exe");
    let mut catalogue = Catalogue::open(store)?;
    let elapsed = if args[1] == "scan" {
        let start = Instant::now();
        catalogue.scan(root, &reader, |_, _| true)?;
        start.elapsed()
    } else {
        let cancel = AtomicBool::default();
        let sources = [ImportSource { path: root.into(), card: false }];
        let preview = catalogue.preview_import(&sources, true, &reader, &cancel, |_| ())?;
        let start = Instant::now();
        catalogue.commit_import(&preview.items, &ImportMode::InPlace, &reader, &cancel, |_, _| ())?;
        start.elapsed()
    };
    let mut hash = blake3::Hasher::new();
    let photos = catalogue.query(&Filter::default())?;
    for &id in &photos {
        let mut record = catalogue.photo(id)?.ok_or("record disappeared")?;
        record.colour = None;
        hash.update(format!("{record:?}").as_bytes());
    }
    println!("{} photos={} ms={:.1} hash={}", args[1], photos.len(), elapsed.as_secs_f64() * 1000.0,
        &hash.finalize().to_hex()[..12]);
    Ok(())
}
