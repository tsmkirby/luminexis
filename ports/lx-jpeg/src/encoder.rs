//! In-memory JPEG compression. Algorithms follow libjpeg-turbo 3.2.1.
mod arithmetic;
pub(super) mod coefficients;
mod fdct;
pub(crate) mod huffman;
pub(super) mod lossless;
pub(super) mod transcode;
mod progressive;
pub(super) mod raw;
pub(crate) mod samples;
pub(super) mod scanlines;

use crate::{marker::ZIGZAG, Block, ColorSpace, DctMethod, Error, ErrorKind, QuantizationTable};
use std::{
    mem::MaybeUninit,
    sync::{atomic::{AtomicUsize, Ordering}, Mutex},
};

const MAX_DIMENSION: u16 = 65_500;
const MAX_MARKER: usize = 65_533;
const ICC_CHUNK: usize = MAX_MARKER - 14;

#[derive(Clone, Copy, Debug)]
pub struct Marker<'a> {
    /// APP0 through APP15 (0xe0 through 0xef) or COM (0xfe).
    pub code: u8,
    /// Marker data excluding the marker code and two-byte length.
    pub payload: &'a [u8],
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct JfifHeader {
    pub version: [u8; 2],
    pub density_unit: u8,
    pub density: [u16; 2],
}

impl Default for JfifHeader {
    fn default() -> Self {
        Self {
            version: [1, 1],
            density_unit: 0,
            density: [1, 1],
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum RestartInterval {
    #[default]
    None,
    Mcus(u16),
    Rows(u16),
}

/// A scan with zero-based component indexes in frame order.
#[derive(Clone, Copy, Debug)]
pub struct Scan<'a> {
    pub components: &'a [usize],
    pub start: u8,
    pub end: u8,
    pub high: u8,
    pub low: u8,
}

#[derive(Clone, Copy, Debug, Default)]
pub enum Progression<'a> {
    #[default]
    Sequential,
    DefaultScript,
    /// A script is sequential when its first scan sends coefficients 0 through 63.
    Custom(&'a [Scan<'a>]),
}

#[derive(Clone, Copy, Debug)]
pub struct ArithmeticConditioning {
    /// Lower and upper DC conditioning thresholds for luma and chroma.
    pub dc: [[u8; 2]; 2],
    /// AC spectral thresholds for luma and chroma.
    pub ac: [u8; 2],
}

impl Default for ArithmeticConditioning {
    fn default() -> Self {
        Self {
            dc: [[0, 1]; 2],
            ac: [5; 2],
        }
    }
}

#[derive(Clone, Debug)]
pub struct EncodeOptions<'a> {
    pub quality: i32,
    pub force_baseline: bool,
    pub dct_method: DctMethod,
    pub optimize_huffman: bool,
    /// Use arithmetic entropy coding with the specified conditioning tables.
    pub arithmetic: Option<ArithmeticConditioning>,
    pub progression: Progression<'a>,
    pub jpeg_color: ColorSpace,
    /// Horizontal and vertical sampling factors per JPEG component.
    pub sampling: Option<[[u8; 2]; 4]>,
    /// Final quantization values in natural order, replacing the scaled defaults.
    pub quantization_tables: [Option<QuantizationTable>; 4],
    /// Quantization table index per JPEG component, overriding the color defaults.
    pub quantization_selectors: Option<[u8; 4]>,
    pub restart: RestartInterval,
    /// Input smoothing factor from 0 through 100.
    pub smoothing: u8,
    /// None uses the color space default. Some(None) disables the automatic APP0.
    pub jfif: Option<Option<JfifHeader>>,
    pub adobe: Option<bool>,
    pub markers: &'a [Marker<'a>],
    /// ICC profile bytes, written after the caller's markers as one or more APP2 markers.
    pub icc_profile: &'a [u8],
}

impl Default for EncodeOptions<'_> {
    fn default() -> Self {
        Self {
            quality: 75,
            force_baseline: true,
            dct_method: DctMethod::Islow,
            optimize_huffman: false,
            arithmetic: None,
            progression: Progression::Sequential,
            jpeg_color: ColorSpace::Default,
            sampling: None,
            quantization_tables: [None; 4],
            quantization_selectors: None,
            restart: RestartInterval::None,
            smoothing: 0,
            jfif: None,
            adobe: None,
            markers: &[],
            icc_profile: &[],
        }
    }
}

/// A JPEG Huffman codebook in DHT order. Counts describe lengths 1 through 16.
#[derive(Clone, Copy, Debug)]
pub struct HuffmanTable<'a> {
    pub counts: [u8; 16],
    pub symbols: &'a [u8],
}

