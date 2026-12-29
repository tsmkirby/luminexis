//! Read-only RAW import for the native pipeline.

use std::{path::Path, sync::Arc};

use lx_camdata::{CameraData, DngCalibration, lens, rawspeed_matrix};
use lx_history::{History, ImageMetadata, LoadOptions, RawBuffer};
use lx_libraw::decoders::cr3::{Cr3, TiffDirectory};
use lx_rawspeed::common::{RawImage, RawImageType};
use lx_rawspeed::io::{self, Buffer};
use lx_rawspeed::tiff::{MakerNote, TiffEntry, TiffIfd, TiffRoot, TiffTag};
use lx_rawspeed::{Error, ErrorKind, Result};

use super::{RawInput, RawPixels, decode_cr3, decode_foveon, decode_rawspeed};

// Decodes can have identical dimensions, defaults and history. Identity must
// survive moves and cannot be the address of a recyclable allocation.
fn next_source_id() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

pub struct RawSource {
    pub(crate) corrected_mosaic: std::sync::Mutex<Option<(u64, Arc<Vec<f32>>)>>,
    pub(crate) cache_id: u64,
    pub(crate) noise_stats: std::sync::Mutex<Option<(u64,lx_op_denoiseprofile::Statistics)>>,
    pub input: RawInput,
    pub metadata: ImageMetadata,
    export_highlight_override: Option<f32>,
    pub(crate) lens_data: Option<(Arc<lens::Database>, Option<lens::EmbeddedCorrection>)>,
    pub(crate) raster_profile: Option<Vec<u8>>,
}

impl RawSource {
    /// Stable through reopen, rename and metadata changes. Sample the decoded
    /// sensor, before edits. The per-process cache id is unsuitable here.
    pub fn grain_seed(&self)->u32 {
        fn fold<T>(data:&[T],word:impl Fn(&T)->u32)->u32{
            data.iter().step_by((data.len()/251).max(1)).fold(2166136261,|a,x|(a^word(x)).wrapping_mul(16777619))
        }
        match &self.input.pixels {
            RawPixels::MosaicU16(v)=>fold(v,|x|*x as u32),
            RawPixels::LinearRgba(v)|RawPixels::MosaicF32(v)=>fold(v,|x|x.to_bits()),
            RawPixels::FoveonRgbU16(v)=>fold(v,|x|x[1] as u32),
            RawPixels::Unavailable(_)=>0,
        }
    }

    /// Pack an LDR RGB decoder's normalized samples and import profile. Color
    /// Input applies the transfer curve after the source-side operations.
    pub fn from_ldr_raster(
        image: lx_core::ImageF32, exif_orientation: u8, icc: Option<Vec<u8>>,
    ) -> Result<Self> {
        use lx_op_colorin::ProfileKind;
        if image.channels != 4 || image.w == 0 || image.h == 0 {
            return Err(Error::new(ErrorKind::RawDecoder, "expected a packed RGBA raster"));
        }
        let input_profile_type = Some(if icc.is_some() { ProfileKind::EmbeddedIcc } else { ProfileKind::Srgb } as i32);
        Ok(Self {
            input: RawInput {
                pixels: RawPixels::LinearRgba(image.data),
                width: image.w, height: image.h, crop: [0; 4], black: 0,
                black_separate: [0; 4], white: 1, filters: 0, xtrans: None,
                white_balance: [1.0; 4], fuji_rotation_pos: 0, pixel_aspect_ratio: 1.0,
            },
            metadata: ImageMetadata {
                ldr: true, input_profile_type,
                orientation: lx_op_flip::exif_to_flip_bits(i32::from(exif_orientation)),
                ..Default::default()
            },
            cache_id: next_source_id(),
            noise_stats: Default::default(),
            corrected_mosaic: Default::default(),
            export_highlight_override: None,
            lens_data: None,
            raster_profile: icc,
        })
    }

