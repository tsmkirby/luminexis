// Derived from libjpeg-turbo 3.2.1 jdinput.c, jdcoefct.c, jdmarker.c,
// jdhuff.c and jdphuff.c. See LICENSE.md and README.ijg.

use crate::huffman::{Bits, Table, SEQUENTIAL_AC};
use crate::marker::{Input, ZIGZAG};
use crate::{Block, CoefficientImage, CoefficientPlane, ErrorKind, QuantizationTable, Result};

mod arithmetic;
mod lossless;
mod probability;

#[derive(Default)]
struct CodingTables {
    quantization: Tables<QuantizationTable>,
    dc: Tables<Table>,
    ac: Tables<Table>,
    conditioning: arithmetic::Conditioning,
}

enum Entropy<'a, 'data> {
    Huffman(Bits<'a, 'data>),
    Arithmetic(Box<arithmetic::Arithmetic<'a, 'data>>),
}

type Tables<T> = [Option<T>; 4];

struct Frame {
    image: CoefficientImage,
    quantization_ids: Vec<usize>,
    max_h: usize,
    max_v: usize,
    scans: usize,
    arithmetic: bool,
}

struct ScanComponent {
    index: usize,
    dc: usize,
    ac: usize,
}

struct Scan {
    components: Vec<ScanComponent>,
    start: usize,
    end: usize,
    high: u8,
    low: u8,
}

pub(crate) enum Decoded {
    Dct(CoefficientImage),
    Lossless(CoefficientImage, Vec<crate::upsample::Plane>),
}

pub(crate) fn decode(
    data: &[u8],
    max_blocks: usize,
    max_samples: Option<usize>,
) -> Result<Decoded> {
    decode_stream(&mut Input::new(data)?, max_blocks, max_samples)
}

pub(crate) fn decode_stream(
    input: &mut Input<'_>,
    max_blocks: usize,
    max_samples: Option<usize>,
) -> Result<Decoded> {
    let mut frame: Option<Frame> = None;
    let mut lossless = None;
    let mut tables = CodingTables::default();
    let mut restart_interval = 0;
    let mut saw_jfif = false;
    let mut adobe_transform = None;
    loop {
        let marker = if input.at_eof() && frame.as_ref().is_some_and(|frame| frame.scans != 0) {
            input.warnings.push(crate::Warning {
                kind: crate::WarningKind::PrematureEndOfFile,
                offset: input.offset,
            });
            0xd9
        } else {
            input.marker()?
        };
        match marker {
            0xc0..=0xc2 | 0xc9 | 0xca if frame.is_none() => {
                frame = Some(Frame::read(input, marker, max_blocks)?);
            }
            0xc3 if frame.is_none() => {
                let limit =
                    max_samples.ok_or_else(|| input.error(ErrorKind::UnsupportedProcess))?;
                let header = Frame::read(input, marker, max_blocks)?;
                lossless = Some(lossless::Lossless::new(input, &header, limit)?);
                frame = Some(header);
            }
            0xc5..=0xc7 | 0xcb | 0xcd..=0xcf => {
                return Err(input.error(ErrorKind::UnsupportedProcess));
            }
            0xc4 => read_huffman(input, &mut tables.dc, &mut tables.ac)?,
            0xdb => read_quantization(input, &mut tables.quantization)?,
            0xcc => tables.conditioning.read(input)?,
            0xdd => {
                let bytes = input.segment()?;
                let value = bytes
                    .try_into()
                    .map_err(|_| input.error(ErrorKind::InvalidMarker))?;
                restart_interval = usize::from(u16::from_be_bytes(value));
            }
            0xda => {
                let frame = frame
                    .as_mut()
                    .ok_or_else(|| input.error(ErrorKind::InvalidScan))?;
                if frame.scans == 0 {
                    frame.image.saw_jfif = saw_jfif;
                    frame.image.adobe_transform = adobe_transform;
                }
                let scan = Scan::read(input, frame)?;
                if let Some(lossless) = &mut lossless {
                    lossless.read_scan(input, frame, &scan, &tables.dc, restart_interval)?;
                    frame.scans += 1;
                } else {
                    frame.read_scan(input, &scan, &tables, restart_interval)?;
                }
            }
            0xd9 => {
                let frame = frame
                    .filter(|frame| frame.scans > 0)
                    .ok_or_else(|| input.error(ErrorKind::InvalidScan))?;
                return Ok(if let Some(lossless) = lossless {
                    let planes = lossless.finish(&frame);
                    Decoded::Lossless(frame.image, planes)
                } else {
                    Decoded::Dct(frame.image)
                });
            }
            0xe0 => {
                let bytes = input.segment()?;
                saw_jfif |= bytes.len() >= 14 && bytes.starts_with(b"JFIF\0");
            }
            0xee => {
                let bytes = input.segment()?;
                if bytes.len() >= 12 && bytes.starts_with(b"Adobe") {
                    adobe_transform = Some(bytes[11]);
                }
            }
            0xe1..=0xed | 0xef | 0xfe => {
                input.segment()?;
            }
            0x01 => {}
            _ => return Err(input.error(ErrorKind::InvalidMarker)),
        }
    }
}

