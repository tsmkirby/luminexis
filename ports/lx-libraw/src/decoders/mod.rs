pub mod bayer_buffer;
pub mod canon;
pub mod cr3;
pub mod dng;
pub mod fuji;
pub mod legacy_raw;
pub mod minolta;
pub mod nikon;
pub mod olympus;
pub mod panasonic;
pub mod pentax;
pub mod phase_one;
mod radc;
pub mod samsung;
mod smal;
pub mod sony;
pub mod vintage;
mod word_bits;
pub mod x3f;

pub enum Sensor {
    Mosaic(Vec<u16>),
    Color4(Vec<[u16; 4]>),
}

pub(crate) struct Family {
    pub matches: fn(&[u8]) -> bool,
    pub select_media: for<'a> fn(&'a [u8], u32) -> Result<cr3::Media<'a>, crate::Error>,
}

pub(crate) const FAMILIES: &[Family] = &[cr3::FAMILY];

fn packed_msb12(data: &[u8], count: usize) -> Result<Vec<u16>, crate::Error> {
    let data = data
        .get(..count * 3 / 2)
        .ok_or(crate::Error::InvalidRawImage)?;
    let mut pixels = Vec::with_capacity(count);
    for &[a, b, c] in data.as_chunks::<3>().0 {
        pixels.extend([
            u16::from(a) << 4 | u16::from(b >> 4),
            u16::from(b & 15) << 8 | u16::from(c),
        ]);
    }
    Ok(pixels)
}
