use lx_app::{
    LibraryState, PrintState,
    headless::Headless,
    print::{FileFormat, Paper, Settings, open_raster, render_page, write_page},
};
use lx_library::{Catalogue, FileRecord, PhotoMetadata, hash_file};
use slint::{ComponentHandle, Model};
use std::{
    fs,
    io::{BufReader, Read},
    path::{Path, PathBuf},
};
use tiff::{
    decoder::{Decoder, DecodingResult},
    tags::Tag,
};

fn review() -> PathBuf {
    let path = lx_app::data_dir().join("print-review");
    fs::create_dir_all(&path).unwrap();
    path
}

fn gradient(path: &Path, size: [u32; 2], red: bool) {
    let data = image::RgbImage::from_fn(size[0], size[1], |x, y| {
        let a = 35 + (x * 200 / size[0]) as u8;
        let b = 35 + (y * 200 / size[1]) as u8;
        image::Rgb(if red { [a, b / 3, 20] } else { [20, b / 2, a] })
    });
    data.save(path).unwrap();
}

#[path = "../../../test-support/mod.rs"]
mod test_support;
#[path = "common/capture.rs"]
mod capture;
use capture::write_png;

#[test]
fn library_print_preview_presets_and_file_output() {
    if test_support::run_isolated() {
        return;
    }
    let review = review();
    let temp = tempfile::tempdir_in(&review).unwrap();
    let mut catalogue = Catalogue::open(temp.path().join("catalogue")).unwrap();
    let files = [temp.path().join("A.png"), temp.path().join("B.png")];
    let records = files
        .iter()
        .enumerate()
        .map(|(i, path)| {
            gradient(path, [320, 200], i == 0);
            FileRecord {
                path: path.clone(),
                hash: hash_file(path).unwrap(),
                size: fs::metadata(path).unwrap().len().try_into().unwrap(),
                mtime_ns: 1,
                metadata: PhotoMetadata {
                    width: 320,
                    height: 200,
                    orientation: 1,
                    ..Default::default()
                },
            }
        })
        .collect::<Vec<_>>();
    catalogue.import_records(temp.path(), &records).unwrap();

    let profile = temp.path().join("printer.icc");
    let bytes = lx_cms::Profile::rgb_output(
        (0.31271, 0.32902),
        [(0.67, 0.33), (0.21, 0.71), (0.14, 0.08)],
        lx_cms::RgbCurve::Gamma(2.2),
    )
    .unwrap()
    .rgb_bytes()
    .unwrap();
    fs::write(&profile, &bytes).unwrap();

    let mut scene = Headless::new().unwrap();
    scene.ctrl.install_library(catalogue).unwrap();
    scene
        .ui
        .global::<LibraryState>()
        .invoke_key("select-all".into());
    scene.ui.global::<PrintState>().invoke_open(true);
    wait(&mut scene);
    let view = scene.ui.global::<PrintState>();
    assert!(scene.ui.get_print_mode());
    assert_eq!(view.get_source_label(), "2 photos");
    assert!(
        !view.get_can_print(),
        "Windows printing must be unreachable offscreen"
    );
    assert!(view.get_preview_ready(), "{}", view.get_message());
    view.set_paper(3);
    view.set_landscape(true);
    view.set_rows("1".into());
    view.set_columns("2".into());
    view.set_border("1".into());
    view.set_icc(profile.to_string_lossy().as_ref().into());
    view.set_intent(1);
    view.set_bpc(false);
    view.set_preset_name("Two photo proof".into());
    view.invoke_save_preset();
    let preset = view
        .get_presets()
        .iter()
        .position(|p| p == "Two photo proof")
        .unwrap();
    view.invoke_preset(1);
    assert_eq!(view.get_columns(), "1");
    view.invoke_preset(preset as i32);
    assert_eq!(view.get_columns(), "2");
    assert_eq!(view.get_icc(), profile.to_string_lossy().as_ref());
    view.invoke_render(0);
    wait(&mut scene);
    let view = scene.ui.global::<PrintState>();
    assert!(view.get_preview_ready(), "{}", view.get_message());
    write_png(&review.join("print-workspace.png"), &scene.render()).unwrap();

    let file = temp.path().join("proof.tiff");
    let view = scene.ui.global::<PrintState>();
    view.set_destination(file.to_string_lossy().as_ref().into());
    view.invoke_render(1);
    wait(&mut scene);
    let view = scene.ui.global::<PrintState>();
    assert!(
        view.get_message().starts_with("Saved "),
        "{}",
        view.get_message()
    );
    let mut output = Decoder::new(BufReader::new(fs::File::open(file).unwrap())).unwrap();
    assert_eq!(output.dimensions().unwrap(), (1799, 1200));
    assert_eq!(output.get_tag_u8_vec(Tag::IccProfile).unwrap(), bytes);
    assert!(matches!(
        output.get_tag(Tag::XResolution).unwrap(),
        tiff::decoder::ifd::Value::Rational(300, 1)
    ));
    view.invoke_close(0);
    assert!(scene.ui.get_library_mode());
    assert!(!scene.ui.get_print_mode());
    scene.ui.global::<LibraryState>().invoke_select(0);
    let view = scene.ui.global::<PrintState>();
    view.invoke_preset(1);
    view.invoke_open(true);
    wait(&mut scene);
    let view = scene.ui.global::<PrintState>();
    assert_eq!(view.get_source_label(), "1 photo");
    assert!(view.get_preview_ready(), "{}", view.get_message());
    write_png(&review.join("print-single-image.png"), &scene.render()).unwrap();
    for record in records {
        assert_eq!(hash_file(&record.path).unwrap(), record.hash);
    }
}

