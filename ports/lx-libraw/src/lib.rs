//! Native LibRaw decoders and RAW image data.

#![forbid(unsafe_code)]

pub mod decoders;
pub mod lifecycle;
pub mod metadata;
pub mod output;
pub mod processing;
pub mod raw2image;
mod tiff;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    UnsupportedFormat,
    MissingRawTrack,
    InvalidAtom,
    InvalidSampleTable,
    InvalidCrxHeader,
    InvalidCrxMedia,
    InvalidRawImage,
    InvalidX3f,
    NonexistentImage,
    Cancelled,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for Error {}

pub fn open_crx_media(data: &[u8], shot_select: u32) -> Result<decoders::cr3::Media<'_>, Error> {
    let decoder = decoders::FAMILIES
        .iter()
        .find(|family| (family.matches)(data))
        .ok_or(Error::UnsupportedFormat)?;
    (decoder.select_media)(data, shot_select)
}