/// Huffman table overrides and selectors for DCT compression.
///
/// Slots 0 and 1 supply the standard luminance and chrominance tables by
/// default. Selectors are [DC, AC] pairs in JPEG component order. Optimized
/// sequential and progressive scans generate codebooks in the selected slots.
#[derive(Clone, Debug, Default)]
pub struct HuffmanTables<'a> {
    pub dc: [Option<HuffmanTable<'a>>; 4],
    pub ac: [Option<HuffmanTable<'a>>; 4],
    pub selectors: Option<[[u8; 2]; 4]>,
}

/// Table emission state for a series of DCT images with shared tables.
/// Each Huffman pair is ordered DC, AC. Clear a slot's sent flag after
/// changing its configured table, and use a fresh state to discard generated
/// Huffman codebooks.
#[derive(Clone, Default)]
pub struct SentTables {
    pub quantization: [bool; 4],
    pub huffman: [[bool; 2]; 4],
    generated: [Option<huffman::Table>; 8],
}

impl SentTables {
    pub fn suppress_all(&mut self, suppress: bool) {
        self.quantization.fill(suppress);
        self.huffman.fill([suppress; 2]);
    }

    /// Replace an optimized codebook with its configured codebook, marking
    /// the slot for emission on the next use.
    pub fn reset_huffman_slot(&mut self, slot: usize, ac: bool) -> Result<(), Error> {
        let flags = self.huffman.get_mut(slot)
            .ok_or_else(|| error(ErrorKind::MissingHuffmanTable { index: slot.try_into().unwrap_or(255) }))?;
        flags[usize::from(ac)] = false;
        self.generated[slot * 2 + usize::from(ac)] = None;
        Ok(())
    }

    fn initial(abbreviated: bool) -> Self {
        let mut state = Self::default();
        state.suppress_all(abbreviated);
        state
    }

    fn huffman_table(&self, configured: &HuffmanTables<'_>, index: usize) -> Result<huffman::Table, Error> {
        match &self.generated[index] {
            Some(table) => Ok(table.clone()),
            None => huffman::Table::configured(configured, index),
        }
    }

    fn emit_huffman(&mut self, output: &mut Stream, table: &huffman::Table, index: usize) {
        if !std::mem::replace(&mut self.huffman[index / 2][index % 2], true) {
            table.write(output, index);
        }
    }
}

impl HuffmanTables<'_> {
    /// Compress tightly packed 8-bit input with these Huffman settings.
    /// With `abbreviated`, reusable tables go in the companion tables stream.
    pub fn encode(
        &self, pixels: &[u8], width: usize, height: usize, input: ColorSpace,
        options: &EncodeOptions<'_>, abbreviated: bool,
    ) -> Result<Vec<u8>, Error> {
        encode_dct(Source::Packed8(pixels), width, height, input, options, &mut SentTables::initial(abbreviated), self)
    }

    /// Compress tightly packed 12-bit input with these Huffman settings.
    pub fn encode_12(
        &self, pixels: &[u16], width: usize, height: usize, input: ColorSpace,
        options: &EncodeOptions<'_>, abbreviated: bool,
    ) -> Result<Vec<u8>, Error> {
        encode_dct(Source::Packed12(pixels), width, height, input, options, &mut SentTables::initial(abbreviated), self)
    }

    /// Encode using per-slot sent flags and retain state on success.
    pub fn encode_with_table_state(
        &self, pixels: &[u8], width: usize, height: usize, input: ColorSpace,
        options: &EncodeOptions<'_>, state: &mut SentTables,
    ) -> Result<Vec<u8>, Error> {
        let mut next = state.clone();
        let jpeg = encode_dct(Source::Packed8(pixels), width, height, input, options, &mut next, self)?;
        *state = next;
        Ok(jpeg)
    }

    /// The 12-bit equivalent of [Self::encode_with_table_state].
    pub fn encode_12_with_table_state(
        &self, pixels: &[u16], width: usize, height: usize, input: ColorSpace,
        options: &EncodeOptions<'_>, state: &mut SentTables,
    ) -> Result<Vec<u8>, Error> {
        let mut next = state.clone();
        let jpeg = encode_dct(Source::Packed12(pixels), width, height, input, options, &mut next, self)?;
        *state = next;
        Ok(jpeg)
    }

    /// Emit the quantization and configured Huffman tables for abbreviated DCT streams.
    pub fn encode_tables(&self, options: &EncodeOptions<'_>) -> Result<Vec<u8>, Error> {
        self.encode_tables_with_state(options, &mut SentTables::default())
    }

    /// Emit only unsent table slots and mark each emitted slot as sent.
    pub fn encode_tables_with_state(
        &self, options: &EncodeOptions<'_>, state: &mut SentTables,
    ) -> Result<Vec<u8>, Error> {
        let mut next = state.clone();
        let mut output = Stream(vec![0xff, 0xd8]);
        for (index, table) in configured_quantization_tables(options).iter().enumerate() {
            if let Some(table) = table {
                validate_quantization_table(table)?;
                if !std::mem::replace(&mut next.quantization[index], true) {
                    output.quantization_table(table, index);
                }
            }
        }
        if options.arithmetic.is_none() {
            for index in 0..8 {
                let configured = if index % 2 == 0 { &self.dc } else { &self.ac };
                if (index < 4 || configured[index / 2].is_some() || next.generated[index].is_some())
                    && !next.huffman[index / 2][index % 2]
                {
                    let table = next.huffman_table(self, index)?;
                    next.emit_huffman(&mut output, &table, index);
                }
            }
        }
        output.0.extend_from_slice(&[0xff, 0xd9]);
        *state = next;
        Ok(output.0)
    }
}

/// Convert IJG quality to a linear quantization scale percentage.
pub fn quality_scale(quality: i32) -> i32 {
    let quality = quality.clamp(1, 100);
    if quality < 50 {
        5000 / quality
    } else {
        200 - 2 * quality
    }
}

/// Scale a quantization table as jpeg_add_quant_table does.
pub fn scale_quantization_table(
    base: &QuantizationTable,
    scale: i32,
    force_baseline: bool,
) -> QuantizationTable {
    let limit = if force_baseline { 255 } else { 32767 };
    base.map(|value| ((i64::from(value) * i64::from(scale) + 50) / 100).clamp(1, limit) as u16)
}

/// Encode a tightly packed, interleaved 8-bit RGB image.
pub fn encode_rgb(
    pixels: &[u8],
    width: usize,
    height: usize,
    options: &EncodeOptions<'_>,
) -> Result<Vec<u8>, Error> {
    encode(pixels, width, height, ColorSpace::Rgb, options)
}

