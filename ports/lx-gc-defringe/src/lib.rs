// SPDX-License-Identifier: GPL-3.0-or-later
// Derived from GreyCard 0.14.1 by Jess Olmstead and contributors.

//! GreyCard defringe on interleaved linear Rec.2020 RGB.

mod color;
mod defringe;
mod gaussian;
mod mean;
mod sum;

pub use color::{LMS_TO_LAB, Oklab};
pub use defringe::*;
pub use mean::{MeanStrip, mean_deviation};