    /// Load the calibration data before constructing the image's history.
    pub fn load_lens(
        &mut self,
        path: &Path,
        database: Arc<lens::Database>,
    ) -> std::result::Result<(), String> {
        let embedded = lens::embedded::extract_embedded(path, lens::embedded::ExifPass::Additional)
            .map_err(|error| format!("read lens metadata: {error}"))?;
        let [left, top, right, bottom] = self.input.crop;
        let dimensions = [
            (self.input.width - left - right) as i32,
            (self.input.height - top - bottom) as i32,
        ];
        let (defaults, _) = lens::prepare(&database, self.lens_image(dimensions), None, embedded.as_ref());
        self.metadata.embedded_lens_correction = embedded.is_some();
        self.metadata.lens_match = Some(lx_history::LensMatch {
            lens: defaults.lensfun().lens,
            crop_factor: defaults.crop,
            scale: defaults.scale,
            target_geometry: defaults.target_geometry,
        });
        self.lens_data = Some((database, embedded));
        self.cache_id = next_source_id();
        Ok(())
    }

    pub(crate) fn lens_image(&self, dimensions: [i32; 2]) -> lens::ImageMetadata<'_> {
        let image = &self.metadata;
        lens::ImageMetadata {
            maker: &image.make,
            model: &image.model,
            lens: &image.lens,
            crop: image.exif_crop_factor,
            focal: image.focal_length,
            aperture: image.aperture,
            focus_distance: image.focus_distance,
            monochrome: image.monochrome,
            processed_size: dimensions,
        }
    }

    /// Crop factor of the picture for a lens profile, 0 when unknown.
    pub fn format_factor(&self) -> f32 {
        let known = |f: &f32| f.is_finite() && *f > 0.;
        let m = &self.metadata;
        [m.exif_crop_factor, m.focal_plane_factor].into_iter().find(known)
            .or_else(|| {
                let (database, _) = self.lens_data.as_ref()?;
                database.find_cameras(Some(&m.make), Some(&m.model)).first().map(|c| c.crop_factor).filter(known)
            })
            .unwrap_or_default()
    }

    pub fn history(&self, options: LoadOptions<'_>) -> lx_history::Result<History> {
        History::load(self.metadata.clone(), options)
    }

    /// Apply the pinned Export oracle's maker-note interpretation to a copy of
    /// the import bias. The Develop metadata and history retain their values.
    pub fn export_highlight_bias(&self, native_bias: f32) -> f32 {
        self.export_highlight_override.unwrap_or(native_bias)
    }

    fn without_stock_buffer(input: RawInput) -> Self {
        // Develop starts from dt_image_init's RAW descriptor when mipmap
        // loading fails. Do not feed decoded sensor values to those defaults.
        Self {
            input,
            metadata: ImageMetadata {
                raw: true,
                raw_prepare: true,
                matrix_correction: true,
                sensor_white_point: 16384,
                exif_crop_factor: 1.0,
                orientation: -1,
                input_profile_type: Some(lx_op_colorin::ProfileKind::StandardMatrix as i32),
                ..Default::default()
            },
            cache_id: next_source_id(),
            noise_stats: Default::default(),
            corrected_mosaic: Default::default(),
            export_highlight_override: None,
            lens_data: None,
            raster_profile: None,
        }
    }
}

