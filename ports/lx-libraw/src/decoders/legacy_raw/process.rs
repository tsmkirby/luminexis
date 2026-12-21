// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw's TIFF CFA dispatch and camera calibration tables.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use super::{field, tags, LeafPackets, LegacyRaw, Loader};
use crate::processing::{
    adobe_camera_coefficients, BayerCfa, BayerProcess, ProcessMode, RgbHistogram,
};
use crate::raw2image::{masked_black_levels, BayerGeometry, Image};
use crate::tiff::{image_directories, Order, TiffDirectory, TiffTag};
use crate::Error::{self, InvalidRawImage, UnsupportedFormat};

/// Identified processing properties for supported single-plane legacy TIFFs.
pub struct LegacyProcessing {
    geometry: BayerGeometry,
    white: u32,
    coefficients: [i16; 9],
    black: [u16; 4],
    masks: Vec<[usize; 4]>,
}

impl LegacyRaw<'_> {
    pub fn processing(&self) -> Result<LegacyProcessing, Error> {
        let (order, root) = TiffDirectory::header(self.source)?;
        let directories = image_directories(self.source, order, root)?;
        let root = tags(directories.first().ok_or(UnsupportedFormat)?)?;
        let text = |id| {
            field(&root, id)
                .map_or(&[][..], |tag| tag.bytes)
                .split(|&byte| byte == 0)
                .next()
                .unwrap_or_default()
                .trim_ascii()
        };
        let make = text(271);
        let model = text(272);
        let (mut left, mut top, mut width, mut height) = (0, 0, self.width, self.height);
        let mut black = [0; 4];
        let mut filters_override = None;
        let (white, coefficients) = if make.starts_with(b"Sinar")
            && matches!(self.loader, Loader::Words(..))
        {
            (
                0x3fff,
                [16442, -2956, -2422, -2877, 12128, 750, -1136, 6066, 4559],
            )
        } else if make.starts_with(b"Kodak") || make.starts_with(b"EASTMAN KODAK") {
            let model = model.strip_prefix(b"KODAK ").unwrap_or(model);
            if model.starts_with(b"P880") && matches!(self.loader, Loader::Packed(..)) {
                (
                    3963,
                    [12805, -4662, -1376, -7480, 15267, 2360, -1626, 2194, 7904],
                )
            } else if (model.starts_with(b"EasyShare Z990") || model == b"Z990")
                && matches!(self.loader, Loader::Packed(..))
            {
                (
                    4077,
                    [11749, -4048, -1309, -1867, 10572, 1489, -138, 1449, 4522],
                )
            } else if model.starts_with(b"P712") && matches!(self.loader, Loader::Packed(..)) {
                (
                    3963,
                    [9658, -3314, -823, -5163, 12695, 2768, -1342, 1843, 6044],
                )
            } else if model.starts_with(b"EasyShare Z981")
                && matches!(self.loader, Loader::Packed(..))
            {
                (
                    4095,
                    [12729, -4717, -1188, -1367, 9187, 2582, 274, 860, 4411],
                )
            } else if model.starts_with(b"DCS760C") && matches!(self.loader, Loader::Kodak65000(..))
            {
                (
                    4095,
                    [16623, -6309, -1411, -4344, 13923, 323, 2285, 274, 2926],
                )
            } else if let Loader::Kodak65000(_, _, curve) = self.loader {
                let modern =
                    model.starts_with(b"DCS Pro SLR") || model.starts_with(b"DCS Pro 14nx");
                let coefficients = if modern {
                    [5494, 2393, -232, -6427, 13850, 2846, -1876, 3997, 5445]
                } else if model.starts_with(b"DCS Pro 14") {
                    [7791, 3128, -776, -8588, 16458, 2039, -2455, 4006, 6198]
                } else {
                    return Err(UnsupportedFormat);
                };
                let white = curve
                    .filter(|tag| tag.count != 0)
                    .and_then(|tag| tag.word(tag.count.min(65536) - 1))
                    .map_or(4095, u32::from);
                (white, coefficients)
            } else {
                return Err(UnsupportedFormat);
            }
        } else if (make.starts_with(b"SEIKO EPSON") || make.starts_with(b"EPSON"))
            && model.starts_with(b"R-D1")
            && matches!(self.loader, Loader::Packed(..))
        {
            if let Some(note) = maker_note(self.source, order, &root)? {
                if note.bytes.starts_with(b"EPSON\0") {
                    let offset = note.offset.ok_or(InvalidRawImage)? + 8;
                    for tag in TiffDirectory::at(self.source, order, offset)?.0.tags() {
                        let tag = tag?;
                        if tag.id == 0x0401 {
                            for (slot, index) in black.iter_mut().zip([0, 1, 3, 2]) {
                                *slot = tag.long(index).ok_or(InvalidRawImage)? as u16;
                            }
                        }
                    }
                }
            }
            (
                4095,
                [6827, -1878, -732, -8429, 16012, 2564, -704, 592, 7145],
            )
        } else if make == b"Hasselblad" {
            let note = maker_note(self.source, order, &root)?.ok_or(UnsupportedFormat)?;
            let fields = tags(
                &TiffDirectory::at(self.source, order, note.offset.ok_or(InvalidRawImage)?)?.0,
            )?;
            let value = |id| field(&fields, id).and_then(|tag| tag.unsigned(0));
            match (value(0x0011), value(0x0016), self.width, self.height) {
                (Some(9), Some(4), 7262, 5456) if matches!(self.loader, Loader::Hasselblad(..)) => {
                    // The 39 MP crop starts at column 7. open_datastream rounds
                    // the margin up, removes a column and changes the CFA phase.
                    (left, top, width, height) = (8, 4, 7247, 5444);
                    filters_override = Some(0xb4b4_b4b4);
                    (
                        65535,
                        [5427, -1147, 173, -3834, 12073, 1969, -1444, 3320, 5621],
                    )
                }
                (Some(20), Some(6), 11904, 8842) if matches!(self.loader, Loader::Words(..)) => {
                    (left, top, width, height) = (124, 92, 11664, self.height - 92);
                    filters_override = Some(0xb4b4_b4b4);
                    (
                        65535,
                        [6468, -1899, -545, -4526, 12267, 2542, -388, 1276, 6096],
                    )
                }
                _ => return Err(UnsupportedFormat),
            }
        } else if let (Loader::LeafJpeg(jpeg, _), Some(packet)) =
            (&self.loader, field(&root, 0x8606))
        {
            let mut metadata = LeafPackets::default();
            metadata.read(packet.bytes, order, 0)?;
            if metadata.planes != 1 || !matches!(metadata.back_type, Some(11 | 12)) {
                return Err(UnsupportedFormat);
            }
            filters_override = Some(0xb4b4_b4b4);
            let white = if jpeg.precision() == 15 {
                0x1fff
            } else {
                0x3fff
            };
            (
                white,
                [8236, 1746, -1313, -8251, 15953, 2428, -3672, 5786, 5771],
            )
        } else {
            return Err(UnsupportedFormat);
        };
        let mut cfa = None;
        let mut masks = Vec::new();
        for directory in directories {
            for tag in directory.tags() {
                let tag = tag?;
                if matches!(tag.id, 0x828e | 0xfd09) {
                    cfa = BayerCfa::from_pattern(tag.bytes);
                } else if tag.id == 50830 {
                    masks = (0..tag.count.min(32) / 4)
                        .map(|index| {
                            std::array::from_fn(|side| tag.unsigned(index * 4 + side).unwrap_or(0))
                        })
                        .collect();
                }
            }
        }
        let filters = filters_override
            .or(cfa.map(|cfa| cfa.filters))
            .ok_or(UnsupportedFormat)?;
        Ok(LegacyProcessing {
            geometry: BayerGeometry {
                raw_width: self.width as u16,
                raw_height: self.height as u16,
                pitch_bytes: self.width as u32 * 2,
                width: width as u16,
                height: height as u16,
                left_margin: left,
                top_margin: top,
                filters,
            },
            white,
            coefficients,
            black,
            masks,
        })
    }
}

