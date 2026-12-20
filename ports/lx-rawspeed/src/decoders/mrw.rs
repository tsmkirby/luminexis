// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported from the vendored RawSpeed decoders/MrwDecoder.cpp.

use crate::adt::{Point, Rectangle};
use crate::bitstreams::BitOrder;
use crate::decoders::{
    decoder_error, DecoderInput, DecoderState, Family, RawDecoder, Registration,
};
use crate::io::{Buffer, ByteStream, Endianness};
use crate::metadata::CameraMetadata;
use crate::tiff::TiffRoot;
use crate::uncompressed::Uncompressed;
use crate::Result;

pub(super) const REGISTRATION: Registration = Registration {
    family: Family::Mrw,
    check_tiff: None,
    construct,
};

fn construct(input: DecoderInput<'_>) -> Result<Box<dyn RawDecoder + '_>> {
    let DecoderInput::File(file) = input else {
        return Err(decoder_error("Invalid MRW decoder input"));
    };
    Ok(Box::new(MrwDecoder::new(file)?))
}

struct MrwDecoder<'a> {
    root: Option<TiffRoot<'a>>,
    data: Buffer<'a>,
    width: u32,
    height: u32,
    bpp: u8,
    packed: bool,
    wb: Option<[f32; 4]>,
    state: DecoderState,
}

impl<'a> MrwDecoder<'a> {
    fn new(file: Buffer<'a>) -> Result<Self> {
        if !file.bytes().starts_with(b"\0MRM") {
            return Err(decoder_error(
                "This isn't actually a MRW file, why are you calling me?",
            ));
        }
        let mut bs = ByteStream::new(file, Endianness::Big);
        bs.skip(4)?;
        let header_size = bs.get::<u32>()?;
        bs.peek_stream(header_size)?;
        let data_offset = 8u32
            .checked_add(header_size)
            .ok_or_else(|| decoder_error("MRW header size overflow"))?;
        let mut bs = bs.substream(0, data_offset)?;
        bs.skip(8)?;
        let (mut width, mut height, mut bpp, mut packed) = (0, 0, 0, false);
        let (mut root, mut wb) = (None, None);
        while bs.remaining() != 0 {
            let tag = bs.get::<u32>()?;
            let len = bs.get::<u32>()?;
            bs.peek_stream(len)?;
            if len == 0 {
                return Err(decoder_error("Found entry of zero length, MRW is corrupt."));
            }
            let start = bs.position();
            match tag {
                0x505244 => {
                    bs.skip(8)?;
                    height = u32::from(bs.get::<u16>()?);
                    width = u32::from(bs.get::<u16>()?);
                    if width == 0 || height == 0 || width > 3280 || height > 2456 {
                        return Err(decoder_error(format!(
                            "Unexpected image dimensions found: ({width}; {height})"
                        )));
                    }
                    bs.skip(4)?;
                    bpp = bs.get::<u8>()?;
                    if !matches!(bpp, 12 | 16) {
                        return Err(decoder_error("Unknown data size"));
                    }
                    if (u64::from(width) * u64::from(height) * u64::from(bpp)) % 8 != 0 {
                        return Err(decoder_error(
                            "Bad combination of image size and raw dimensions.",
                        ));
                    }
                    if bs.get::<u8>()? != 12 {
                        return Err(decoder_error("Unexpected pixel size"));
                    }
                    let storage = bs.get::<u8>()?;
                    if !matches!(storage, 0x52 | 0x59) {
                        return Err(decoder_error("Unknown storage method"));
                    }
                    packed = storage == 0x59;
                    if (bpp == 12) != packed {
                        return Err(decoder_error("Packed/BPP sanity check failed!"));
                    }
                    bs.skip(5)?;
                }
                0x545457 => root = Some(TiffRoot::parse(bs.peek_stream(len)?.buffer())?),
                0x574247 => {
                    bs.skip(4)?;
                    let mut gains = [0f32; 4];
                    for gain in &mut gains {
                        *gain = f32::from(bs.get::<u16>()?);
                    }
                    wb = Some(gains);
                }
                _ => {}
            }
            bs.set_position(
                start
                    .checked_add(len)
                    .ok_or_else(|| decoder_error("MRW block overflow"))?,
            )?;
        }
        if width == 0 {
            return Err(decoder_error("Did not find PRD tag. Image corrupt."));
        }
        let image_bytes = (u64::from(width) * u64::from(height) * u64::from(bpp) / 8) as u32;
        let data = file.subview(data_offset, image_bytes)?;
        Ok(Self {
            root,
            data,
            width,
            height,
            bpp,
            packed,
            wb,
            state: DecoderState::default(),
        })
    }

    fn id(&self) -> Result<(String, String)> {
        let root = self
            .root
            .as_ref()
            .ok_or_else(|| decoder_error("Couldn't find make and model"))?;
        let (make, model) = root.camera_id()?;
        Ok((make.into_owned(), model.into_owned()))
    }
}

impl RawDecoder for MrwDecoder<'_> {
    fn state(&mut self) -> &mut DecoderState {
        &mut self.state
    }
    fn check_support_internal(&mut self, db: &CameraMetadata) -> Result<()> {
        let (make, model) = self.id()?;
        self.state
            .check_camera_supported(db, &make, &model, "", 0)?;
        Ok(())
    }
    fn decode_raw_internal(&mut self) -> Result<()> {
        let image = &mut self.state.image;
        image.dimensions = Point::new(self.width as i32, self.height as i32);
        image.create_data()?;
        let pitch = if self.packed {
            (12 * self.width) / 8
        } else {
            2 * self.width
        };
        let mut decoder = Uncompressed::new(
            ByteStream::new(self.data, Endianness::Big),
            image,
            Rectangle::new(
                Point::default(),
                Point::new(self.width as i32, self.height as i32),
            ),
            pitch as i32,
            self.bpp,
            BitOrder::Msb,
        )?;
        decoder.read()
    }
    fn decode_metadata_internal(&mut self, db: &CameraMetadata) -> Result<()> {
        let (make, model) = self.id()?;
        self.state.set_metadata(
            db,
            &make,
            &model,
            "",
            0,
            Rectangle::new(Point::default(), self.state.image.dimensions),
        )?;
        if let Some(wb) = self.wb {
            let wb = if self.state.hints.get("swapped_wb").is_some() {
                [wb[2], wb[0], wb[1], 0.0]
            } else {
                [wb[0], wb[1], wb[3], 0.0]
            };
            self.state.image.metadata.white_balance = Some(wb);
        }
        Ok(())
    }
}