/// Fills a tightly packed RGB strip whose first image row is given.
pub type FillRows<'a> = &'a (dyn Fn(usize, &mut [u8]) + Sync);
/// Calls a job once for each index below the count, on any threads.
pub type RunStrips<'a> = &'a dyn Fn(usize, &(dyn Fn(usize) + Sync));

/// [encode_rgb] for rows made on demand. The bytes are the same, but the packed
/// picture and its colour planes only ever exist as short strips, and `run` may
/// transform the strips in parallel. Input smoothing reads across strips, so it
/// still packs the whole picture.
pub fn encode_rgb_rows(
    width: usize,
    height: usize,
    options: &EncodeOptions<'_>,
    fill: FillRows<'_>,
    run: RunStrips<'_>,
) -> Result<Vec<u8>, Error> {
    if options.smoothing != 0 {
        validate_image(width, height, options)?;
        let mut pixels = vec![0; width * height * 3];
        fill(0, &mut pixels);
        return encode_rgb(&pixels, width, height, options);
    }
    encode_dct(
        Source::Rows { fill, run }, width, height, ColorSpace::Rgb, options,
        &mut SentTables::default(), &HuffmanTables::default(),
    )
}

/// Encode tightly packed 8-bit samples in the given input layout.
pub fn encode(
    pixels: &[u8],
    width: usize,
    height: usize,
    input: ColorSpace,
    options: &EncodeOptions<'_>,
) -> Result<Vec<u8>, Error> {
    HuffmanTables::default().encode(pixels, width, height, input, options, false)
}

/// Encode tightly packed 12-bit samples, each in the range 0 through 4095.
pub fn encode_12(
    pixels: &[u16],
    width: usize,
    height: usize,
    input: ColorSpace,
    options: &EncodeOptions<'_>,
) -> Result<Vec<u8>, Error> {
    HuffmanTables::default().encode_12(pixels, width, height, input, options, false)
}

/// Write the quantization tables and, for Huffman coding, the standard
/// Huffman tables in a JPEG tables-only stream. The tables match the image
/// streams from the same options, including any quantization overrides.
pub fn encode_tables(options: &EncodeOptions<'_>) -> Result<Vec<u8>, Error> {
    HuffmanTables::default().encode_tables(options)
}

/// Compress packed 8-bit samples with the tables from [encode_tables] omitted.
/// Optimized Huffman tables and arithmetic conditioning are still embedded.
/// Use the same options for this image and the companion tables-only stream.
pub fn encode_abbreviated(
    pixels: &[u8],
    width: usize,
    height: usize,
    input: ColorSpace,
    options: &EncodeOptions<'_>,
) -> Result<Vec<u8>, Error> {
    HuffmanTables::default().encode(pixels, width, height, input, options, true)
}

/// Compress packed 12-bit samples as in [encode_abbreviated].
pub fn encode_abbreviated_12(
    pixels: &[u16],
    width: usize,
    height: usize,
    input: ColorSpace,
    options: &EncodeOptions<'_>,
) -> Result<Vec<u8>, Error> {
    HuffmanTables::default().encode_12(pixels, width, height, input, options, true)
}

/// A downsampled component plane supplied to the raw compressor.
#[derive(Clone, Copy, Debug)]
pub struct RawEncodePlane<'a, T> {
    pub samples: &'a [T],
    /// Distance between row starts in samples.
    pub stride: usize,
}