fn read_quantization(input: &mut Input<'_>, tables: &mut Tables<QuantizationTable>) -> Result<()> {
    let mut bytes = input.segment()?.iter().copied();
    while let Some(info) = bytes.next() {
        let slot = tables
            .get_mut(usize::from(info & 15))
            .filter(|_| info >> 4 <= 1)
            .ok_or_else(|| input.error(ErrorKind::InvalidTable))?;
        let mut table = [0; 64];
        for index in ZIGZAG {
            let first = bytes
                .next()
                .ok_or_else(|| input.error(ErrorKind::InvalidTable))?;
            table[index] = if info >> 4 == 0 {
                u16::from(first)
            } else {
                let second = bytes
                    .next()
                    .ok_or_else(|| input.error(ErrorKind::InvalidTable))?;
                u16::from_be_bytes([first, second])
            };
        }
        *slot = Some(table);
    }
    Ok(())
}

fn read_huffman(
    input: &mut Input<'_>,
    dc: &mut Tables<Table>,
    ac: &mut Tables<Table>,
) -> Result<()> {
    let mut bytes = input.segment()?;
    while !bytes.is_empty() {
        let header = bytes
            .get(..17)
            .ok_or_else(|| input.error(ErrorKind::InvalidTable))?;
        let slot = match header[0] {
            id @ 0..=3 => &mut dc[usize::from(id)],
            id @ 16..=19 => &mut ac[usize::from(id - 16)],
            _ => return Err(input.error(ErrorKind::InvalidTable)),
        };
        let count: usize = header[1..].iter().map(|&count| usize::from(count)).sum();
        let symbols = bytes
            .get(17..17 + count)
            .ok_or_else(|| input.error(ErrorKind::InvalidTable))?;
        *slot = Some(
            Table::new(&header[1..], symbols)
                .ok_or_else(|| input.error(ErrorKind::InvalidTable))?,
        );
        bytes = &bytes[17 + count..];
    }
    Ok(())
}

