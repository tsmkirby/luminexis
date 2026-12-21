//! Local AI engines ported from GreyCard 0.14.1 (GPL-3.0-or-later).

pub mod denoise;
pub mod depth;
pub mod fill;
pub mod image;
pub mod landscape;
pub mod matte;
pub mod moving;
pub mod ram;
pub mod refine;
pub mod registry;
pub mod remove;
pub mod runtime;
pub mod sam;
pub mod sam3;
pub mod sky;
pub mod store;
pub mod subject;
mod unpack;
pub mod whole;

pub use denoise::Denoiser;
pub use depth::Depth;
pub use fill::Fill;
pub use image::{Mask, Rgb8, Rgbf};
pub use refine::refine;
pub use registry::{
    DENOISE_BALANCED, DENOISE_BEST, DENOISE_FAST, DENOISE_XTRANS_BALANCED, DENOISE_XTRANS_BEST,
    DENOISE_XTRANS_FAST, DENOISERS, DEPTH, FILL, Kind, MODELS, Model, REMOVE, REMOVE_FAST, RETIRED,
    Retired, Runtime, SAM, SAM3, SKY, SUBJECT, SUBJECT_WEBGPU, UNLISTED, XTRANS_DENOISERS,
    cpu_runtime, denoiser, denoiser_for, for_mosaic, model, takes_xtrans, tier_of,
};
pub use remove::Remove;
pub use runtime::Provider;
pub use sam::{Prompt, Sam};
pub use sam3::{Encodings, Person, Piece, Presets, Route, Sam3, Signature};
pub use sky::Sky;
pub use store::{Progress, Store};
pub use subject::Subject;

mod error;
mod fs;
mod guided;
pub mod raw;
pub mod sensor;
#[cfg(test)]
mod testing;

mod sites;
pub use error::Error as InputError;
pub mod masks;
