//! Native LibRaw port. The CR3 entry point exposes the selected CRX sample
//! and reconstructs its sensor mosaic.

#![forbid(unsafe_code)]

pub mod decoders;
pub mod raw2image;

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