impl Frame {
    fn read(input: &mut Input<'_>, marker: u8, max_blocks: usize) -> Result<Self> {
        let progressive = matches!(marker, 0xc2 | 0xca);
        let lossless = marker == 0xc3;
        let unit = if lossless { 1 } else { 8 };
        let bytes = input.segment()?;
        let &[precision, h1, h2, w1, w2, count, ref rest @ ..] = bytes else {
            return Err(input.error(ErrorKind::InvalidFrame));
        };
        let width = u16::from_be_bytes([w1, w2]);
        let height = u16::from_be_bytes([h1, h2]);
        if width == 0
            || height == 0
            || !(1..=10).contains(&count)
            || rest.len() != usize::from(count) * 3
        {
            return Err(input.error(ErrorKind::InvalidFrame));
        }
        if !(if lossless {
            (2..=16).contains(&precision)
        } else {
            matches!(precision, 8 | 12)
        }) {
            return Err(input.error(ErrorKind::UnsupportedProcess));
        }
        let mut max_h = 1;
        let mut max_v = 1;
        let mut components = Vec::with_capacity(usize::from(count));
        let mut quantization_ids = Vec::with_capacity(usize::from(count));
        for bytes in rest.as_chunks::<3>().0 {
            let (id, h, v, quant) = (bytes[0], bytes[1] >> 4, bytes[1] & 15, bytes[2]);
            if !(1..=4).contains(&h)
                || !(1..=4).contains(&v)
                || quant >= 4
                || components
                    .iter()
                    .any(|plane: &CoefficientPlane| plane.id == id)
            {
                return Err(input.error(ErrorKind::InvalidFrame));
            }
            max_h = max_h.max(usize::from(h));
            max_v = max_v.max(usize::from(v));
            components.push(CoefficientPlane {
                id,
                horizontal_sampling: h,
                vertical_sampling: v,
                blocks_wide: 0,
                blocks_high: 0,
                quantization: None,
                blocks: Vec::new(),
            });
            quantization_ids.push(usize::from(quant));
        }
        let mut remaining = max_blocks;
        for plane in &mut components {
            let h = usize::from(plane.horizontal_sampling);
            let v = usize::from(plane.vertical_sampling);
            plane.blocks_wide = (usize::from(width) * h).div_ceil(unit * max_h);
            plane.blocks_high = (usize::from(height) * v).div_ceil(unit * max_v);
            if lossless {
                if max_h % h != 0 || max_v % v != 0 {
                    return Err(input.error(ErrorKind::UnsupportedSampling));
                }
            } else {
                remaining = remaining
                    .checked_sub(plane.blocks_wide * plane.blocks_high)
                    .ok_or_else(|| input.error(ErrorKind::ResourceLimit))?;
            }
        }
        if !lossless {
            for plane in &mut components {
                let size = plane.blocks_wide * plane.blocks_high;
                plane
                    .blocks
                    .try_reserve_exact(size)
                    .map_err(|_| input.error(ErrorKind::ResourceLimit))?;
                plane.blocks.resize(size, [0; 64]);
            }
        }
        Ok(Self {
            image: CoefficientImage {
                width,
                height,
                precision,
                progressive,
                lossless,
                saw_jfif: false,
                adobe_transform: None,
                components,
            },
            quantization_ids,
            max_h,
            max_v,
            scans: 0,
            arithmetic: matches!(marker, 0xc9 | 0xca),
        })
    }

