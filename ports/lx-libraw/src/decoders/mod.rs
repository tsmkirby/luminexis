pub mod cr3;
pub mod dng;
pub mod x3f;

pub(crate) struct Family {
    pub matches: fn(&[u8]) -> bool,
    pub select_media: for<'a> fn(&'a [u8], u32) -> Result<cr3::Media<'a>, crate::Error>,
}

pub(crate) const FAMILIES: &[Family] = &[cr3::FAMILY];