/// Import RAW sensor data and the initial history inputs in one decoder pass.
pub fn open(path: &Path, workers: usize) -> Result<RawSource> {
    let format = path.extension().and_then(|ext| ext.to_str());
    let bytes = io::read_file(path)?;
    if bytes.starts_with(b"FOVb") {
        return Ok(RawSource::without_stock_buffer(decode_foveon(&bytes)?));
    }
    let (input, (mut metadata, export_highlight_override)) =
        if format.is_some_and(|ext| ext.eq_ignore_ascii_case("cr3")) {
            decode_cr3(&bytes, workers, |cr3| (cr3_metadata(cr3), None))?
        } else {
            match decode_rawspeed(&bytes, workers, rawspeed_metadata) {
                Ok(decoded) => decoded,
                Err(error) if phase_one_without_stock_buffer(&bytes, &error) => {
                    return Ok(RawSource::without_stock_buffer(RawInput {
                        pixels: RawPixels::Unavailable(error),
                        width: 0, height: 0, crop: [0; 4],
                        black: 0, black_separate: [0; 4], white: 0,
                        filters: 0, xtrans: None, white_balance: [1.0; 4],
                        fuji_rotation_pos: 0, pixel_aspect_ratio: 1.0,
                    }));
                }
                Err(error) => return Err(error),
            }
        };

    let mosaic = !matches!(input.pixels, RawPixels::LinearRgba(_));
    metadata.raw = input.filters != 0;
    // Darktable marks non-CFA input as S_RAW and still runs rawprepare.
    metadata.raw_prepare = metadata.raw || !mosaic;
    metadata.matrix_correction = metadata.raw_prepare && !metadata.mono_sraw;
    metadata.filters = input.filters;
    metadata.four_bayer = matches!(
        input.filters,
        0xb4b4_b4b4
            | 0x4b4b_4b4b
            | 0x1e1e_1e1e
            | 0xe1e1_e1e1
            | 0x6363_6363
            | 0x3636_3636
            | 0x9c9c_9c9c
            | 0xc9c9_c9c9
    );
    metadata.crop_ltrb = input.crop.map(|n| n as i32);
    metadata.sensor_black_levels = input.black_separate;
    metadata.sensor_white_point = input.white;
    metadata.fuji_rotation = input.fuji_rotation_pos;
    metadata.camera_white_balance = Some(input.white_balance);
    metadata.raw_buffer = Some(RawBuffer {
        width: input.width,
        height: input.height,
        channels: if mosaic { 1 } else { 4 },
        floating_point: metadata.hdr || !mosaic,
        hdr_flag: metadata.hdr,
        ..Default::default()
    });
    Ok(RawSource {
        input,
        metadata,
        cache_id: next_source_id(),
        noise_stats: Default::default(),
        corrected_mosaic: Default::default(),
        export_highlight_override,
        lens_data: None,
        raster_profile: None,
    })
}

fn phase_one_without_stock_buffer(bytes: &[u8], error: &Error) -> bool {
    if bytes.get(8..12) != Some(b"IIII")
        || error.kind != ErrorKind::RawDecoder
        || !matches!(error.message.as_str(), "Unsupported RawFormat: 5" | "Camera not supported (explicit). Sorry.")
    {
        return false;
    }
    let Ok(root) = Buffer::new(bytes).and_then(TiffRoot::parse) else { return false };
    let Ok((make, model)) = root.camera_id() else { return false };
    matches!(make.as_ref(), "Phase One" | "Phase One A/S")
        && (error.message == "Unsupported RawFormat: 5" || model == "H 25")
}