fn wait(scene: &mut Headless) {
    scene
        .wait(test_support::COMPLETION, |scene| {
            !scene.ui.global::<PrintState>().get_busy()
        })
        .unwrap();
}

#[test]
fn tiff_and_pdf_preserve_page_raster_and_protect_existing_files() {
    if test_support::run_isolated() {
        return;
    }
    let temp = tempfile::tempdir_in(review()).unwrap();
    let source = temp.path().join("source.png");
    gradient(&source, [128, 96], true);
    let hash = hash_file(&source).unwrap();
    let settings = Settings {
        paper: Paper::FourBySix,
        landscape: true,
        alignment: [2, 0],
        margins: [8., 12., 5., 9.],
        border: 1.,
        ..Settings::default()
    };
    let page = render_page(&settings, &[open_raster(&source).unwrap()], false, None).unwrap();
    let tif = temp.path().join("proof.tif");
    let pdf = temp.path().join("proof.pdf");
    write_page(&page, FileFormat::Tiff, &tif).unwrap();
    write_page(&page, FileFormat::Pdf, &pdf).unwrap();
    assert!(write_page(&page, FileFormat::Pdf, &source).is_err());
    assert!(write_page(&page, FileFormat::Tiff, &tif).is_err());
    assert_eq!(hash_file(&source).unwrap(), hash);
    assert_eq!(&page.pixels[..3], &[255; 3]);
    assert!(page.pixels.chunks_exact(3).any(|p| p == [0; 3]));

    let mut tiff = Decoder::new(BufReader::new(fs::File::open(tif).unwrap())).unwrap();
    assert_eq!(tiff.dimensions().unwrap(), (1799, 1200));
    assert_eq!(
        tiff.get_tag_unsigned::<u16>(Tag::ResolutionUnit).unwrap(),
        2
    );
    assert_eq!(tiff.get_tag_u8_vec(Tag::IccProfile).unwrap(), page.icc);
    let DecodingResult::U8(tiff_pixels) = tiff.read_image().unwrap() else {
        panic!("Expected RGB8")
    };
    assert_eq!(tiff_pixels, page.pixels);

    let pdf = fs::read(pdf).unwrap();
    assert!(pdf.starts_with(b"%PDF-1.4"));
    let find = |term: &[u8]| pdf.windows(term.len()).position(|s| s == term).unwrap();
    let offset = find(b"startxref\n") + b"startxref\n".len();
    let length = pdf[offset..].iter().position(|v| *v == b'\n').unwrap();
    let xref = std::str::from_utf8(&pdf[offset..offset + length])
        .unwrap()
        .parse::<usize>()
        .unwrap();
    assert_eq!(&pdf[xref..xref + 4], b"xref");
    let tile = find(b"/Subtype /Image");
    let header = find(b"4 0 obj\n");
    assert!(header < tile);
    let data = tile
        + pdf[tile..]
            .windows(7)
            .position(|s| s == b"stream\n")
            .unwrap()
        + 7;
    let mut decoded = Vec::new();
    flate2::read::ZlibDecoder::new(&pdf[data..])
        .read_to_end(&mut decoded)
        .unwrap();
    assert_eq!(decoded, page.pixels);
    assert!(pdf.windows(page.icc.len()).any(|chunk| chunk == page.icc));
}