impl LegacyProcessing {
    pub fn process(
        &self,
        mosaic: &[u16],
        mode: ProcessMode,
        workers: usize,
    ) -> Result<(Image, BayerCfa, RgbHistogram), Error> {
        let (pre_mul, rgb_cam) = adobe_camera_coefficients(self.coefficients);
        let black = if self.masks.is_empty() {
            self.black
        } else {
            masked_black_levels(mosaic, self.geometry, self.masks.iter().copied())?
                .unwrap_or(self.black)
        };
        BayerProcess {
            geometry: self.geometry,
            pre_mul,
            rgb_cam,
            black,
            common: u32::from(black.into_iter().min().unwrap()),
            repeat: None,
            white: self.white,
            raw_color: false,
            zero_is_bad: false,
        }
        .run(mosaic, mode, workers)
    }
}

fn maker_note<'a>(
    data: &'a [u8],
    order: Order,
    root: &[TiffTag<'a>],
) -> Result<Option<TiffTag<'a>>, Error> {
    let Some(offset) = field(root, 34665).and_then(|tag| tag.unsigned(0)) else {
        return Ok(None);
    };
    for tag in TiffDirectory::at(data, order, offset)?.0.tags() {
        let tag = tag?;
        if tag.id == 37500 {
            return Ok(Some(tag));
        }
    }
    Ok(None)
}
