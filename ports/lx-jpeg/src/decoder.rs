// Derived from libjpeg-turbo 3.2.1 jdinput.c, jdcoefct.c, jdmarker.c,
// jdhuff.c and jdphuff.c. See LICENSE.md and README.ijg.

use std::{collections::BTreeMap, ops::Range};

use crate::huffman::{Bits, Table};
use crate::marker::{Input, StreamProgress, ZIGZAG};
use crate::{
    Block, CoefficientImage, CoefficientPlane, ErrorKind, JfifHeader, Marker, QuantizationTable,
    Result, ScanStatus,
    WarningKind,
};

mod arithmetic;
mod incremental;
pub(crate) mod lossless;
pub(crate) mod probability;
pub(crate) mod smoothing;

#[derive(Clone, Default)]
pub(crate) struct CodingTables {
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
    single_scan_expected: bool,
    arithmetic: bool,
    smoothing: Option<smoothing::Smoothing>,
    progression: Vec<[i8; 64]>,
    transcode_padding: Option<PaddingBlocks>,
}

#[derive(Clone, Copy)]
struct ScanComponent {
    index: usize,
    dc: usize,
    ac: usize,
}

struct PreparedComponent<'a> {
    selector: ScanComponent,
    sampling: [usize; 2],
    tables: [Option<&'a Table>; 2],
    predictor: i16,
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
    decode_stream_with_tables(input, max_blocks, max_samples, CodingTables::default(), 0)
}

pub(crate) fn decode_stream_with_tables(
    input: &mut Input<'_>,
    max_blocks: usize,
    max_samples: Option<usize>,
    tables: CodingTables,
    scan_limit: usize,
) -> Result<Decoded> {
    let mut state = DecodeState { tables, scan_limit, ..DecodeState::default() };
    while state.advance(input, max_blocks, max_samples)? {}
    Ok(state.finish())
}

pub(crate) enum PixelSource {
    Planes(Decoded),
    #[cfg(target_arch = "x86_64")]
    Rendered(crate::PixelImage),
}

#[cfg(target_arch = "x86_64")]
pub(crate) fn decode_pixel_stream(
    input: &mut Input<'_>,
    options: crate::DecodeOptions,
) -> Result<PixelSource> {
    let mut state = DecodeState { pixel_options: Some(options), ..DecodeState::default() };
    while state.advance(input, options.max_blocks, Some(options.max_samples))? {}
    Ok(match state.pixels.take() {
        Some(pixels) => PixelSource::Rendered(pixels),
        None => PixelSource::Planes(state.finish()),
    })
}

pub(crate) type PaddingBlocks = BTreeMap<(usize, usize, usize), Block>;

pub(crate) struct TranscodeSource<'a> {
    pub(crate) image: CoefficientImage,
    pub(crate) quantization_ids: Vec<usize>,
    pub(crate) quantization: Tables<QuantizationTable>,
    pub(crate) markers: Vec<Marker<'a>>,
    pub(crate) jfif: JfifHeader,
    pub(crate) padding: PaddingBlocks,
}

pub(crate) fn read_transcode_source(
    data: &[u8],
    max_blocks: usize,
    keep_padding: bool,
) -> Result<TranscodeSource<'_>> {
    let mut input = Input::new(data)?;
    let mut state = DecodeState {
        marker_ranges: Some(Vec::new()),
        keep_padding,
        ..DecodeState::default()
    };
    while state.advance(&mut input, max_blocks, None)? {}
    let frame = state.frame.expect("EOI requires a decoded scan");
    let markers = state
        .marker_ranges
        .unwrap()
        .into_iter()
        .map(|(code, range)| Marker { code, payload: &data[range] })
        .collect();
    Ok(TranscodeSource {
        image: frame.image,
        quantization_ids: frame.quantization_ids,
        quantization: state.tables.quantization,
        markers,
        jfif: state.jfif,
        padding: frame.transcode_padding.unwrap_or_default(),
    })
}

pub(crate) struct Header<'a> {
    pub(crate) multiple_scans: bool,
    pub(crate) image: CoefficientImage,
    pub(crate) arithmetic: bool,
    pub(crate) scan_start: u8,
    pub(crate) scan_low: u8,
    pub(crate) jfif: JfifHeader,
    pub(crate) markers: Vec<Marker<'a>>,
    pub(crate) warnings: Vec<crate::Warning>,
}

pub(crate) fn read_header(data: &[u8]) -> Result<Header<'_>> {
    read_header_impl(data, false).map(|(header, _)| header.expect("image header required"))
}

pub(crate) fn read_header_or_tables(data: &[u8]) -> Result<(Option<Header<'_>>, CodingTables)> {
    read_header_impl(data, true)
}

