//! Read-only colour measurement for linear Rec.2020 previews.

pub mod advice;
pub mod analysis;
pub mod harmony;
pub mod colour;
pub mod rules;
pub mod solve;
pub mod wheel;

pub use analysis::{Analysis, AnalysisError, analyse_rgb, analyse_rgba};
pub use wheel::{ang_diff, oklab_to_wheel, wheel_name, wheel_to_oklab};