fn rawspeed_metadata(bytes: &[u8], image: &RawImage) -> (ImageMetadata, Option<f32>) {
    let decoded = &image.metadata;
    let mono_sraw = !image.is_cfa && image.cpp() == 1;
    let mut metadata = ImageMetadata {
        make: decoded.make.clone(),
        model: decoded.model.clone(),
        iso: decoded.iso_speed as f32,
        standard_camera_matrix: Some(rawspeed_matrix(&decoded.color_matrix)),
        hdr: image.data_type() == RawImageType::F32,
        mono_sraw,
        monochrome: mono_sraw,
        monochrome_sensor: mono_sraw,
        monochrome_for_presets: mono_sraw,
        ..Default::default()
    };
    let tiff = tiff_payload(bytes).and_then(|bytes| TiffRoot::parse(Buffer::new(bytes).ok()?).ok());
    if let Some(tiff) = &tiff {
        let root = &tiff.ifd;
        let entry = |tag| root.entry_recursive(tag);
        let text = |tag| {
            entry(tag)
                .and_then(|entry| entry.get_string().ok())
                .map(|s| {
                    String::from_utf8_lossy(s)
                        .trim_end_matches('\0')
                        .trim()
                        .to_owned()
                })
        };
        let number = |tag| entry(tag).and_then(|entry| entry.get_float(0).ok());
        if let Some(make) = text(TiffTag::MAKE) {
            metadata.make = make;
        }
        if let Some(model) = text(TiffTag::MODEL) {
            metadata.model = model;
        }
        if let Some(iso) = entry(TiffTag::ISOSPEEDRATINGS)
            .and_then(|entry| entry.get_float(u32::from(entry.count > 1)).ok())
        {
            metadata.iso = iso;
        }
        if matches!(metadata.iso, 0.0 | 65535.0)
            && matches!(metadata.make.as_str(), "SONY" | "Canon")
        {
            metadata.iso = number(TiffTag::RECOMMENDEDEXPOSUREINDEX).unwrap_or(metadata.iso);
        }
        metadata.orientation = lx_op_flip::exif_to_flip_bits(
            raw_tiff_orientation(root).or_else(|| number(TiffTag::ORIENTATION).map(|n| n as i32))
                .unwrap_or(0),
        );
        metadata.exposure = number(TiffTag::EXPOSURETIME)
            .or_else(|| number(TiffTag::SHUTTERSPEEDVALUE).map(|ev| (-ev).exp2()))
            .unwrap_or(0.0);
        metadata.aperture = number(TiffTag::FNUMBER)
            .or_else(|| number(TiffTag::APERTUREVALUE).map(|ev| (ev / 2.0).exp2()))
            .unwrap_or(0.0);
        metadata.focal_length = number(TiffTag::FOCALLENGTH).unwrap_or(0.0);
        metadata.exif_crop_factor = format_factor(metadata.focal_length, number(TiffTag(0xa405)));
        metadata.focus_distance = number(TiffTag(0x9206)).unwrap_or_default();
        metadata.focal_plane_factor =
            focal_plane_factor([0xa002, 0xa003, 0xa20e, 0xa20f, 0xa210].map(|tag| number(TiffTag(tag))));
        metadata.exposure_bias = number(TiffTag::EXPOSUREBIASVALUE)
            .or_else(|| {
                if !matches!(bytes.get(..4)?, b"IIU\0" | b"MM\0U") {
                    return None;
                }
                tiff.exif_entry_from_pointer(TiffTag::EXPOSUREBIASVALUE)?
                    .get_float(0)
                    .ok()
            })
            .unwrap_or(0.0);
        if metadata.make.eq_ignore_ascii_case("Fujifilm") {
            let tag = |id| maker_entry(root,MakerNote::Fujifilm,id)
                .and_then(|entry| entry.get_u32(0).ok());
            metadata.highlight_preservation_ev = fuji_preservation(tag(0x1403),
                bytes.starts_with(b"FUJIFILMCCD-RAW ").then(|| tag(0x140b)).flatten());
        }
        metadata.lens = text(TiffTag(0xa434)).unwrap_or_default();
        if let Some(ifd) = root.sub_ifds().first() {
            if ifd.entry(TiffTag::DNGVERSION).is_ok() {
                metadata.embedded_camera_matrix = DngCalibration::from_ifd(ifd).embedded_matrix();
                metadata.embedded_d65_matrix = metadata.embedded_camera_matrix.is_some();
            }
        }
    }
    let camera = CameraData::bundled().identify_rawspeed(&metadata.make, &metadata.model, decoded);
    metadata.camera_make = camera.maker.into_owned();
    metadata.camera_model = camera.model.into_owned();
    metadata.camera_alias = camera.alias.into_owned();
    let export_highlight_override = tiff
        .as_ref()
        .and_then(|tiff| export_highlight_override(&tiff.ifd, &metadata.camera_make));
    (metadata, export_highlight_override)
}

fn raw_tiff_orientation(root: &TiffIfd<'_>) -> Option<i32> {
    // Exiv2's IFD1 tags are in the Thumbnail namespace. On files such as
    // Sinar STI it holds the CFA itself, and its orientation overrides IFD0.
    let raw_ifd = root.sub_ifds().get(1)?;
    let photometric = raw_ifd.entry(TiffTag::PHOTOMETRICINTERPRETATION).ok()?.get_u32(0).ok()?;
    if photometric != 32803 {
        return None;
    }
    raw_ifd.entry(TiffTag::ORIENTATION).ok()?.get_u32(0).ok().map(|value| value as i32)
}

fn maker_entry<'a, 'raw>(
    root: &'a TiffIfd<'raw>,
    namespace: MakerNote,
    tag: u16,
) -> Option<&'a TiffEntry<'raw>> {
    let tag = TiffTag(tag);
    root.ifds_with_tag(tag)
        .into_iter()
        .find(|ifd| ifd.maker_note() == Some(namespace))
        .and_then(|ifd| ifd.entry(tag).ok())
}