fn read_header_impl(data: &[u8], allow_tables: bool) -> Result<(Option<Header<'_>>, CodingTables)> {
    let mut input = Input::new(data)?;
    let mut state = DecodeState {
        header_only: true,
        allow_tables,
        marker_ranges: Some(Vec::new()),
        ..DecodeState::default()
    };
    state.advance_inner(&mut input, usize::MAX, None, None, true)?;
    state.tables.conditioning = arithmetic::Conditioning::default();
    let Some(frame) = state.frame else { return Ok((None, state.tables)) };
    let (scan_start, scan_low) = state.header_scan.expect("header parsed SOS");
    let markers = state.marker_ranges.expect("header saves markers").into_iter()
        .map(|(code, range)| Marker { code, payload: &data[range] }).collect();
    Ok((Some(Header {
        multiple_scans: !frame.single_scan_expected,
        image: frame.image,
        arithmetic: frame.arithmetic,
        scan_start,
        scan_low,
        jfif: state.jfif,
        markers,
        warnings: input.cursor.warnings,
    }), state.tables))
}

impl CodingTables {
    pub(crate) fn merge(&mut self, other: Self) {
        for (old, new) in self.quantization.iter_mut().zip(other.quantization) {
            if new.is_some() { *old = new; }
        }
        for (old, new) in self.dc.iter_mut().zip(other.dc) {
            if new.is_some() { *old = new; }
        }
        for (old, new) in self.ac.iter_mut().zip(other.ac) {
            if new.is_some() { *old = new; }
        }
    }
}

#[derive(Default)]
pub(crate) struct DecodeState {
    #[cfg(target_arch = "x86_64")]
    pixel_options: Option<crate::DecodeOptions>,
    #[cfg(target_arch = "x86_64")]
    pixels: Option<crate::PixelImage>,
    frame: Option<Frame>,
    lossless: Option<lossless::Lossless>,
    tables: CodingTables,
    restart_interval: usize,
    saw_jfif: bool,
    adobe_transform: Option<u8>,
    complete: bool,
    track_smoothing: bool,
    marker_ranges: Option<Vec<(u8, Range<usize>)>>,
    keep_padding: bool,
    jfif: JfifHeader,
    suspend_mcus: bool,
    active_scan: Option<incremental::ActiveScan>,
    active_lossless: Option<lossless::ActiveScan>,
    header_only: bool,
    tables_only: bool,
    allow_tables: bool,
    scan_limit: usize,
    header_scan: Option<(u8, u8)>,
}

impl DecodeState {
    pub(crate) fn load_tables(&mut self, data: &[u8]) -> Result<()> {
        // Parse into a separate state so an invalid replacement stream
        // cannot change any previously installed tables.
        let mut input = Input::new(data)?;
        let mut parsed = Self { header_only: true, tables_only: true, ..Self::default() };
        parsed.advance_inner(&mut input, usize::MAX, None, None, true)?;
        for slot in 0..4 {
            if let Some(table) = parsed.tables.quantization[slot].take() {
                self.tables.quantization[slot] = Some(table);
            }
            if let Some(table) = parsed.tables.dc[slot].take() {
                self.tables.dc[slot] = Some(table);
            }
            if let Some(table) = parsed.tables.ac[slot].take() {
                self.tables.ac[slot] = Some(table);
            }
        }
        Ok(())
    }

    pub(crate) fn reset(&mut self) {
        let mut tables = std::mem::take(&mut self.tables);
        tables.conditioning = arithmetic::Conditioning::default();
        *self = Self {
            tables,
            track_smoothing: self.track_smoothing,
            suspend_mcus: self.suspend_mcus,
            ..Self::default()
        };
    }

    pub(crate) fn buffered() -> Self {
        Self {
            track_smoothing: true,
            ..Self::default()
        }
    }

    pub(crate) fn with_mcu_suspension() -> Self {
        Self {
            suspend_mcus: true,
            ..Self::buffered()
        }
    }

    pub(crate) fn in_progress(&self) -> bool {
        self.active_scan.is_some() || self.active_lossless.is_some()
    }

    pub(crate) fn partial_image(&self) -> Option<(&CoefficientImage, usize, bool, bool)> {
        let scan = self.active_scan.as_ref()?;
        let frame = self.frame.as_ref()?;
        Some((&frame.image, scan.imcu_rows(), scan.is_dc(), scan.all_rows_ready()))
    }

    pub(crate) fn partial_lossless(&self) -> Option<(&CoefficientImage, usize)> {
        let frame = self.frame.as_ref()?;
        let rows = self.active_lossless.as_ref()?.rows_ready(frame);
        Some((&frame.image, rows))
    }

    pub(crate) fn lossless_prefix_planes(&self, rows: usize) -> Vec<crate::upsample::Plane> {
        self.lossless.as_ref().expect("active lossless frame")
            .prefix_planes(self.frame.as_ref().expect("active frame"), rows)
    }

