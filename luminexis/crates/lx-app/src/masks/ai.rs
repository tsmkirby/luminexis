//! First-use model consent and full-resolution local inference.

use lx_ai::{
    Depth, Model, Prompt, Provider, Rgb8, SAM, SAM3, SKY, SUBJECT, Sam, Sam3, Sky, Store, Subject,
    masks, sam3,
};
use lx_core::ImageF32;
use lx_semantic::masks::{AiKind, Raster};
use std::path::PathBuf;

pub(crate) fn model(kind: AiKind) -> &'static Model {
    match kind {
        AiKind::Subject | AiKind::Background => &SUBJECT,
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
    let model = model(kind);
    let store = Store::user().map_err(super::error)?;
    let note = model.license_note();
    Ok((!store.have(model)
        || !std::fs::read_to_string(store.dir(model).join(model.license_file()))
            .is_ok_and(|saved| saved == note))
    .then_some(note))
}

fn providers(kind: AiKind) -> &'static [Provider] {
    if cfg!(all(windows, target_arch = "x86_64"))
        && matches!(kind, AiKind::Object | AiKind::Sky)
        && Provider::is_available(Provider::WebGpu)
    {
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
    let model = model(kind);
    let store = if let Some(folder) = offline_models() {
        let store = Store::read_only(folder, crate::data_dir().join("mask-ai-records"))
            .map_err(super::error)?;
        store.verify(model).map_err(super::error)?;
        store
    } else {
        let store = Store::user().map_err(super::error)?;
        store
            .install_model(
                model.id,
                |license| consent.as_deref() == Some(license),
                |_| {},
            )
            .map_err(super::error)?;
        store
    };
    let providers = providers(kind);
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
            let mut subject = Subject::load(&store, providers).map_err(super::error)?;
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
            let mut sam = Sam3::load(&store, providers).map_err(super::error)?;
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
            let mut depth = Depth::load(&store, providers, size).map_err(super::error)?;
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
