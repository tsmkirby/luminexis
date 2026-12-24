//! P8-34: measure library thumbnail output and time for the corpus.
//!
//! Runs the real `ThumbnailCache` offscreen, hashes every cached JPEG, decodes
//! it to report colour and orientation, and times cold and warm generation.
use lx_library::{Catalogue, Exiv2, FileRecord, PhotoMetadata, ThumbnailCache, ThumbnailRequest,
                 ThumbnailSize};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

struct NoRender;

impl lx_library::ThumbnailRenderer for NoRender {
    fn render(&self, _path: &Path, _edge: u32) -> lx_library::Result<image::DynamicImage> {
        Err("renderer disabled for the thumbnail probe".into())
    }
}

fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let store = PathBuf::from(&args[0]);
    let exiv2 = PathBuf::from(&args[1]);
    let sources: Vec<PathBuf> = args[2..].iter().map(PathBuf::from).collect();
    let catalogue = Catalogue::open(&store)?;
    let reader = Exiv2::new(&exiv2);
    let cache = ThumbnailCache::new(&catalogue, Exiv2::new(&exiv2), Arc::new(NoRender));
    for size in [ThumbnailSize::Grid, ThumbnailSize::Detail] {
        let edge = size.edge();
        for source in &sources {
            let metadata = reader.read_via_executable(source)?;
            let file = FileRecord {
                path: source.clone(),
                hash: lx_library::hash_file(source)?,
                size: std::fs::metadata(source)?.len() as i64,
                mtime_ns: 0,
                metadata,
            };
            let request = ThumbnailRequest { file, size };
            // Cold: remove the cached file first.
            let path = cache.path_for(&request);
            let _ = std::fs::remove_file(&path);
            let cold = Instant::now();
            let first = cache.generate(&request);
            let cold_ms = cold.elapsed().as_secs_f64() * 1000.;
            let warm = Instant::now();
            let second = cache.generate(&request);
            let warm_ms = warm.elapsed().as_secs_f64() * 1000.;
            match (first, second) {
                (Ok(a), Ok(b)) => {
                    let img = image::open(&a.path)?;
                    let (w, h) = (img.width(), img.height());
                    let rgb = img.to_rgb8();
                    let mean = rgb.pixels().fold([0u64; 3], |mut acc, p| {
                        for i in 0..3 {
                            acc[i] += u64::from(p.0[i]);
                        }
                        acc
                    });
                    let n = u64::from(rgb.width()) * u64::from(rgb.height());
                    println!(
                        "{} edge={edge} {w}x{h} cold={cold_ms:.1}ms warm={warm_ms:.1}ms \
                         colour={},{},{} same_hash={} same_colour={}",
                        source.file_name().unwrap_or_default().to_string_lossy(),
                        mean[0] / n, mean[1] / n, mean[2] / n,
                        a.hash == b.hash,
                        a.colour == b.colour,
                    );
                }
                (Err(e), _) | (_, Err(e)) => {
                    println!("{} edge={edge} cold={cold_ms:.1}ms warm={warm_ms:.1}ms ERROR {e}",
                             source.file_name().unwrap_or_default().to_string_lossy());
                }
            }
        }
    }
    Ok(())
}
