use crate::error::{Error, Result};

/// One color filter of a color filter array.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CfaColor {
    Red,
    Green,
    Blue,
    /// Emerald, cyan, magenta, yellow, white: anything a 3x3 matrix does not
    /// model. Carries the backend's own code for diagnostics.
    Other(u8),
}

impl CfaColor {
    /// Index of this color in an RGB triple, if it has one.
    pub fn rgb_index(self) -> Option<usize> {
        match self {
            CfaColor::Red => Some(0),
            CfaColor::Green => Some(1),
            CfaColor::Blue => Some(2),
            CfaColor::Other(_) => None,
        }
    }
}

/// A repeating color filter pattern, row-major.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CfaPattern {
    pub width: usize,
    pub height: usize,
    pub colors: Vec<CfaColor>,
    /// The photosites sit staggered, every other row or column half a
    /// site off the grid (a DNG `CFALayout` other than 1, a Super CCD
    /// body's): the colors still index the stored samples, but no
    /// demosaic of ours reads such a mosaic, so it is
    /// [`Mosaic::Other`] whatever its colors.
    pub staggered: bool,
}

impl CfaPattern {
    pub fn new(width: usize, height: usize, colors: Vec<CfaColor>) -> Result<Self> {
        if width == 0 || height == 0 || colors.len() != width * height {
            return Err(Error::Unsupported(format!(
                "CFA pattern {width}x{height} with {} entries",
                colors.len()
            )));
        }
        Ok(Self {
            width,
            height,
            colors,
            staggered: false,
        })
    }

    /// The pattern with its photosites staggered, or not
    /// ([`Self::staggered`]).
    pub fn with_stagger(self, staggered: bool) -> Self {
        Self { staggered, ..self }
    }

    /// The common 2x2 Bayer layout.
    pub fn rggb() -> Self {
        use CfaColor::*;
        Self {
            width: 2,
            height: 2,
            colors: vec![Red, Green, Green, Blue],
            staggered: false,
        }
    }

    /// Color of the filter over sensor position (`row`, `col`).
    #[inline]
    pub fn color_at(&self, row: usize, col: usize) -> CfaColor {
        self.colors[(row % self.height) * self.width + (col % self.width)]
    }

    /// The pattern as seen from an origin moved right by `dx` and down by
    /// `dy`, for use after cropping.
    pub fn shifted(&self, dx: usize, dy: usize) -> Self {
        let colors = (0..self.height)
            .flat_map(|r| (0..self.width).map(move |c| (r, c)))
            .map(|(r, c)| self.color_at(r + dy, c + dx))
            .collect();
        Self {
            width: self.width,
            height: self.height,
            colors,
            staggered: self.staggered,
        }
    }

    /// True when every filter is red, green or blue.
    pub fn is_rgb(&self) -> bool {
        self.colors.iter().all(|c| c.rgb_index().is_some())
    }

    /// Fujifilm's 6x6 X-Trans layout as seen from its own origin: four
    /// 3x3 blocks, each green at the corners and the center, the two
    /// other colors on its edges, swapped from one block to the next.
    pub fn xtrans() -> Self {
        use CfaColor::{Blue as B, Green as G, Red as R};
        Self {
            width: 6,
            height: 6,
            colors: vec![
                G, B, G, G, R, G, //
                R, G, R, B, G, B, //
                G, B, G, G, R, G, //
                G, R, G, G, B, G, //
                B, G, B, R, G, R, //
                G, R, G, G, B, G, //
            ],
            staggered: false,
        }
    }

    /// True for the X-Trans layout at any of its 36 phases. Every
    /// X-Trans camera has the one layout; a crop, or a camera that
    /// reads its sensor from another corner, only moves its origin
    /// (a mirror or a transpose of it is one of the shifts too).
    pub fn is_xtrans(&self) -> bool {
        if self.width != 6 || self.height != 6 {
            return false;
        }
        let xtrans = Self::xtrans();
        (0..6).any(|dy| (0..6).any(|dx| xtrans.shifted(dx, dy) == *self))
    }
}

/// The pattern as a person would name it: `2x2 RGGB`, or `6x6
/// (X-Trans)` for Fujifilm's layout. A `{:?}` of a 36-entry pattern is
/// no use in a message a user reads; a six-by-six pattern that is not
/// X-Trans is spelled out, since that is the one worth reading.
impl std::fmt::Display for CfaPattern {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}x{}", self.width, self.height)?;
        if self.is_xtrans() {
            return write!(f, " (X-Trans)");
        }
        f.write_str(" ")?;
        for color in &self.colors {
            f.write_str(match color {
                CfaColor::Red => "R",
                CfaColor::Green => "G",
                CfaColor::Blue => "B",
                CfaColor::Other(_) => "?",
            })?;
        }
        Ok(())
    }
}

/// Whether the filters form a standard Bayer layout.
pub fn is_bayer(pattern: &CfaPattern) -> bool {
    use CfaColor::Green;
    if pattern.width != 2 || pattern.height != 2 || !pattern.is_rgb() || pattern.staggered {
        return false;
    }
    let c = |r, col| pattern.color_at(r, col);
    let greens_on_main = c(0, 0) == Green && c(1, 1) == Green && c(0, 1) != c(1, 0);
    let greens_on_anti = c(0, 1) == Green && c(1, 0) == Green && c(0, 0) != c(1, 1);
    greens_on_main || greens_on_anti
}

