//! Shared synthetic Library catalogue for the Library integration tests and the README screenshot example.
#![allow(dead_code)]
use lx_library::{
    Catalogue, Decision, FileRecord, Flag, PhotoMetadata, Thumbnail, colour_signature, hash_file,
};
use std::path::Path;

pub fn record(root: &Path, i: usize) -> FileRecord {
    let day = i / 30;
    let session = i % 30 / 15;
    let burst = i % 15 / 3;
    FileRecord {
        path: root.join(format!("Frame-{i:05}.jpg")),
        hash: blake3::hash(&i.to_le_bytes()),
        size: 100,
        mtime_ns: 1,
        metadata: PhotoMetadata {
            camera: "Synthetic camera".into(),
            orientation: 1,
            width: 256,
            height: 170,
            capture_us: Some(
                1_775_000_000_000_000
                    + day as i64 * 86_400_000_000
                    + session as i64 * 3_600_000_000
                    + burst as i64 * 90_000_000
                    + (i % 3) as i64 * 400_000,
            ),
            ..Default::default()
        },
    }
}


pub fn landscape(i: usize) -> image::DynamicImage {
    let angle = i as f64 * 0.27;
    let palette = |l: f64, chroma: f64, a: f64| {
        let xyz = lx_chroma::colour::oklab_to_xyz([l, chroma * a.cos(), chroma * a.sin()]);
        image::Rgb(
            lx_chroma::colour::xyz_to_linear_srgb(xyz)
                .map(|v| (lx_chroma::colour::srgb_encode(v.clamp(0., 1.)) * 255.) as u8),
        )
    };
    let img = image::RgbImage::from_fn(256, 170, |x, y| {
        let x = x as f64 * 96. / 256.;
        let y = y as f64 * 64. / 170.;
        let horizon = 33. + 5. * ((x / 13.) + angle).sin();
        let dx = x - 55. - (i % 3) as f64 * 4.;
        let dy = y - 24.;
        if dx * dx + dy * dy < 64. {
            palette(0.77, 0.15, angle + 2.)
        } else if y < horizon {
            palette(0.72 - y / 280., 0.11, angle + 1.7)
        } else {
            palette(0.42 - (y - 33.) / 180., 0.13, angle)
        }
    });
    image::DynamicImage::ImageRgb8(img)
}

pub fn synthetic_catalogue(temp: &Path) -> Catalogue {
    let source = temp.join("photos");
    let store = temp.join("catalogue");
    std::fs::create_dir_all(&source).unwrap();
    let mut cat = Catalogue::open(&store).unwrap();
    let cache = store.join("thumbnails/v1/256");
    std::fs::create_dir_all(&cache).unwrap();
    let mut records = Vec::new();
    let mut signatures = Vec::new();
    for i in 0..180 {
        let mut r = record(&source, i);
        let img = landscape(i);
        img.save(&r.path).unwrap();
        r.hash = hash_file(&r.path).unwrap();
        let cached = cache.join(format!("{}-1.jpg", r.hash));
        std::fs::copy(&r.path, &cached).unwrap();
        signatures.push(Thumbnail {
            path: cached,
            hash: r.hash,
            colour: colour_signature(&img),
        });
        records.push(r);
    }
    let ids = cat.import_records(&source, &records).unwrap();
    cat.regroup().unwrap();
    for (i, (id, signature)) in ids.into_iter().zip(signatures).enumerate() {
        cat.save_signature(&signature).unwrap();
        if i % 11 == 0 || i % 7 == 0 || i % 5 == 0 {
            cat.set_decision(
                id,
                &Decision {
                    rating: (i % 6) as u8,
                    flag: if i % 11 == 0 {
                        Flag::Reject
                    } else if i % 7 == 0 {
                        Flag::Pick
                    } else {
                        Flag::None
                    },
                    label: None,
                },
            )
            .unwrap();
        }
    }
    cat
}