    pub(crate) fn smoothing(&self) -> Option<&smoothing::Smoothing> {
        self.frame.as_ref()?.smoothing.as_ref()
    }

    pub(crate) fn advance(
        &mut self,
        input: &mut Input<'_>,
        max_blocks: usize,
        max_samples: Option<usize>,
    ) -> Result<bool> {
        Ok(matches!(
            self.advance_inner(input, max_blocks, max_samples, None, true)?,
            ScanStatus::ScanCompleted(_)
        ))
    }

    pub(crate) fn advance_inner(
        &mut self,
        input: &mut Input<'_>,
        max_blocks: usize,
        max_samples: Option<usize>,
        mut progress: Option<&mut StreamProgress>,
        finished: bool,
    ) -> Result<ScanStatus> {
        if self.complete {
            return Ok(ScanStatus::Complete);
        }
        if self.in_progress() {
            return self.advance_mcus(input, finished);
        }
        loop {
            let marker = if let Some(marker) = progress.as_mut().and_then(|p| p.marker.take()) {
                marker
            } else if let Some(marker) = input.read_marker(finished)? {
                marker
            } else {
                return Ok(ScanStatus::Suspended);
            };
            if let Some(progress) = progress.as_mut() {
                let has_payload = match marker {
                    0xc0..=0xc3 | 0xc9 | 0xca => self.frame.is_none(),
                    0xc4 | 0xcc | 0xda | 0xdb | 0xdd | 0xe0..=0xef | 0xfe => true,
                    _ => false,
                };
                let wait_for_entropy = !self.suspend_mcus;
                if !finished && has_payload && !progress.has_payload(input, marker, wait_for_entropy) {
                    progress.marker = Some(marker);
                    return Ok(ScanStatus::Suspended);
                }
            }
            if self.tables_only && matches!(marker, 0xc0..=0xc3 | 0xc9 | 0xca | 0xda) {
                return Err(input.error(ErrorKind::InvalidFrame));
            }
            match marker {
                0xc0..=0xc2 | 0xc9 | 0xca if self.frame.is_none() => {
                    let allocate_blocks = !self.header_only;
                    #[cfg(target_arch = "x86_64")]
                    let allocate_blocks = allocate_blocks && self.pixel_options.is_none();
                    let mut frame = Frame::read(input, marker, max_blocks, allocate_blocks)?;
                    if self.track_smoothing && frame.image.progressive {
                        frame.smoothing = Some(smoothing::Smoothing::new(&frame.image, input)?);
                    }
                    if self.keep_padding {
                        frame.transcode_padding = Some(BTreeMap::new());
                    }
                    self.frame = Some(frame);
                }
                0xc3 if self.frame.is_none() => {
                    let limit = if self.header_only {
                        None
                    } else {
                        Some(max_samples.ok_or_else(|| input.error(ErrorKind::UnsupportedProcess))?)
                    };
                    let header = Frame::read(input, marker, max_blocks, !self.header_only)?;
                    if let Some(limit) = limit {
                        self.lossless = Some(lossless::Lossless::new(input, &header, limit)?);
                    }
                    self.frame = Some(header);
                }
                0xc0..=0xc3 | 0xc9 | 0xca => {
                    return Err(input.error(ErrorKind::DuplicateSof));
                }
                0xc5..=0xc7 | 0xcb | 0xcd..=0xcf => {
                    return Err(input.error(ErrorKind::UnsupportedSof { marker }));
                }
                0xc4 => read_huffman(input, &mut self.tables.dc, &mut self.tables.ac)?,
                0xdb => read_quantization(input, &mut self.tables.quantization)?,
                0xcc => self.tables.conditioning.read(input)?,
                0xdd => {
                    let bytes = input.segment()?;
                    let value = bytes
                        .try_into()
                        .map_err(|_| input.error(ErrorKind::InvalidMarker))?;
                    self.restart_interval = usize::from(u16::from_be_bytes(value));
                }
                0xda => {
                    let frame = self
                        .frame
                        .as_mut()
                        .ok_or_else(|| input.error(ErrorKind::MissingSof))?;
                    let scan = Scan::read(input, frame)?;
                    if self.scan_limit != 0 && frame.scans >= self.scan_limit {
                        return Err(input.error(ErrorKind::ScanLimitExceeded { limit: self.scan_limit }));
                    }
                    if frame.single_scan_expected {
                        return Err(input.error(ErrorKind::UnexpectedAdditionalScan));
                    }
                    if frame.scans == 0 {
                        frame.single_scan_expected = !frame.image.progressive
                            && scan.components.len() == frame.image.components.len();
                        frame.image.saw_jfif = self.saw_jfif;
                        frame.image.adobe_transform = self.adobe_transform;
                        if let Some(transform) = self.adobe_transform {
                            let unknown = match frame.image.components.len() {
                                3 => !self.saw_jfif && transform > 1,
                                4 => transform != 0 && transform != 2,
                                _ => false,
                            };
                            if unknown {
                                input.warn(WarningKind::UnknownAdobeTransform { transform });
                            }
                        }
                    }
                    if self.header_only {
                        self.header_scan = Some((scan.start as u8, scan.low));
                        return Ok(ScanStatus::Complete);
                    }
                    if let Some(lossless) = &mut self.lossless {
                        if self.suspend_mcus {
                            self.active_lossless = Some(lossless.start_scan(
                                input, frame, scan, &self.tables.dc, self.restart_interval,
                            )?);
                            return self.advance_mcus(input, finished);
                        }
                        lossless.read_scan(
                            input,
                            frame,
                            scan,
                            &self.tables.dc,
                            self.restart_interval,
                        )?;
                        frame.scans += 1;
                    } else if self.suspend_mcus {
                        self.active_scan = Some(incremental::ActiveScan::new(
                            input, frame, &self.tables, scan,
                        )?);
                        return self.advance_mcus(input, finished);
                    } else {
                        #[cfg(target_arch = "x86_64")]
                        {
                            // A complete interleaved sequential scan is the only
                            // scan for this frame. Consume coefficient rows as
                            // they are decoded, since later scans cannot use them.
                            let mut rows = None;
                            if frame.image.components[0].blocks.is_empty() {
                                if frame.single_scan_expected && !frame.arithmetic {
                                    if let Some(options) = self.pixel_options.filter(|options| {
                                        let width = usize::from(frame.image.width);
                                        let height = usize::from(frame.image.height);
                                        options.scale_denom != 0
                                            && width.checked_mul(height).and_then(|n| n.checked_mul(3))
                                                .is_some_and(|n| n <= options.max_samples)
                                    }) {
                                        #[cfg(feature = "stage-profile")]
                                        let _timer = crate::profile::Timer::start(crate::profile::Stage::DecodeOutput);
                                        rows = crate::pixels::row_groups::Controller::new(&frame.image, options)?;
                                    }
                                }
                                allocate_coefficients(input, &mut frame.image.components, rows.is_some())?;
                            }
                            frame.read_scan(input, &scan, &self.tables, self.restart_interval, rows.as_mut())?;
                            if let Some(rows) = rows {
                                self.pixels = Some(rows.finish(&frame.image));
                            }
                        }
                        #[cfg(not(target_arch = "x86_64"))]
                        frame.read_scan(input, &scan, &self.tables, self.restart_interval)?;
                    }
                    return Ok(ScanStatus::ScanCompleted(frame.scans));
                }
                0xd9 => {
                    match &self.frame {
                        None if (self.tables_only || self.allow_tables) && !input.cursor.warnings.iter().any(|w| {
                            w.kind == WarningKind::PrematureEndOfFile
                        }) => {}
                        None if self.tables_only => return Err(input.error(ErrorKind::Truncated)),
                        None => return Err(input.error(ErrorKind::NoImage)),
                        Some(frame) if frame.scans == 0 => {
                            return Err(input.error(ErrorKind::MissingSos));
                        }
                        _ => {}
                    }
                    self.complete = true;
                    return Ok(ScanStatus::Complete);
                }
                0xe0..=0xef | 0xfe => {
                    let bytes = input.segment()?;
                    if !input.process_marker(marker, bytes)? {
                        continue;
                    }
                    if let Some(ranges) = &mut self.marker_ranges {
                        let end = input.cursor.offset;
                        ranges.push((marker, end - bytes.len()..end));
                    }
                    if marker == 0xe0 && bytes.len() >= 14 && bytes.starts_with(b"JFIF\0") {
                        self.saw_jfif = true;
                        self.jfif = JfifHeader {
                            version: if bytes[5] == 1 { [1, bytes[6]] } else { [1, 1] },
                            density_unit: bytes[7],
                            density: [
                                u16::from_be_bytes([bytes[8], bytes[9]]),
                                u16::from_be_bytes([bytes[10], bytes[11]]),
                            ],
                        };
                        if bytes[5] != 1 {
                            input.warn(WarningKind::UnknownJfifRevision {
                                major: bytes[5],
                                minor: bytes[6],
                            });
                        }
                    }
                    if marker == 0xee && bytes.len() >= 12 && bytes.starts_with(b"Adobe") {
                        self.adobe_transform = Some(bytes[11]);
                    }
                }
                0xd8 => return Err(input.error(ErrorKind::DuplicateSoi)),
                0x01 | 0xd0..=0xd7 => {}
                _ => return Err(input.error(ErrorKind::UnknownMarker { marker })),
            }
        }
    }

