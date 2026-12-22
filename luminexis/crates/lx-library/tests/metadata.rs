use lx_library::{hash_file, Exiv2, MetadataReader};
use std::path::{Path, PathBuf};

fn corpus_files() -> Vec<PathBuf> {
    let mut files = Vec::new();
    for root in [
        r"C:\Dev\LUMINEXIS_data\corpus\nikon",
        r"C:\Dev\LUMINEXIS_data\corpus\sony",
        r"C:\Dev\LUMINEXIS_data\corpus\fujifilm",
        r"C:\Dev\LUMINEXIS_data\corpus\hasselblad",
    ] {
        let root = Path::new(root);
        if !root.is_dir() {
            continue;
        }
        for entry in std::fs::read_dir(root).unwrap() {
            let path = entry.unwrap().path();
            if path.is_file() && lx_library::supported(&path) {
                files.push(path);
            }
        }
    }
    files.sort();
    files
}

fn same_metadata(a: &lx_library::PhotoMetadata, b: &lx_library::PhotoMetadata) -> bool {
    a.camera == b.camera
        && a.lens == b.lens
        && a.capture_us == b.capture_us
        && a.offset_minutes == b.offset_minutes
        && a.exposure == b.exposure
        && a.aperture == b.aperture
        && a.iso == b.iso
        && a.focal_length == b.focal_length
        && a.width == b.width
        && a.height == b.height
        && a.orientation == b.orientation
        && a.gps == b.gps
}

#[test]
fn native_scan_fields_match_the_exiv2_executable_on_the_corpus() {
    let files = corpus_files();
    if files.is_empty() {
        eprintln!("Corpus unavailable");
        return;
    }
    let exiv = Exiv2::new(r"C:\msys64\ucrt64\bin\exiv2.exe");
    let mut compared = 0usize;
    for path in &files {
        let before = hash_file(path).unwrap();
        let native = exiv.read(path).unwrap();
        let executable = exiv.read_via_executable(path).unwrap();
        assert!(
            same_metadata(&native, &executable),
            "{} native {:?} executable {:?}",
            path.display(),
            native,
            executable
        );
        let native_xmp = exiv.xmp(path).unwrap();
        let executable_xmp = exiv.xmp_via_executable(path).unwrap();
        assert_eq!(
            native_xmp.as_ref().map(|x| (&x.rating, &x.label, &x.keywords)),
            executable_xmp
                .as_ref()
                .map(|x| (&x.rating, &x.label, &x.keywords)),
            "XMP mismatch for {}",
            path.display()
        );
        assert_eq!(hash_file(path).unwrap(), before);
        compared += 1;
    }
    assert!(compared > 0);
}

#[test]
fn largest_embedded_preview_matches_darktable_choice_on_the_d750() {
    let path = Path::new(
        r"C:\Dev\LUMINEXIS_data\corpus\nikon\Nikon_-_D750_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF",
    );
    if !path.is_file() {
        eprintln!("Corpus unavailable");
        return;
    }
    let before = hash_file(path).unwrap();
    let preview = lx_exiv2::read::largest_jpeg_preview(path)
        .unwrap()
        .expect("D750 embedded JPEG preview");
    assert_eq!((preview.width, preview.height), (6016, 4016));
    assert_eq!(hash_file(path).unwrap(), before);
}