    fn read_scan(
        &mut self,
        input: &mut Input<'_>,
        scan: &Scan,
        tables: &CodingTables,
        restart_interval: usize,
    ) -> Result<()> {
        let progressive = self.image.progressive;
        let mut scan_components = Vec::with_capacity(scan.components.len());
        let mut blocks_per_mcu = 0;
        for component in &scan.components {
            let plane = &mut self.image.components[component.index];
            if plane.quantization.is_none() {
                plane.quantization = Some(
                    tables.quantization[self.quantization_ids[component.index]]
                        .ok_or_else(|| input.error(ErrorKind::MissingTable))?,
                );
            }
            let dc_table =
                if !self.arithmetic && (!progressive || scan.start == 0 && scan.high == 0) {
                    Some(
                        tables.dc[component.dc]
                            .as_ref()
                            .ok_or_else(|| input.error(ErrorKind::MissingTable))?,
                    )
                } else {
                    None
                };
            let ac_table = if !self.arithmetic && (!progressive || scan.start != 0) {
                Some(
                    tables.ac[component.ac]
                        .as_ref()
                        .ok_or_else(|| input.error(ErrorKind::MissingTable))?,
                )
            } else {
                None
            };
            let (h, v) = if scan.components.len() == 1 {
                (1, 1)
            } else {
                (
                    usize::from(plane.horizontal_sampling),
                    usize::from(plane.vertical_sampling),
                )
            };
            blocks_per_mcu += h * v;
            scan_components.push((component, h, v, dc_table, ac_table, 0i16));
        }
        if blocks_per_mcu > 10 {
            return Err(input.error(ErrorKind::InvalidScan));
        }
        let (columns, rows) = if scan_components.len() == 1 {
            let plane = &self.image.components[scan_components[0].0.index];
            (plane.blocks_wide, plane.blocks_high)
        } else {
            (
                usize::from(self.image.width).div_ceil(self.max_h * 8),
                usize::from(self.image.height).div_ceil(self.max_v * 8),
            )
        };

        let mut entropy = if self.arithmetic {
            Entropy::Arithmetic(Box::new(arithmetic::Arithmetic::new(
                input,
                &tables.conditioning,
            )))
        } else {
            Entropy::Huffman(Bits::new(input))
        };
        let mut restarts = 0;
        let mut eob_run = 0;
        let mut dummy: Block = [0; 64];
        for my in 0..rows {
            for mx in 0..columns {
                let mcu = my * columns + mx;
                if restart_interval != 0 && mcu != 0 && mcu % restart_interval == 0 {
                    match &mut entropy {
                        Entropy::Huffman(bits) => bits.restart(restarts)?,
                        Entropy::Arithmetic(arithmetic) => arithmetic.restart(restarts)?,
                    }
                    restarts = (restarts + 1) & 7;
                    eob_run = 0;
                    for component in &mut scan_components {
                        component.5 = 0;
                    }
                }
                for &mut (component, h, v, dc, ac, ref mut predictor) in &mut scan_components {
                    let plane = &mut self.image.components[component.index];
                    for by in my * v..(my + 1) * v {
                        for bx in mx * h..(mx + 1) * h {
                            let block = if bx < plane.blocks_wide && by < plane.blocks_high {
                                &mut plane.blocks[by * plane.blocks_wide + bx]
                            } else {
                                dummy.fill(0);
                                &mut dummy
                            };
                            let bits = match &mut entropy {
                                Entropy::Huffman(bits) => bits,
                                Entropy::Arithmetic(arithmetic) => {
                                    arithmetic.block(block, component, scan, progressive)?;
                                    continue;
                                }
                            };
                            if !progressive {
                                block.fill(0);
                                bits.dc_first(block, dc.unwrap(), predictor, 0)?;
                                bits.ac_first(
                                    block,
                                    ac.unwrap(),
                                    SEQUENTIAL_AC,
                                    0,
                                    false,
                                    &mut eob_run,
                                )?;
                            } else if scan.start == 0 {
                                if let Some(table) = dc {
                                    bits.dc_first(block, table, predictor, scan.low)?;
                                } else {
                                    bits.dc_refine(block, scan.low)?;
                                }
                            } else {
                                let band = &ZIGZAG[scan.start..=scan.end];
                                if scan.high == 0 {
                                    bits.ac_first(
                                        block,
                                        ac.unwrap(),
                                        band,
                                        scan.low,
                                        true,
                                        &mut eob_run,
                                    )?;
                                } else {
                                    bits.ac_refine(
                                        block,
                                        ac.unwrap(),
                                        band,
                                        scan.low,
                                        &mut eob_run,
                                    )?;
                                }
                            }
                        }
                    }
                }
            }
        }
        if let Entropy::Arithmetic(arithmetic) = &mut entropy {
            arithmetic.finish()?;
        }
        self.scans += 1;
        Ok(())
    }
}

impl Scan {
    fn read(input: &mut Input<'_>, frame: &Frame) -> Result<Self> {
        let bytes = input.segment()?;
        let Some((&count, rest)) = bytes.split_first() else {
            return Err(input.error(ErrorKind::InvalidScan));
        };
        let count = usize::from(count);
        if !(1..=4).contains(&count) || rest.len() != count * 2 + 3 {
            return Err(input.error(ErrorKind::InvalidScan));
        }
        let (selectors, params) = rest.split_at(count * 2);
        let mut components = Vec::with_capacity(count);
        for selector in selectors.as_chunks::<2>().0 {
            let index = frame
                .image
                .components
                .iter()
                .position(|plane| plane.id == selector[0])
                .ok_or_else(|| input.error(ErrorKind::InvalidScan))?;
            let (dc, ac) = (usize::from(selector[1] >> 4), usize::from(selector[1] & 15));
            if (!frame.arithmetic && (dc >= 4 || ac >= 4))
                || components
                    .iter()
                    .any(|component: &ScanComponent| component.index == index)
            {
                return Err(input.error(ErrorKind::InvalidScan));
            }
            components.push(ScanComponent { index, dc, ac });
        }
        let (start, end) = (usize::from(params[0]), usize::from(params[1]));
        let (high, low) = (params[2] >> 4, params[2] & 15);
        if frame.image.progressive
            && (end >= 64
                || start > end
                || low > 13
                || high != 0 && high != low + 1
                || start == 0 && end != 0
                || start != 0 && count != 1)
        {
            return Err(input.error(ErrorKind::InvalidScan));
        }
        Ok(Self {
            components,
            start,
            end,
            high,
            low,
        })
    }
}