    fn advance_mcus(&mut self, input: &mut Input<'_>, finished: bool) -> Result<ScanStatus> {
        let frame = self.frame.as_mut().expect("active scan has a frame");
        let complete = if let Some(scan) = &mut self.active_lossless {
            let lossless = self.lossless.as_mut().expect("active lossless frame");
            scan.advance(input, frame, lossless, &self.tables.dc, finished)?
        } else {
            self.active_scan.as_mut().expect("active DCT scan")
                .advance(input, frame, &self.tables, self.restart_interval, finished)?
        };
        if complete {
            self.active_scan = None;
            self.active_lossless = None;
            frame.scans += 1;
            Ok(ScanStatus::ScanCompleted(frame.scans))
        } else {
            Ok(ScanStatus::Suspended)
        }
    }

    fn finish(self) -> Decoded {
        let frame = self.frame.expect("EOI requires a decoded scan");
        if let Some(lossless) = self.lossless {
            let planes = lossless.finish(&frame);
            Decoded::Lossless(frame.image, planes)
        } else {
            Decoded::Dct(frame.image)
        }
    }

    pub(crate) fn is_complete(&self) -> bool {
        self.complete
    }

    pub(crate) fn current_image(&self) -> Option<&CoefficientImage> {
        self.frame
            .as_ref()
            .filter(|frame| frame.scans != 0)
            .map(|frame| &frame.image)
    }

