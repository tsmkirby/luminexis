//! CPU transcription of darktable 5.6.2 X-Trans demosaicing.
//! Matches the shipped object on the gated synthetic and X-T5 crop fixtures.
mod markesteijn;
mod vng;
pub use markesteijn::{markesteijn_1pass, markesteijn_3pass};
pub use vng::vng;

pub type XTrans = [[u8; 6]; 6];
pub const TILESIZE: i32 = 122;
pub const BORDER: i32 = 12;

fn fc(pattern: &XTrans, row: i32, col: i32) -> usize {
    pattern[row.rem_euclid(6) as usize][col.rem_euclid(6) as usize] as usize
}