fn export_highlight_override(root: &TiffIfd<'_>, maker: &str) -> Option<f32> {
    if maker.eq_ignore_ascii_case("Pentax") || maker.eq_ignore_ascii_case("Ricoh") {
        let entry = maker_entry(root, MakerNote::Pentax, 0x0069)?;
        if entry.count == 0 {
            return Some(0.0);
        }
        // export_exif.cc checks the first digit of the decimal rendering of
        // the first Undefined byte, including multi-digit byte values.
        let first = entry.get_byte(0).ok()?;
        return Some(f32::from(u8::from(matches!(first, 1 | 10..=19 | 100..=199))));
    }
    None
}

fn format_factor(focal: f32, equivalent: Option<f32>) -> f32 {
    equivalent.map(|mm| mm / focal)
        .filter(|factor| factor.is_finite() && *factor > 0.0)
        .unwrap_or_default()
}

/// Crop factor of a picture `width` x `height` with `x`, `y` pixels per `unit`.
fn focal_plane_factor([width, height, x, y, unit]: [Option<f32>; 5]) -> f32 {
    let factor = || {
        let mm = match unit.unwrap_or(2.) as u32 {
            2 => 25.4,
            3 => 10.,
            4 => 1.,
            5 => 0.001,
            _ => return None,
        };
        let (w, h) = (width? / x? * mm, height? / y? * mm);
        // Some cameras write other numbers here.
        let shape = w.max(h) / w.min(h);
        Some(36f32.hypot(24.) / w.hypot(h)).filter(|f| (0.4..=8.).contains(f) && (1.0..=2.5).contains(&shape))
    };
    factor().unwrap_or_default()
}

#[test]
fn sensor_format_from_pixel_density() {
    let factor = |v: [f32; 5]| focal_plane_factor(v.map(Some));
    assert!((factor([5472., 3648., 5472000. / 1415., 3648000. / 943., 2.]) - 1.004).abs() < 0.01);
    assert!((factor([4000., 2250., 4000. / 2.23, 2250. / 1.254, 3.]) - 1.69).abs() < 0.01);
    assert_eq!(factor([6000., 4000., 0., 0., 2.]), 0.);
    assert_eq!(factor([6000., 4000., 72., 72., 2.]), 0.);
    assert_eq!(focal_plane_factor([None; 5]), 0.);
}

fn cr3_metadata(cr3: &Cr3<'_>) -> ImageMetadata {
    let exposure = cr3.metadata.exif_exposure().unwrap_or_default();
    let root = cr3
        .metadata
        .ifd0
        .and_then(|data| TiffDirectory::from_cr3(data).ok());
    let exif = cr3
        .metadata
        .exif
        .and_then(|data| TiffDirectory::from_cr3(data).ok());
    let number = |directory: Option<&TiffDirectory<'_>>, id| {
        directory?
            .tags()
            .filter_map(|tag| tag.ok())
            .find(|tag| tag.id == id)?
            .real(0)
    };
    let orientation = number(root.as_ref(), 0x0112).unwrap_or(0.0) as i32;
    let camera = CameraData::bundled().identify(cr3.idata.make, &cr3.idata.model);
    ImageMetadata {
        make: cr3.idata.make.to_owned(),
        model: cr3.idata.model.clone(),
        camera_make: camera.maker.into_owned(),
        camera_model: camera.model.into_owned(),
        camera_alias: camera.alias.into_owned(),
        iso: exposure.iso,
        exposure: exposure.shutter,
        aperture: exposure.aperture,
        focal_length: exposure.focal_length,
        exif_crop_factor: format_factor(exposure.focal_length, Some(cr3.lens.focal_length_35mm.into())),
        focus_distance: number(exif.as_ref(), 0x9206).unwrap_or_default() as f32,
        focal_plane_factor: focal_plane_factor(
            [0xa002, 0xa003, 0xa20e, 0xa20f, 0xa210].map(|tag| number(exif.as_ref(), tag).map(|v| v as f32)),
        ),
        lens: String::from_utf8_lossy(&cr3.lens.model).trim_end_matches('\0').to_owned(),
        exposure_bias: number(exif.as_ref(), 0x9204).unwrap_or(0.0) as f32,
        // common/exif.cc derives Develop's Canon highlight compensation from
        // Auto Lighting Optimizer in the file's CMT3 MakerNote, tag 0x4018.
        highlight_preservation_ev: cr3.metadata.maker_note
            .and_then(|data| TiffDirectory::from_cr3(data).ok())
            .and_then(|directory| directory.tags().filter_map(|tag| tag.ok())
                .find(|tag| tag.id == 0x4018))
            .and_then(|tag| tag.real(2))
            .map_or(0.0, |state| match state {
                0.0 => 0.50,
                1.0 => 0.33,
                2.0 => 0.66,
                _ => 0.0,
            }),
        orientation: lx_op_flip::exif_to_flip_bits(orientation),
        standard_camera_matrix: Some(std::array::from_fn(|i| cr3.color.cam_xyz[i / 3][i % 3])),
        ..Default::default()
    }
}