    pub(crate) fn lossless_planes(&self) -> Option<Vec<crate::upsample::Plane>> {
        let frame = self.frame.as_ref()?;
        self.lossless
            .as_ref()
            .map(|lossless| lossless.clone().finish(frame))
    }

    pub(crate) fn scans(&self) -> usize {
        self.frame.as_ref().map_or(0, |frame| frame.scans)
    }
}

fn read_quantization(input: &mut Input<'_>, tables: &mut Tables<QuantizationTable>) -> Result<()> {
    let mut bytes = input.segment()?.iter().copied();
    while let Some(info) = bytes.next() {
        let index = info & 15;
        let slot = tables
            .get_mut(usize::from(index))
            .ok_or_else(|| input.error(ErrorKind::InvalidQuantizationTableIndex { index }))?;
        let mut table = [0; 64];
        for index in ZIGZAG {
            let first = bytes
                .next()
                .ok_or_else(|| input.error(ErrorKind::InvalidMarker))?;
            table[index] = if info >> 4 == 0 {
                u16::from(first)
            } else {
                let second = bytes
                    .next()
                    .ok_or_else(|| input.error(ErrorKind::InvalidMarker))?;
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
    let length = u16::from_be_bytes([input.dht_byte()?, input.dht_byte()?]);
    let mut remaining = usize::from(
        length
            .checked_sub(2)
            .ok_or_else(|| input.error(ErrorKind::InvalidMarker))?,
    );
    while remaining > 16 {
        let index = input.dht_byte()?;
        let mut counts = [0; 16];
        for count in &mut counts {
            *count = input.dht_byte()?;
        }
        remaining -= 17;
        let count: usize = counts.iter().map(|&count| usize::from(count)).sum();
        if count > 256 || count > remaining {
            return Err(input.error(ErrorKind::InvalidHuffmanTable));
        }
        let mut symbols = [0; 256];
        for symbol in &mut symbols[..count] {
            *symbol = input.dht_byte()?;
        }
        remaining -= count;
        let slot = match index {
            0..=3 => &mut dc[usize::from(index)],
            16..=19 => &mut ac[usize::from(index - 16)],
            _ => return Err(input.error(ErrorKind::InvalidHuffmanTableIndex { index })),
        };
        *slot = Some(
            Table::new(&counts, &symbols[..count], index >= 16)
                .ok_or_else(|| input.error(ErrorKind::InvalidHuffmanTable))?,
        );
    }
    if remaining != 0 {
        return Err(input.error(ErrorKind::InvalidMarker));
    }

    Ok(())
}

fn huffman_table<'a>(
    input: &Input<'_>,
    tables: &'a Tables<Table>,
    index: usize,
) -> Result<&'a Table> {
    tables
        .get(index)
        .and_then(Option::as_ref)
        .ok_or_else(|| input.error(ErrorKind::MissingHuffmanTable { index: index as u8 }))
}

fn allocate_coefficients(input: &Input<'_>, planes: &mut [CoefficientPlane], row_group: bool) -> Result<()> {
    for plane in planes {
        let height = if row_group { usize::from(plane.vertical_sampling) } else { plane.blocks_high };
        let size = plane.blocks_wide * height;
        plane.blocks.try_reserve_exact(size).map_err(|_| input.error(ErrorKind::ResourceLimit))?;
        plane.blocks.resize(size, [0; 64]);
    }
    Ok(())
}

impl Frame {
    fn read(input: &mut Input<'_>, marker: u8, max_blocks: usize, allocate_blocks: bool) -> Result<Self> {
        let progressive = matches!(marker, 0xc2 | 0xca);
        let lossless = marker == 0xc3;
        let unit = if lossless { 1 } else { 8 };
        let bytes = input.segment()?;
        let &[precision, h1, h2, w1, w2, count, ref rest @ ..] = bytes else {
            return Err(input.error(ErrorKind::InvalidMarker));
        };
        let width = u16::from_be_bytes([w1, w2]);
        let height = u16::from_be_bytes([h1, h2]);
        if width == 0 || height == 0 || count == 0 {
            return Err(input.error(ErrorKind::EmptyImage));
        }
        if rest.len() != usize::from(count) * 3 {
            return Err(input.error(ErrorKind::InvalidMarker));
        }
        const MAX_DIMENSION: u16 = 65_500;
        if width > MAX_DIMENSION || height > MAX_DIMENSION {
            return Err(input.error(ErrorKind::ImageTooBig {
                maximum: MAX_DIMENSION,
            }));
        }
        if !(if lossless {
            (2..=16).contains(&precision)
        } else {
            matches!(precision, 8 | 12)
        }) {
            return Err(input.error(ErrorKind::UnsupportedDataPrecision { precision }));
        }
        const MAX_COMPONENTS: u8 = 10;
        if count > MAX_COMPONENTS {
            return Err(input.error(ErrorKind::TooManyComponents {
                count,
                maximum: MAX_COMPONENTS,
            }));
        }
        let mut max_h = 1;
        let mut max_v = 1;
        let mut components = Vec::with_capacity(usize::from(count));
        let mut quantization_ids = Vec::with_capacity(usize::from(count));
        for bytes in rest.as_chunks::<3>().0 {
            let (id, h, v, quant) = (bytes[0], bytes[1] >> 4, bytes[1] & 15, bytes[2]);
            if !(1..=4).contains(&h) || !(1..=4).contains(&v) {
                return Err(input.error(ErrorKind::InvalidSamplingFactors));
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
        if !lossless && allocate_blocks {
            allocate_coefficients(input, &mut components, false)?;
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
            single_scan_expected: false,
            arithmetic: matches!(marker, 0xc9 | 0xca),
            smoothing: None,
            transcode_padding: None,
            progression: if progressive {
                vec![[-1; 64]; usize::from(count)]
            } else {
                Vec::new()
            },
        })
    }

    fn prepare_scan<'a>(
        &mut self,
        input: &mut Input<'_>,
        scan: &Scan,
        tables: &'a CodingTables,
    ) -> Result<(Vec<PreparedComponent<'a>>, [usize; 2])> {
        let progressive = self.image.progressive;
        if progressive {
            for component in &scan.components {
                let known = &mut self.progression[component.index];
                if scan.start != 0 && known[0] < 0 {
                    input.warn(WarningKind::InvalidProgression {
                        component: component.index,
                        coefficient: 0,
                    });
                }
                for (coefficient, previous) in known
                    .iter_mut()
                    .enumerate()
                    .take(scan.end + 1)
                    .skip(scan.start)
                {
                    if scan.high as i8 != (*previous).max(0) {
                        input.warn(WarningKind::InvalidProgression {
                            component: component.index,
                            coefficient,
                        });
                    }
                    *previous = scan.low as i8;
                }
            }
        } else if scan.start != 0 || scan.end != 63 || scan.high != 0 || scan.low != 0 {
            input.warn(WarningKind::NonSequentialScan);
        }
        let mut scan_components = Vec::with_capacity(scan.components.len());
        for &component in &scan.components {
            let plane = &mut self.image.components[component.index];
            if plane.quantization.is_none() {
                let index = self.quantization_ids[component.index];
                plane.quantization = Some(
                    tables
                        .quantization
                        .get(index)
                        .copied()
                        .flatten()
                        .ok_or_else(|| {
                            input.error(ErrorKind::MissingQuantizationTable { index: index as u8 })
                        })?,
                );
            }
            scan_components.push(self.prepare_component(input, scan, tables, component)?);
        }
        let blocks_per_mcu: usize = scan_components
            .iter()
            .map(|component| component.sampling[0] * component.sampling[1])
            .sum();
        if blocks_per_mcu > 10 {
            return Err(input.error(ErrorKind::InterleavedMcuTooLarge));
        }
        let (columns, rows) = if scan_components.len() == 1 {
            let plane = &self.image.components[scan_components[0].selector.index];
            (plane.blocks_wide, plane.blocks_high)
        } else {
            (
                usize::from(self.image.width).div_ceil(self.max_h * 8),
                usize::from(self.image.height).div_ceil(self.max_v * 8),
            )
        };

        Ok((scan_components, [columns, rows]))
    }

    fn scan_components<'a>(
        &self,
        input: &Input<'_>,
        scan: &Scan,
        tables: &'a CodingTables,
    ) -> Result<Vec<PreparedComponent<'a>>> {
        scan.components
            .iter()
            .map(|&component| self.prepare_component(input, scan, tables, component))
            .collect()
    }

    fn prepare_component<'a>(
        &self,
        input: &Input<'_>,
        scan: &Scan,
        tables: &'a CodingTables,
        selector: ScanComponent,
    ) -> Result<PreparedComponent<'a>> {
        let plane = &self.image.components[selector.index];
        let dc = if !self.arithmetic
            && (!self.image.progressive || scan.start == 0 && scan.high == 0)
        {
            Some(huffman_table(input, &tables.dc, selector.dc)?)
        } else {
            None
        };
        let ac = if !self.arithmetic && (!self.image.progressive || scan.start != 0) {
            Some(huffman_table(input, &tables.ac, selector.ac)?)
        } else {
            None
        };
        let sampling = if scan.components.len() == 1 {
            [1, 1]
        } else {
            [usize::from(plane.horizontal_sampling), usize::from(plane.vertical_sampling)]
        };
        Ok(PreparedComponent { selector, sampling, tables: [dc, ac], predictor: 0 })
    }

    fn decode_mcu_fast(
        &mut self,
        bits: &mut Bits<'_, '_>,
        scan: &mut [PreparedComponent<'_>],
        mx: usize,
        [my, storage_y]: [usize; 2],
        blocks: usize,
    ) -> bool {
        let Some(mut mcu) = bits.fast_mcu(blocks) else {
            return false;
        };
        // Padding has its own controller state. Keep it on the ordinary path.
        if scan.iter().any(|component| {
            let [h, v] = component.sampling;
            let plane = &self.image.components[component.selector.index];
            (mx + 1) * h > plane.blocks_wide || (my + 1) * v > plane.blocks_high
        }) {
            return false;
        }
        let mut predictors = [0; 10];
        for (component, predictor) in scan.iter().zip(&mut predictors) {
            let [h, v] = component.sampling;
            let [dc, ac] = component.tables;
            let plane = &mut self.image.components[component.selector.index];
            *predictor = component.predictor;
            for by in storage_y * v..(storage_y + 1) * v {
                let start = by * plane.blocks_wide + mx * h;
                for block in &mut plane.blocks[start..start + h] {
                    if mcu.block(block, dc.unwrap(), ac.unwrap(), predictor).is_none() {
                        // The first sequential scan started with zeroed planes.
                        // Restore even the partially decoded block before retry.
                        for component in scan.iter() {
                            let [h, v] = component.sampling;
                            let plane = &mut self.image.components[component.selector.index];
                            for by in storage_y * v..(storage_y + 1) * v {
                                let start = by * plane.blocks_wide + mx * h;
                                plane.blocks[start..start + h].fill([0; 64]);
                            }
                        }
                        return false;
                    }
                }
            }
        }
        for (component, predictor) in scan.iter_mut().zip(predictors) {
            component.predictor = predictor;
        }
        bits.commit_mcu(mcu);
        true
    }

    fn read_scan(
        &mut self,
        input: &mut Input<'_>,
        scan: &Scan,
        tables: &CodingTables,
        restart_interval: usize,
        #[cfg(target_arch = "x86_64")] mut output_rows: Option<&mut crate::pixels::row_groups::Controller>,
    ) -> Result<()> {
        let (mut scan_components, [columns, rows]) = self.prepare_scan(input, scan, tables)?;
        let progressive = self.image.progressive;
        let fast = !progressive && restart_interval == 0 && self.scans == 0;
        let blocks = scan_components.iter().map(|c| c.sampling[0] * c.sampling[1]).sum();
        let mut entropy = if self.arithmetic {
            Entropy::Arithmetic(Box::new(arithmetic::Arithmetic::new(
                input,
                &tables.conditioning,
            )))
        } else {
            let mut bits = Bits::new(input);
            if !progressive && restart_interval == 0 {
                bits.enable_fast_ac();
            }
            Entropy::Huffman(bits)
        };
        let mut restarts = 0;
        let mut eob_run = 0;
        let mut dummy: Block = [0; 64];
        for my in 0..rows {
            let storage_y = my;
            #[cfg(target_arch = "x86_64")]
            let storage_y = if output_rows.is_some() {
                for plane in &mut self.image.components {
                    plane.blocks.fill([0; 64]);
                }
                0
            } else {
                storage_y
            };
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
                        component.predictor = 0;
                    }
                }
                if matches!(&entropy, Entropy::Huffman(bits) if bits.insufficient_data()) {
                    continue;
                }
                if fast {
                    if let Entropy::Huffman(bits) = &mut entropy {
                        if self.decode_mcu_fast(bits, &mut scan_components, mx, [my, storage_y], blocks) {
                            continue;
                        }
                    }
                }
                for component in &mut scan_components {
                    let [h, v] = component.sampling;
                    let ci = component.selector.index;
                    let plane = &mut self.image.components[ci];
                    for by in my * v..(my + 1) * v {
                        for bx in mx * h..(mx + 1) * h {
                            let visible = bx < plane.blocks_wide && by < plane.blocks_high;
                            let padding = if visible {
                                None
                            } else {
                                self.smoothing
                                    .as_mut()
                                    .map(|state| state.components[ci].padding(bx, by))
                            };
                            let block = if visible {
                                let row = by - (my - storage_y) * v;
                                &mut plane.blocks[row * plane.blocks_wide + bx]
                            } else if let Some(padding) = &mut self.transcode_padding {
                                padding.entry((ci, bx, by)).or_insert([0; 64])
                            } else {
                                dummy.fill(0);
                                dummy[0] = padding.as_deref().copied().unwrap_or(0);
                                &mut dummy
                            };
                            match &mut entropy {
                                Entropy::Arithmetic(arithmetic) => {
                                    arithmetic.block(block, &component.selector, scan, progressive)?;
                                }
                                Entropy::Huffman(bits) => {
                                    component.decode_block(
                                        bits, block, scan, progressive, self.scans != 0, &mut eob_run,
                                    )?;
                                }
                            }
                            if let Some(saved) = padding {
                                *saved = block[0];
                            }
                        }
                    }
                }
            }
            #[cfg(target_arch = "x86_64")]
            if let Some(output) = &mut output_rows {
                #[cfg(feature = "stage-profile")]
                let _timer = crate::profile::Timer::start(crate::profile::Stage::DecodeOutput);
                output.push(&self.image, my, storage_y);
            }
        }
        if let Entropy::Arithmetic(arithmetic) = &mut entropy {
            arithmetic.finish()?;
        }
        if let Some(smoothing) = &mut self.smoothing {
            smoothing.update(scan);
        }
        self.scans += 1;
        Ok(())
    }
}

