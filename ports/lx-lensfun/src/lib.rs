//! Safe Rust API for Lensfun 0.3.4.

#![deny(unsafe_code)]

mod color;
mod database;
mod descriptions;
mod interpolation;
mod lens;
mod modifier;
#[allow(unsafe_code)]
mod modifier_sse;
mod projection;
mod save;
mod text;
mod unicode;

pub use color::{ColorError, ComponentRole, ComponentRoles, PixelFormat, PixelsMut};
pub use database::{Database, DatabaseSources, LoadError, Match, SearchFlags};
pub use descriptions::{ModelDescription, Parameter};
pub use lens::*;
pub use modifier::{Coord, Modifier, ModifierSettings, ModifyFlags, OutputTooShort, SubpixelCoord};
pub use text::LocalizedString;
