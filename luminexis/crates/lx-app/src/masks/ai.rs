//! First-use model consent and full-resolution local inference.

use lx_ai::{
    Depth, Model, Prompt, Provider, Rgb8, SAM, SAM3, SKY, SUBJECT_WEBGPU, Sam, Sam3, Sky, Store,
    Subject, depth, masks, sam3, subject,
};
use lx_core::ImageF32;
use lx_semantic::masks::{AiKind, Raster};
use std::path::PathBuf;

fn model(kind: AiKind, store: &Store, providers: &[Provider], offline: bool) -> &'static Model {
    match kind {
        AiKind::Subject | AiKind::Background => {
            let unavailable: &[&str] = if offline { &[SUBJECT_WEBGPU.id] } else { &[] };
            subject::model_for(Some(store), providers, unavailable)
        }
        AiKind::Sky => &SKY,
        AiKind::Object => &SAM,
        AiKind::People => &SAM3,
        AiKind::Depth => &lx_ai::DEPTH,
    }
}

pub(crate) fn offline_models() -> Option<PathBuf> {
    std::env::var_os("LX_MASK_MODELS").map(PathBuf::from)
}

pub(crate) fn notice(kind: AiKind) -> Result<Option<String>, String> {
    if offline_models().is_some() {
        return Ok(None);
    }
    let store = Store::user().map_err(super::error)?;
    let model = model(kind, &store, providers(), false);
    let note = model.license_note();
    Ok((!store.have(model)
        || !std::fs::read_to_string(store.dir(model).join(model.license_file()))
            .is_ok_and(|saved| saved == note))
    .then_some(note))
}

fn providers() -> &'static [Provider] {
    if cfg!(all(windows, target_arch = "x86_64")) && Provider::is_available(Provider::WebGpu) {
        &[Provider::WebGpu, Provider::Cpu]
    } else {
        &[Provider::Cpu]
    }
}

pub(crate) fn run(
    source: &ImageF32,
    kind: AiKind,
    point: Option<[f32; 2]>,
    consent: Option<String>,
) -> Result<Raster, String> {
    let providers = providers();
    let offline = offline_models();
    let store = match &offline {
        Some(folder) => Store::read_only(folder, crate::data_dir().join("mask-ai-records")),
        None => Store::user(),
    }
    .map_err(super::error)?;
    let model = model(kind, &store, providers, offline.is_some());
    if offline.is_some() {
        store.verify(model).map_err(super::error)?;
    } else {
        store
            .install_model(
                model.id,
                |license| consent.as_deref() == Some(license),
                |_| {},
            )
            .map_err(super::error)?;
    }
    let size = (source.w as usize, source.h as usize);
    let mut display = vec![0u8; size.0 * size.1 * 4];
    crate::display::encode_rgba8(source, &crate::display::EncodeLut::new(), &mut display);
    let picture = Rgb8::new(
        size.0,
        size.1,
        display
            .chunks_exact(4)
            .flat_map(|p| [p[0], p[1], p[2]])
            .collect(),
    );
    let weights = match kind {
        AiKind::Subject | AiKind::Background => {
            let mut subject =
                Subject::load_model(&store, model, providers).map_err(super::error)?;
            let matte = masks::subject(&mut subject, &picture, size).map_err(super::error)?;
            if kind == AiKind::Background {
                masks::background(&matte)
            } else {
                matte
            }
        }
        AiKind::Sky => {
            let prior = Sky::load(&store, providers)
                .and_then(|mut sky| sky.prior(&picture))
                .map_err(super::error)?;
            let linear = lx_ai::image::WorkingImage::from_data(
                size.0,
                size.1,
                source
                    .data
                    .chunks_exact(4)
                    .flat_map(|p| [p[0], p[1], p[2]])
                    .collect(),
            )
            .map_err(super::error)?;
            let luma = picture.luma();
            let frame = lx_ai::sky::Frame {
                display: &picture,
                luma: &luma,
                linear: &linear,
            };
            masks::sky(&prior, &frame, &[], None, size, &mut Default::default())
                .map_err(super::error)?
        }
        AiKind::Object => {
            let [x, y] = point.ok_or("Click inside an object")?;
            let mut sam = Sam::load(&store, providers).map_err(super::error)?;
            let embedding = sam.embed(&picture).map_err(super::error)?;
            masks::object(
                &mut sam,
                &embedding,
                &[Prompt::Point {
                    x,
                    y,
                    positive: true,
                }],
                &picture,
                size,
            )
            .map_err(super::error)?
        }
        AiKind::People => {
            let presets = sam3::Presets::of(&store).map_err(super::error)?;
            // Half-precision image encoding on WebGPU can move presence past
            // GreyCard's comparison bound. The decoder meets it with CPU features.
            let mut sam = Sam3::load_with_providers(&store, &[Provider::Cpu], providers)
                .map_err(super::error)?;
            let luma = picture.luma();
            let mut crop = |rect: sam3::Rect| {
                let mut pixels = Vec::with_capacity((rect.x1 - rect.x0) * (rect.y1 - rect.y0) * 3);
                for y in rect.y0..rect.y1 {
                    pixels.extend_from_slice(
                        &picture.data[(y * size.0 + rect.x0) * 3..(y * size.0 + rect.x1) * 3],
                    );
                }
                Rgb8::new(rect.x1 - rect.x0, rect.y1 - rect.y0, pixels)
            };
            let mut encodings = sam3::Encodings::new(2);
            let mut frame = sam3::Picture {
                preview: &picture,
                luma: &luma,
                size,
                key: 0,
                region: &mut crop,
                encodings: &mut encodings,
                matte: None,
            };
            let pieces = sam3::find(
                &mut sam,
                &presets,
                &mut frame,
                sam3::Route::Whole,
                sam3::PERSON,
                None,
            )
            .map_err(super::error)?;
            masks::people_parts(&pieces, size, size)
        }
        AiKind::Depth => {
            let input_size = depth::input_size(size.0, size.1);
            let mut depth = Depth::load(&store, providers, input_size).map_err(super::error)?;
            let values = masks::depth_map(&mut depth, &picture, size).map_err(super::error)?;
            return Ok(Raster {
                width: source.w,
                height: source.h,
                values: values.into(),
            });
        }
    };
    let values = weights
        .data
        .into_iter()
        .map(|v| (v.clamp(0.0, 1.0) * 65535.0).round() as u16)
        .collect();
    Ok(Raster {
        width: source.w,
        height: source.h,
        values,
    })
}
