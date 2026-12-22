//! Four-colour Bayer (CYGM / RGBE) must open and render through the Native stock pipe.

use lx_pipe::raw_input;
use lx_pipe::raw_prefix::render_stock;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

const E5700: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    r"\..\..\..\bench\work\fullcorpus\libraw-extra\nikon-legacy\Nikon_-_E5700_-_12bit_12bit_uncompressed_(4_3).NEF"
);
const F828: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    r"\..\..\..\bench\work\fullcorpus\libraw-extra\sony-legacy\Sony_-_DSC-F828_-_4_3.SRF"
);

fn hash_file(path: &Path) -> Vec<u8> {
    Sha256::digest(std::fs::read(path).unwrap()).to_vec()
}

fn render(path: &Path, fit: Option<[u32; 2]>, width: u32, height: u32) {
    let before = hash_file(path);
    let source = raw_input::open(path, 1).expect("open four-colour RAW");
    assert!(source.metadata.four_bayer, "{}", path.display());
    let history = source.history(Default::default()).expect("history");
    let image = render_stock(&source, &history, fit).expect("native four-colour stock");
    assert_eq!((image.w, image.h), (width, height), "{}", path.display());
    assert_eq!(hash_file(path), before, "changed {}", path.display());
}

#[test]
fn four_colour_stock_renders_fit_and_full() {
    let e5700 = PathBuf::from(E5700);
    let f828 = PathBuf::from(F828);
    assert!(e5700.is_file(), "missing {}", e5700.display());
    assert!(f828.is_file(), "missing {}", f828.display());
    render(&e5700, Some([1600, 1600]), 1599, 1195);
    render(&e5700, None, 2576, 1924);
    render(&f828, Some([1600, 1600]), 1600, 1197);
    render(&f828, None, 3288, 2460);
}