impl PreparedComponent<'_> {
    fn decode_block(
        &mut self,
        bits: &mut Bits<'_, '_>,
        block: &mut Block,
        scan: &Scan,
        progressive: bool,
        clear_sequential: bool,
        eob_run: &mut u16,
    ) -> Result<()> {
        let [dc, ac] = self.tables;
        if !progressive {
            // First-scan visible blocks start zeroed.
            if clear_sequential {
                block.fill(0);
            }
            bits.dc_first(block, dc.unwrap(), &mut self.predictor, 0)?;
            bits.ac_sequential(block, ac.unwrap())
        } else if scan.start == 0 {
            if let Some(table) = dc {
                bits.dc_first(block, table, &mut self.predictor, scan.low)
            } else {
                bits.dc_refine(block, scan.low)
            }
        } else {
            let band = &ZIGZAG[scan.start..=scan.end];
            if scan.high == 0 {
                bits.ac_first(block, ac.unwrap(), band, scan.low, true, eob_run)
            } else {
                bits.ac_refine(block, ac.unwrap(), band, scan.low, eob_run)
            }
        }
    }
}

impl Scan {
    fn read(input: &mut Input<'_>, frame: &Frame) -> Result<Self> {
        let bytes = input.segment()?;
        let Some((&count, rest)) = bytes.split_first() else {
            return Err(input.error(ErrorKind::InvalidMarker));
        };
        let count = usize::from(count);
        if !(1..=4).contains(&count) || rest.len() != count * 2 + 3 {
            return Err(input.error(ErrorKind::InvalidMarker));
        }
        let (selectors, params) = rest.split_at(count * 2);
        let mut components = Vec::with_capacity(count);
        for selector in selectors.as_chunks::<2>().0 {
            let id = selector[0];
            let index = frame
                .image
                .components
                .iter()
                .take(4)
                .enumerate()
                .find(|(index, plane)| {
                    plane.id == id && !components.iter().any(|c: &ScanComponent| c.index == *index)
                })
                .map(|(index, _)| index)
                .ok_or_else(|| input.error(ErrorKind::InvalidComponentId { id }))?;
            let (dc, ac) = (usize::from(selector[1] >> 4), usize::from(selector[1] & 15));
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
            return Err(input.error(ErrorKind::InvalidScanProgression {
                start: start as u8,
                end: end as u8,
                high,
                low,
            }));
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