/// Encode downsampled 8-bit planes in JPEG component order.
///
/// Each plane supplies complete 8-by-8 blocks, including caller-defined
/// samples in the partial blocks on the right and bottom. Additional dummy
/// MCU blocks are generated by the encoder. The color identifies the stored
/// JPEG color space. Set the component sampling factors in the options.
pub fn encode_raw(
    planes: &[RawEncodePlane<'_, u8>],
    width: usize,
    height: usize,
    color: ColorSpace,
    options: &EncodeOptions<'_>,
) -> Result<Vec<u8>, Error> {
    encode_dct(Source::Raw8(planes), width, height, color, options, &mut SentTables::default(), &HuffmanTables::default())
}

/// Encode downsampled 12-bit planes, with the layout of [encode_raw].
pub fn encode_raw_12(
    planes: &[RawEncodePlane<'_, u16>],
    width: usize,
    height: usize,
    color: ColorSpace,
    options: &EncodeOptions<'_>,
) -> Result<Vec<u8>, Error> {
    encode_dct(Source::Raw12(planes), width, height, color, options, &mut SentTables::default(), &HuffmanTables::default())
}

enum Source<'a> {
    Packed8(&'a [u8]),
    Packed12(&'a [u16]),
    Raw8(&'a [RawEncodePlane<'a, u8>]),
    Raw12(&'a [RawEncodePlane<'a, u16>]),
    Rows { fill: FillRows<'a>, run: RunStrips<'a> },
}

fn encode_dct(
    pixels: Source<'_>,
    width: usize,
    height: usize,
    input: ColorSpace,
    options: &EncodeOptions<'_>,
    state: &mut SentTables,
    huffman: &HuffmanTables<'_>,
) -> Result<Vec<u8>, Error> {
    let precision = match pixels {
        Source::Packed8(_) | Source::Raw8(_) | Source::Rows { .. } => 8,
        Source::Packed12(_) | Source::Raw12(_) => 12,
    };
    let raw = matches!(pixels, Source::Raw8(_) | Source::Raw12(_));
    validate_image(width, height, options)?;
    if options.smoothing > 100 {
        return Err(error(ErrorKind::InvalidFrame));
    }
    if let Some(conditioning) = options.arithmetic {
        conditioning.validate()?;
    }
    let jpeg = if raw {
        if !matches!(options.jpeg_color, ColorSpace::Default) && options.jpeg_color != input {
            return Err(error(ErrorKind::UnsupportedColorConversion));
        }
        input
    } else {
        match (options.jpeg_color, input) {
            (ColorSpace::Default, ColorSpace::Gray | ColorSpace::Cmyk | ColorSpace::Ycck) => input,
            (ColorSpace::Default, _) => ColorSpace::YCbCr,
            (color, _) => color,
        }
    };
    let mut components = components(jpeg, options)?;
    if let Some(selectors) = huffman.selectors {
        if options.arithmetic.is_some() {
            return Err(error(ErrorKind::UnsupportedProcess));
        }
        for (component, pair) in components.iter_mut().zip(selectors) {
            for index in pair {
                if index > 3 {
                    return Err(error(ErrorKind::MissingHuffmanTable { index }));
                }
            }
            component.huffman = pair.map(usize::from);
        }
    }
    let all = Scan {
        components: &COMPONENT_INDICES[..components.len()],
        start: 0,
        end: 63,
        high: 0,
        low: 0,
    };
    let default_script;
    let script = match options.progression {
        Progression::Sequential => std::slice::from_ref(&all),
        Progression::DefaultScript => {
            default_script = progressive::script(jpeg, components.len());
            &default_script
        }
        Progression::Custom(script) => script,
    };
    let progressive = script
        .first()
        .is_some_and(|scan| scan.start != 0 || scan.end != 63);
    if !matches!(options.progression, Progression::Sequential) {
        if progressive {
            progressive::validate(script, components.len(), precision)?;
        } else {
            validate_sequential(script, components.len())?;
        }
    }
    for scan in script {
        validate_mcu(&components, scan.components)?;
    }
    let quant = quantization_tables(options, &components)?;
    let max_h = components.iter().map(|c| c.h).max().unwrap();
    let max_v = components.iter().map(|c| c.v).max().unwrap();
    for component in &mut components {
        component.width = (width * component.h).div_ceil(max_h * 8);
        component.height = (height * component.v).div_ceil(max_v * 8);
    }
    #[cfg(target_arch = "x86_64")]
    if let Source::Packed8(bytes) = &pixels {
        if packed_rgb_420([input, jpeg], [width, height], bytes, &components, options)
            && options.arithmetic.is_none()
            && matches!(options.progression, Progression::Sequential)
            && !options.optimize_huffman
            && matches!(options.restart, RestartInterval::None)
            && huffman.selectors.is_none()
            && huffman::Table::uses_standard(huffman)
            && state.generated.iter().all(Option::is_none)
        {
            let mut output = dct_header(
                &components, &quant,
                FrameParameters { dimensions: [width as u16, height as u16], precision, color: jpeg },
                options, state, 0xc0,
            );
            let mut strip = samples::Rgb420Strip::new(width, &components, &quant, options.dct_method);
            huffman::sequential_rgb420(
                &mut output, &mut components, state, bytes.chunks(width * 16 * 3), &mut strip,
            )?;
            output.0.extend_from_slice(&[0xff, 0xd9]);
            return Ok(output.0);
        }
    }
    let run = match pixels {
        Source::Rows { run, .. } => Some(run),
        _ => None,
    };
    match pixels {
        Source::Raw8(planes) => {
            prepare_raw(
                planes,
                &mut components,
                &quant,
                options.dct_method,
                raw_blocks8,
            )?;
        }
        Source::Raw12(planes) => {
            prepare_raw(
                planes,
                &mut components,
                &quant,
                options.dct_method,
                raw_blocks12,
            )?;
        }
        Source::Rows { fill, run } => {
            let converter = samples::Converter::new(input, jpeg)?;
            prepare_rows(
                fill, run, &converter, [width, height], [max_h, max_v],
                &mut components, &quant, options.dct_method,
            )?;
        }
        packed => prepare_packed(PackedPreparation {
            packed,
            colors: [input, jpeg],
            dimensions: [width, height],
            max_sampling: [max_h, max_v],
            components: &mut components,
            quant: &quant,
            options,
        })?,
    }
    write_dct(
        &components,
        &quant,
        FrameParameters {
            dimensions: [width as u16, height as u16],
            precision,
            color: jpeg,
        },
        script,
        options,
        state,
        huffman,
        run,
    )
}

struct FrameParameters {
    dimensions: [u16; 2],
    precision: u8,
    color: ColorSpace,
}

fn write_dct(
    components: &[Component],
    quant: &[Option<QuantizationTable>; 4],
    FrameParameters { dimensions, precision, color }: FrameParameters,
    script: &[Scan<'_>],
    options: &EncodeOptions<'_>,
    state: &mut SentTables,
    huffman: &HuffmanTables<'_>,
    run: Option<RunStrips<'_>>,
) -> Result<Vec<u8>, Error> {
    let progressive = script[0].start != 0 || script[0].end != 63;
    let max_h = components.iter().map(|c| c.h).max().unwrap();
    let max_v = components.iter().map(|c| c.v).max().unwrap();
    let geometry = ScanGeometry {
        interleaved: [
            usize::from(dimensions[0]).div_ceil(max_h * 8),
            usize::from(dimensions[1]).div_ceil(max_v * 8),
        ],
        restart: options.restart,
    };
    let sof = match (options.arithmetic.is_some(), progressive) {
        (true, true) => 0xca,
        (true, false) => 0xc9,
        (false, true) => 0xc2,
        (false, false) => 0xc0,
    };
    let frame = FrameParameters { dimensions, precision, color };
    let mut output = dct_header(components, quant, frame, options, state, sof);
    if let Some(conditioning) = options.arithmetic {
        arithmetic::write(&mut output, components, geometry, script, conditioning)?;
    } else if progressive {
        progressive::write(&mut output, components, geometry, script, precision, state)?;
    } else {
        #[cfg(feature = "stage-profile")]
        let _stage_timer = crate::profile::Timer::start(crate::profile::Stage::Entropy);
        if precision == 12 {
            let optimize = options.optimize_huffman
                || state.generated.iter().all(Option::is_none) && huffman::Table::uses_standard(huffman);
            huffman::sequential::<14>(
                &mut output, components, geometry, script, optimize, huffman, state, run,
            )?;
        } else {
            huffman::sequential::<10>(
                &mut output,
                components,
                geometry,
                script,
                options.optimize_huffman,
                huffman,
                state,
                run,
            )?;
        }
    }
    output.0.extend_from_slice(&[0xff, 0xd9]);
    Ok(output.0)
}

fn dct_header(
    components: &[Component],
    quant: &[Option<QuantizationTable>; 4],
    FrameParameters { dimensions, precision, color }: FrameParameters,
    options: &EncodeOptions<'_>,
    state: &mut SentTables,
    sof: u8,
) -> Stream {
    let mut output = Stream(Vec::new());
    output.0.extend_from_slice(&[0xff, 0xd8]);
    output.metadata(color, options);
    output.frame(components, quant, dimensions, precision, sof, state);
    output
}

#[cfg(target_arch = "x86_64")]
fn packed_rgb_420(
    colors: [ColorSpace; 2],
    [width, height]: [usize; 2],
    bytes: &[u8],
    components: &[Component],
    options: &EncodeOptions<'_>,
) -> bool {
    let [y, cb, cr] = components else {
        return false;
    };
    colors == [ColorSpace::Rgb, ColorSpace::YCbCr]
        && width.checked_mul(height).and_then(|n| n.checked_mul(3)) == Some(bytes.len())
        && options.smoothing == 0
        && [y.h, y.v, cb.h, cb.v, cr.h, cr.v] == [2, 2, 1, 1, 1, 1]
        && is_x86_feature_detected!("avx2")
}

struct PackedPreparation<'a, 'b> {
    packed: Source<'a>,
    colors: [ColorSpace; 2],
    dimensions: [usize; 2],
    max_sampling: [usize; 2],
    components: &'b mut [Component],
    quant: &'b [Option<QuantizationTable>; 4],
    options: &'b EncodeOptions<'a>,
}

fn prepare_packed(preparation: PackedPreparation<'_, '_>) -> Result<(), Error> {
    let PackedPreparation {
        packed,
        colors: [input, jpeg],
        dimensions: [width, height],
        max_sampling: [max_h, max_v],
        components,
        quant,
        options,
    } = preparation;
    if components
        .iter()
        .any(|c| max_h % c.h != 0 || max_v % c.v != 0)
    {
        return Err(error(ErrorKind::UnsupportedSampling));
    }
    let converter = samples::Converter::new(input, jpeg)?;
    let expected = width
        .checked_mul(height)
        .and_then(|n| n.checked_mul(converter.channels()))
        .ok_or_else(|| error(ErrorKind::ResourceLimit))?;
    #[cfg(target_arch = "x86_64")]
    if let Source::Packed8(bytes) = &packed {
        if packed_rgb_420([input, jpeg], [width, height], bytes, components, options) {
            let mut strip = samples::Rgb420Strip::new(width, components, quant, options.dct_method);
            for component in &mut *components {
                component.blocks.try_reserve_exact(component.width * component.height)
                    .map_err(|_| error(ErrorKind::ResourceLimit))?;
            }
            for pixels in bytes.chunks(width * 16 * 3) {
                strip.append_blocks(pixels, components);
            }
            return Ok(());
        }
    }
    let context_rows = options.smoothing != 0
        && components
            .iter()
            .any(|c| matches!((max_h / c.h, max_v / c.v), (1, 1) | (2, 2)));
    #[cfg(feature = "stage-profile")]
    let stage_timer = crate::profile::Timer::start(crate::profile::Stage::Color);
    enum Planes {
        Bytes(Vec<Vec<u8>>),
        Words(Vec<Vec<u16>>),
    }
    let planes = match packed {
        Source::Packed8(bytes) if bytes.len() == expected => {
            Planes::Bytes(converter.planes(bytes, width * height, components.len())?)
        }
        Source::Packed12(words) if words.len() == expected && words.iter().all(|&s| s <= 4095) => {
            Planes::Words(converter.planes12(words, width * height, components.len())?)
        }
        _ => return Err(error(ErrorKind::InvalidFrame)),
    };
    #[cfg(feature = "stage-profile")]
    drop(stage_timer);
    for (index, component) in components.iter_mut().enumerate() {
        let sample_rows = if context_rows {
            component.height * 8
        } else {
            height.div_ceil(max_v) * component.v
        };
        let table = quant[component.quant].as_ref().unwrap();
        let dimensions = [width, height];
        let ratios = [max_h / component.h, max_v / component.v];
        let grid = [component.width, component.height];
        #[cfg(feature = "stage-profile")]
        let _stage_timer = crate::profile::Timer::start(crate::profile::Stage::SamplePreparation);
        component.blocks = match &planes {
            Planes::Bytes(planes) => samples::blocks(
                &planes[index],
                dimensions,
                ratios,
                grid,
                options.smoothing,
                sample_rows,
                &fdct::Transform::new(options.dct_method, table),
            )?,
            Planes::Words(planes) => samples::blocks12(
                &planes[index],
                dimensions,
                ratios,
                grid,
                options.smoothing,
                sample_rows,
                &fdct::Transform12::new(options.dct_method, table),
            )?,
        };
    }
    Ok(())
}

/// Convert, downsample and transform an unsmoothed picture in whole-MCU strips.
/// Only the last strip can be partial, so edge replication stays inside a strip.
#[allow(clippy::too_many_arguments)]
fn prepare_rows(
    fill: FillRows<'_>,
    run: RunStrips<'_>,
    converter: &samples::Converter,
    [width, height]: [usize; 2],
    [max_h, max_v]: [usize; 2],
    components: &mut [Component],
    quant: &[Option<QuantizationTable>; 4],
    method: DctMethod,
) -> Result<(), Error> {
    if components.iter().any(|c| max_h % c.h != 0 || max_v % c.v != 0) {
        return Err(error(ErrorKind::UnsupportedSampling));
    }
    let limit = || error(ErrorKind::ResourceLimit);
    let mcu = max_v * 8;
    let strip = mcu * (16 / mcu).max(1);
    let strips = height.div_ceil(strip);
    let plans: Vec<_> = components.iter().map(|c| {
        let transform = fdct::Transform::new(method, quant[c.quant].as_ref().unwrap());
        (c.width, c.v, [max_h / c.h, max_v / c.v], transform)
    }).collect();
    let mut outputs: Vec<Vec<&mut [MaybeUninit<Block>]>> = Vec::new();
    outputs.resize_with(strips, Vec::new);
    for component in &mut *components {
        let count = component.width * component.height;
        component.blocks.try_reserve_exact(count).map_err(|_| limit())?;
        let part = component.width * component.v * (strip / mcu);
        let parts = component.blocks.spare_capacity_mut()[..count].chunks_mut(part);
        for (output, part) in outputs.iter_mut().zip(parts) {
            output.push(part);
        }
    }
    let outputs: Vec<_> = outputs.into_iter().map(|output| Mutex::new(Some(output))).collect();
    let finished = AtomicUsize::new(0);
    run(strips, &|index| {
        // Taking the slices means a strip counts once, however often it is run.
        let Some(output) = outputs[index].lock().unwrap().take() else { return };
        let first = index * strip;
        let rows = strip.min(height - first);
        let mut pixels = vec![0; width * rows * 3];
        fill(first, &mut pixels);
        let Ok(planes) = converter.planes(&pixels, width * rows, plans.len()) else { return };
        for ((part, plane), (columns, v, ratios, transform)) in output.into_iter().zip(&planes).zip(&plans) {
            let grid = [*columns, part.len() / columns];
            let sample_rows = rows.div_ceil(max_v) * v;
            let Ok(blocks) = samples::blocks(plane, [width, rows], *ratios, grid, 0, sample_rows, transform)
            else { return };
            assert_eq!(blocks.len(), part.len());
            for (slot, block) in part.iter_mut().zip(blocks) {
                slot.write(block);
            }
        }
        finished.fetch_add(1, Ordering::Release);
    });
    drop(outputs);
    if finished.load(Ordering::Acquire) != strips {
        return Err(limit());
    }
    for component in components {
        // SAFETY: the capacity was reserved above, the strips cover these blocks
        // exactly, and each one was counted only after writing all of its blocks.
        unsafe { component.blocks.set_len(component.width * component.height) };
    }
    Ok(())
}

fn prepare_raw<T>(
    planes: &[RawEncodePlane<'_, T>],
    components: &mut [Component],
    quant: &[Option<QuantizationTable>; 4],
    method: DctMethod,
    blocks: impl Fn(&[T], usize, [usize; 2], DctMethod, &QuantizationTable) -> Result<Vec<Block>, Error>,
) -> Result<(), Error> {
    if planes.len() != components.len() {
        return Err(error(ErrorKind::InvalidFrame));
    }
    for (plane, component) in planes.iter().zip(components) {
        let rows = component.height * 8;
        let length = plane
            .stride
            .checked_mul(rows)
            .ok_or_else(|| error(ErrorKind::ResourceLimit))?;
        if plane.stride < component.width * 8 || plane.samples.len() < length {
            return Err(error(ErrorKind::InvalidFrame));
        }
        component.blocks = blocks(
            &plane.samples[..length],
            plane.stride,
            [component.width, component.height],
            method,
            quant[component.quant].as_ref().unwrap(),
        )?;
    }
    Ok(())
}

fn raw_blocks8(
    plane: &[u8],
    stride: usize,
    grid: [usize; 2],
    method: DctMethod,
    quant: &QuantizationTable,
) -> Result<Vec<Block>, Error> {
    let rows = grid[1] * 8;
    samples::blocks(
        plane,
        [stride, rows],
        [1, 1],
        grid,
        0,
        rows,
        &fdct::Transform::new(method, quant),
    )
}

fn raw_blocks12(
    plane: &[u16],
    stride: usize,
    grid: [usize; 2],
    method: DctMethod,
    quant: &QuantizationTable,
) -> Result<Vec<Block>, Error> {
    if plane
        .chunks_exact(stride)
        .any(|row| row[..grid[0] * 8].iter().any(|&s| s > 4095))
    {
        return Err(error(ErrorKind::InvalidFrame));
    }
    let rows = grid[1] * 8;
    samples::blocks12(
        plane,
        [stride, rows],
        [1, 1],
        grid,
        0,
        rows,
        &fdct::Transform12::new(method, quant),
    )
}

struct Component {
    id: u8,
    h: usize,
    v: usize,
    quant: usize,
    huffman: [usize; 2],
    width: usize,
    height: usize,
    blocks: Vec<Block>,
}

fn components(color: ColorSpace, options: &EncodeOptions<'_>) -> Result<Vec<Component>, Error> {
    let ids: &[u8] = match color {
        ColorSpace::Gray => &[1],
        ColorSpace::Rgb => b"RGB",
        ColorSpace::YCbCr => &[1, 2, 3],
        ColorSpace::Cmyk => b"CMYK",
        ColorSpace::Ycck => &[1, 2, 3, 4],
        _ => return Err(error(ErrorKind::UnsupportedColorConversion)),
    };
    let ycc = matches!(color, ColorSpace::YCbCr | ColorSpace::Ycck);
    let mut components = Vec::with_capacity(ids.len());
    for (i, &id) in ids.iter().enumerate() {
        let chroma = ycc && matches!(i, 1 | 2);
        let [h, v] = options
            .sampling
            .map_or(if ycc && !chroma { [2, 2] } else { [1, 1] }, |factors| {
                factors[i]
            });
        if !(1..=4).contains(&h) || !(1..=4).contains(&v) {
            return Err(error(ErrorKind::InvalidSamplingFactors));
        }
        let huffman = usize::from(chroma);
        components.push(Component {
            id,
            h: usize::from(h),
            v: usize::from(v),
            quant: options
                .quantization_selectors
                .map_or(huffman, |selectors| usize::from(selectors[i])),
            huffman: [huffman; 2],
            width: 0,
            height: 0,
            blocks: Vec::new(),
        });
    }
    Ok(components)
}

fn validate_sequential(script: &[Scan<'_>], components: usize) -> Result<(), Error> {
    let mut sent = [false; COMPONENT_INDICES.len()];
    for scan in script {
        if (scan.start, scan.end, scan.high, scan.low) != (0, 63, 0, 0)
            || scan.components.is_empty()
            || !scan.components.windows(2).all(|pair| pair[0] < pair[1])
        {
            return Err(error(ErrorKind::InvalidScan));
        }
        for &index in scan.components {
            if index >= components || sent[index] {
                return Err(error(ErrorKind::InvalidScan));
            }
            sent[index] = true;
        }
    }
    if sent[..components].contains(&false) {
        return Err(error(ErrorKind::InvalidScan));
    }
    Ok(())
}

#[derive(Clone, Copy)]
struct ScanGeometry {
    interleaved: [usize; 2],
    restart: RestartInterval,
}

impl ScanGeometry {
    fn for_scan(self, components: &[Component], selected: &[usize]) -> ([usize; 2], u16) {
        let grid = if let [index] = selected {
            let component = &components[*index];
            [component.width, component.height]
        } else {
            self.interleaved
        };
        let interval = match self.restart {
            RestartInterval::None => 0,
            RestartInterval::Mcus(mcus) => mcus,
            RestartInterval::Rows(rows) => (usize::from(rows) * grid[0]).min(65535) as u16,
        };
        (grid, interval)
    }
}

fn validate_mcu(components: &[Component], selected: &[usize]) -> Result<(), Error> {
    if selected.len() > 4 {
        return Err(error(ErrorKind::TooManyComponents { count: selected.len() as u8, maximum: 4 }));
    }
    if selected.len() > 1
        && selected
            .iter()
            .map(|&ci| {
                let component = &components[ci];
                component.h * component.v
            })
            .sum::<usize>()
            > 10
    {
        return Err(error(ErrorKind::InterleavedMcuTooLarge));
    }
    Ok(())
}

const COMPONENT_INDICES: [usize; 10] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9];

fn visit_mcu(
    components: &[Component],
    selected: &[usize],
    x: usize,
    y: usize,
    mut visit: impl FnMut(usize, &Block) -> Result<(), Error>,
) -> Result<(), Error> {
    for &ci in selected {
        let component = &components[ci];
        let (h, v) = if selected.len() == 1 {
            (1, 1)
        } else {
            (component.h, component.v)
        };
        let mut dummy = [0; 64];
        for dy in 0..v {
            for dx in 0..h {
                let bx = x * h + dx;
                let by = y * v + dy;
                let block = if bx < component.width && by < component.height {
                    let block = &component.blocks[by * component.width + bx];
                    dummy[0] = block[0];
                    block
                } else {
                    &dummy
                };
                visit(ci, block)?;
            }
        }
    }
    Ok(())
}

fn configured_quantization_tables(options: &EncodeOptions<'_>) -> [Option<QuantizationTable>; 4] {
    let mut tables = options.quantization_tables;
    for (i, base) in [&LUMA, &CHROMA].into_iter().enumerate() {
        tables[i].get_or_insert_with(|| {
            scale_quantization_table(base, quality_scale(options.quality), options.force_baseline)
        });
    }
    tables
}

fn validate_quantization_table(table: &QuantizationTable) -> Result<(), Error> {
    if table.iter().any(|&q| !(1..=32767).contains(&q)) {
        return Err(error(ErrorKind::InvalidTable));
    }
    Ok(())
}

fn quantization_tables(
    options: &EncodeOptions<'_>,
    components: &[Component],
) -> Result<[Option<QuantizationTable>; 4], Error> {
    let tables = configured_quantization_tables(options);
    for component in components {
        let index = component.quant as u8;
        let table = tables
            .get(component.quant)
            .ok_or_else(|| error(ErrorKind::InvalidQuantizationTableIndex { index }))?
            .as_ref()
            .ok_or_else(|| error(ErrorKind::MissingQuantizationTable { index }))?;
        validate_quantization_table(table)?;
    }
    Ok(tables)
}

struct Stream(Vec<u8>);

impl Stream {
    fn segment(&mut self, code: u8, payload: &[u8]) {
        self.segment_parts(code, payload, &[]);
    }

    fn segment_parts(&mut self, code: u8, first: &[u8], second: &[u8]) {
        let length = (2 + first.len() + second.len()) as u16;
        self.0.extend_from_slice(&[0xff, code]);
        self.0.extend_from_slice(&length.to_be_bytes());
        self.0.extend_from_slice(first);
        self.0.extend_from_slice(second);
    }

    fn metadata(&mut self, jpeg: ColorSpace, options: &EncodeOptions<'_>) {
        let jfif = options.jfif.unwrap_or_else(|| {
            matches!(jpeg, ColorSpace::Gray | ColorSpace::YCbCr).then(JfifHeader::default)
        });
        if let Some(header) = jfif {
            let [x, y] = header.density.map(u16::to_be_bytes);
            self.segment(
                0xe0,
                &[
                    b'J',
                    b'F',
                    b'I',
                    b'F',
                    0,
                    header.version[0],
                    header.version[1],
                    header.density_unit,
                    x[0],
                    x[1],
                    y[0],
                    y[1],
                    0,
                    0,
                ],
            );
        }
        if options.adobe.unwrap_or(matches!(
            jpeg,
            ColorSpace::Rgb | ColorSpace::Cmyk | ColorSpace::Ycck
        )) {
            let transform = match jpeg {
                ColorSpace::YCbCr => 1,
                ColorSpace::Ycck => 2,
                _ => 0,
            };
            self.segment_parts(0xee, b"Adobe", &[0, 100, 0, 0, 0, 0, transform]);
        }
        for marker in options.markers {
            self.segment(marker.code, marker.payload);
        }
        let chunks = options.icc_profile.chunks(ICC_CHUNK);
        let count = chunks.len() as u8;
        for (index, chunk) in chunks.enumerate() {
            let mut header = *b"ICC_PROFILE\0\0\0";
            header[12] = (index + 1) as u8;
            header[13] = count;
            self.segment_parts(0xe2, &header, chunk);
        }
    }

    fn quantization_table(&mut self, table: &QuantizationTable, index: usize) -> bool {
        let wide = table.iter().any(|&q| q > 255);
        let mut data = Vec::with_capacity(129);
        data.push((u8::from(wide) << 4) | index as u8);
        for i in ZIGZAG {
            let bytes = table[i].to_be_bytes();
            data.extend_from_slice(if wide { &bytes } else { &bytes[1..] });
        }
        self.segment(0xdb, &data);
        wide
    }

    fn frame(
        &mut self,
        components: &[Component],
        quant: &[Option<QuantizationTable>; 4],
        [width, height]: [u16; 2],
        precision: u8,
        sof: u8,
        state: &mut SentTables,
    ) {
        let mut visited = [false; 4];
        let mut wide = false;
        for component in components {
            let index = component.quant;
            if std::mem::replace(&mut visited[index], true) {
                continue;
            }
            let table = quant[index].as_ref().unwrap();
            // The table's precision affects SOF even when the DQT is suppressed.
            wide |= if std::mem::replace(&mut state.quantization[index], true) {
                table.iter().any(|&q| q > 255)
            } else {
                self.quantization_table(table, index)
            };
        }
        self.sof(
            components,
            width,
            height,
            precision,
            if sof == 0xc0 && (wide || precision != 8
                || components.iter().any(|component| component.huffman.iter().any(|&index| index > 1))) {
                0xc1
            } else {
                sof
            },
        );
    }

    fn sof(&mut self, components: &[Component], width: u16, height: u16, precision: u8, code: u8) {
        let mut data = vec![precision];
        data.extend_from_slice(&height.to_be_bytes());
        data.extend_from_slice(&width.to_be_bytes());
        data.push(components.len() as u8);
        for component in components {
            data.extend_from_slice(&[
                component.id,
                ((component.h << 4) | component.v) as u8,
                component.quant as u8,
            ]);
        }
        self.segment(code, &data);
    }
}

pub(crate) fn validate_dimensions(width: usize, height: usize) -> Result<(), Error> {
    if width == 0 || height == 0 {
        return Err(error(ErrorKind::EmptyImage));
    }
    if width.max(height) > usize::from(MAX_DIMENSION) {
        return Err(error(ErrorKind::ImageTooBig {
            maximum: MAX_DIMENSION,
        }));
    }
    Ok(())
}

fn validate_image(width: usize, height: usize, options: &EncodeOptions<'_>) -> Result<(), Error> {
    validate_dimensions(width, height)?;
    if options
        .markers
        .iter()
        .any(|m| !matches!(m.code, 0xe0..=0xef | 0xfe) || m.payload.len() > MAX_MARKER)
        || options.icc_profile.len().div_ceil(ICC_CHUNK) > 255
    {
        return Err(error(ErrorKind::InvalidMarker));
    }

    Ok(())
}

fn error(kind: ErrorKind) -> Error {
    Error { kind, offset: 0 }
}

const LUMA: QuantizationTable = [
    16, 11, 10, 16, 24, 40, 51, 61, 12, 12, 14, 19, 26, 58, 60, 55, 14, 13, 16, 24, 40, 57, 69, 56,
    14, 17, 22, 29, 51, 87, 80, 62, 18, 22, 37, 56, 68, 109, 103, 77, 24, 35, 55, 64, 81, 104, 113,
    92, 49, 64, 78, 87, 103, 121, 120, 101, 72, 92, 95, 98, 112, 100, 103, 99,
];
const CHROMA: QuantizationTable = [
    17, 18, 24, 47, 99, 99, 99, 99, 18, 21, 26, 66, 99, 99, 99, 99, 24, 26, 56, 99, 99, 99, 99, 99,
    47, 66, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
    99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
];