fn tiff_payload(bytes: &[u8]) -> Option<&[u8]> {
    if !bytes.starts_with(b"FUJIFILMCCD-RAW ") {
        return Some(bytes);
    }
    let start = u32::from_be_bytes(bytes.get(84..88)?.try_into().ok()?) as usize;
    let len = u32::from_be_bytes(bytes.get(88..92)?.try_into().ok()?) as usize;
    let jpeg = bytes.get(start..start.checked_add(len)?)?;
    let mut markers = jpeg.strip_prefix(&[0xff, 0xd8])?;
    while let Some(marker) = markers.get(..4) {
        match marker[..2] {
            [0xff, 0xff] => {
                markers = &markers[1..];
                continue;
            }
            [0xff, 0xda | 0xd9] => return None,
            [0xff, _] => (),
            _ => return None,
        }
        let len = usize::from(u16::from_be_bytes([marker[2], marker[3]]));
        let end = len.checked_add(2)?;
        if let Some(tiff) = markers.get(4..end)?.strip_prefix(b"Exif\0\0") {
            if marker[1] == 0xe1 {
                return Some(tiff);
            }
        }
        markers = markers.get(end..)?;
    }
    None
}


// common/exif.cc:1179–1187. Manual DR100 also takes priority over Auto.
fn fuji_preservation(manual: Option<u32>, automatic: Option<u32>) -> f32 {
    match manual.or(automatic) {
        Some(200) => 1.,
        Some(400) => 2.,
        _ => 0.,
    }
}

#[test]
fn fuji_dynamic_range_precedence() {
    for (manual,auto,ev) in [
        (None,None,0.),(None,Some(100),0.),(None,Some(200),1.),(None,Some(400),2.),
        (Some(100),Some(400),0.),(Some(200),Some(400),1.),(Some(400),Some(200),2.)
    ] {
        assert_eq!(fuji_preservation(manual,auto),ev);
    }
}

#[test]
#[ignore="Set LX_RAF_CORPUS to a directory of RAF files"]
fn fuji_dynamic_range_corpus() {
    use sha2::{Digest,Sha256};
    fn check(dir:&Path, count:&mut usize) {
        for item in std::fs::read_dir(dir).unwrap() {
            let path=item.unwrap().path();
            if path.is_dir() {check(&path,count); continue;}
            if !path.extension().is_some_and(|s|s.eq_ignore_ascii_case("raf")) {continue}
            *count+=1;
            let bytes=std::fs::read(&path).unwrap();
            let before=Sha256::digest(&bytes);
            let tiff=TiffRoot::parse(Buffer::new(tiff_payload(&bytes).unwrap()).unwrap()).unwrap();
            let tag=|id|maker_entry(&tiff.ifd,MakerNote::Fujifilm,id).and_then(|v|v.get_u32(0).ok());
            let (manual,auto)=(tag(0x1403),tag(0x140b));
            let ev=fuji_preservation(manual,auto);
            let name=path.file_name().unwrap().to_string_lossy();
            eprintln!("RAF {name} manual={manual:?} auto={auto:?} delta={}",ev-fuji_preservation(manual,None));
            if name.contains("X100T") || ev!=fuji_preservation(manual,None) {
                let source=open(&path,32).unwrap();
                assert_eq!(source.metadata.highlight_preservation_ev,ev);
                assert_eq!(source.export_highlight_bias(ev),ev);
                if name.contains("X100T") {assert_eq!(ev,1.);}
            }
            assert_eq!(before,Sha256::digest(std::fs::read(&path).unwrap()));
        }
    }
    let mut count=0;
    check(Path::new(&std::env::var_os("LX_RAF_CORPUS").unwrap()),&mut count);
    assert!(count>0);
    eprintln!("{count} RAF originals verified");
}
