//! Shared image buffer and error type.

use std::fmt;

/// Packed floating-point image. `data` is row-major, length `w * h * channels`.
#[derive(Clone, Debug, PartialEq)]
pub struct ImageF32 {
    pub w: u32,
    pub h: u32,
    pub channels: u32,
    pub data: Vec<f32>,
}

impl ImageF32 {
    pub fn new(w: u32, h: u32, channels: u32, data: Vec<f32>) -> Result<Self, Error> {
        if channels == 0 {
            return Err(Error::new("channels must be non-zero"));
        }
        let need = (w as usize)
            .checked_mul(h as usize)
            .and_then(|n| n.checked_mul(channels as usize))
            .ok_or_else(|| Error::new("image dimensions overflow"))?;
        if data.len() != need {
            return Err(Error::new(format!(
                "ImageF32 data len {} != {w}*{h}*{channels}",
                data.len()
            )));
        }
        Ok(Self {
            w,
            h,
            channels,
            data,
        })
    }
}

#[derive(Debug)]
pub struct Error {
    message: String,
}

impl Error {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Error {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_a_short_buffer() {
        let err = ImageF32::new(2, 2, 4, vec![0.0; 4]).unwrap_err();
        assert!(err.to_string().contains("data len"));
    }

    #[test]
    fn accepts_a_packed_buffer() {
        let img = ImageF32::new(2, 2, 4, vec![0.0; 16]).unwrap();
        assert_eq!((img.w, img.h, img.channels), (2, 2, 4));
    }
}
/// Develop sharpening defaults in Amount, Radius, Detail, Masking order.
/// Calibrated in P4-95 and pending owner review.
pub const PENDING_REVIEW_SHARPENING_DEFAULTS: [f32; 4] = [0.0, 1.0, 25.0, 55.0];