/// RAWs and edits print the picture that Export writes, from Develop and from
/// the saved edit in the Library.
#[test]
fn raw_and_edited_photos_print() {
    if test_support::run_isolated() {
        return;
    }
    let source = std::env::var_os("LX_PRINT_RAW").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../bench/work/corpus/leica.dng"),
        PathBuf::from,
    );
    let original = hash_file(&source).unwrap();
    let temp = tempfile::tempdir_in(review()).unwrap();
    let path = temp.path().join(source.file_name().unwrap());
    fs::copy(&source, &path).unwrap();
    let page = |scene: &mut Headless, library: bool, name: &str| {
        let file = temp.path().join(name);
        let view = scene.ui.global::<PrintState>();
        view.invoke_open(library);
        wait(scene);
        let view = scene.ui.global::<PrintState>();
        assert!(view.get_preview_ready(), "{name}: {}", view.get_message());
        view.set_destination(file.to_string_lossy().as_ref().into());
        view.invoke_render(1);
        wait(scene);
        let view = scene.ui.global::<PrintState>();
        assert!(view.get_message().starts_with("Saved "), "{name}: {}", view.get_message());
        view.invoke_close(0);
        let mut file = Decoder::new(BufReader::new(fs::File::open(file).unwrap())).unwrap();
        match file.read_image().unwrap() {
            DecodingResult::U8(v) => v.iter().map(|&x| f64::from(x) / 255.).collect::<Vec<_>>(),
            DecodingResult::U16(v) => v.iter().map(|&x| f64::from(x) / 65535.).collect(),
            _ => panic!("unexpected page samples"),
        }
    };
    let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
    let mut scene = Headless::new().unwrap();
    scene.load_and_wait(&path, test_support::COMPLETION).unwrap();
    let plain = page(&mut scene, false, "plain.tif");
    let exposure = lx_app::controller::control_index(lx_semantic::ControlId::Exposure);
    scene.ui.invoke_control_committed(exposure as i32, -2.0);
    scene.ui.invoke_geometry_adjust(0, 6.0, true);
    scene.wait(test_support::COMPLETION, |s| s.ctrl.settled()).unwrap();
    scene.ctrl.flush_history().unwrap();
    let edited = page(&mut scene, false, "edited.tif");
    assert_eq!(plain.len(), edited.len());
    assert!(mean(&edited) < mean(&plain) - 0.02, "{} {}", mean(&plain), mean(&edited));

    // A Library selection carries no edit. It is read from the catalogue.
    scene.ctrl.install_library(Catalogue::open_default().unwrap()).unwrap();
    scene.ui.global::<LibraryState>().invoke_key("select-all".into());
    let saved = page(&mut scene, true, "saved.tif");
    let worst = saved.iter().zip(&edited).map(|(a, b)| (a - b).abs()).fold(0., f64::max);
    assert!(worst <= 1.5 / 255., "saved edit differs by {worst}");
    assert_eq!(hash_file(&path).unwrap(), original);
    assert_eq!(hash_file(&source).unwrap(), original);
}
