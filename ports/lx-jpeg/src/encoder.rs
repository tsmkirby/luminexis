//! In-memory JPEG compression. Algorithms follow libjpeg-turbo 3.2.1.
mod arithmetic;
mod fdct;
mod huffman;
pub(super) mod lossless;
mod progressive;
mod samples;

use crate::{marker::ZIGZAG, Block, ColorSpace, DctMethod, Error, ErrorKind, QuantizationTable};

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

/// A progressive scan with zero-based component indexes in frame order.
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

/// Encode tightly packed 8-bit samples in the given input layout.
pub fn encode(
    pixels: &[u8],
    width: usize,
    height: usize,
    input: ColorSpace,
    options: &EncodeOptions<'_>,
) -> Result<Vec<u8>, Error> {
    validate_image(width, height, options)?;
    if options.smoothing > 100 {
        return Err(error(ErrorKind::InvalidFrame));
    }
    if let Some(conditioning) = options.arithmetic {
        conditioning.validate()?;
    }
    let jpeg = match (options.jpeg_color, input) {
        (ColorSpace::Default, ColorSpace::Gray | ColorSpace::Cmyk | ColorSpace::Ycck) => input,
        (ColorSpace::Default, _) => ColorSpace::YCbCr,
        (color, _) => color,
    };
    let mut components = components(jpeg, options)?;
    let script = match options.progression {
        Progression::Sequential => None,
        Progression::DefaultScript => Some(progressive::script(jpeg, components.len())),
        Progression::Custom(script) => {
            progressive::validate(script, components.len())?;
            Some(script.to_vec())
        }
    };
    if let Some(script) = &script {
        for scan in script {
            validate_mcu(&components, scan.components)?;
        }
    } else {
        validate_mcu(&components, &COMPONENT_INDICES[..components.len()])?;
    }
    let converter = samples::Converter::new(input, jpeg)?;
    let expected = width
        .checked_mul(height)
        .and_then(|n| n.checked_mul(converter.channels()))
        .ok_or_else(|| error(ErrorKind::ResourceLimit))?;
    if pixels.len() != expected {
        return Err(error(ErrorKind::InvalidFrame));
    }
    let quant = quantization_tables(options, &components)?;
    let max_h = components.iter().map(|c| c.h).max().unwrap();
    let max_v = components.iter().map(|c| c.v).max().unwrap();
    if components
        .iter()
        .any(|c| max_h % c.h != 0 || max_v % c.v != 0)
    {
        return Err(error(ErrorKind::UnsupportedSampling));
    }
    let context_rows = options.smoothing != 0
        && components
            .iter()
            .any(|c| matches!((max_h / c.h, max_v / c.v), (1, 1) | (2, 2)));
    #[cfg(feature = "stage-profile")]
    let stage_timer = crate::profile::Timer::start(crate::profile::Stage::Color);
    let planes = converter.planes(pixels, width * height, components.len())?;
    #[cfg(feature = "stage-profile")]
    drop(stage_timer);
    for (component, plane) in components.iter_mut().zip(planes) {
        let h_ratio = max_h / component.h;
        let v_ratio = max_v / component.v;
        component.width = width.div_ceil(8 * h_ratio);
        component.height = height.div_ceil(8 * v_ratio);
        let sample_rows = if context_rows {
            component.height * 8
        } else {
            height.div_ceil(max_v) * component.v
        };
        let transform = fdct::Transform::new(options.dct_method, &quant[component.quant].unwrap());
        #[cfg(feature = "stage-profile")]
        let _stage_timer = crate::profile::Timer::start(crate::profile::Stage::SamplePreparation);
        component.blocks = samples::blocks(
            &plane,
            [width, height],
            [h_ratio, v_ratio],
            [component.width, component.height],
            options.smoothing,
            sample_rows,
            &transform,
        )?;
    }
    let columns = if components.len() == 1 {
        components[0].width
    } else {
        width.div_ceil(max_h * 8)
    };
    let rows = if components.len() == 1 {
        components[0].height
    } else {
        height.div_ceil(max_v * 8)
    };
    let restart = match options.restart {
        RestartInterval::None => 0,
        RestartInterval::Mcus(mcus) => mcus,
        RestartInterval::Rows(rows) => (usize::from(rows) * columns).min(65535) as u16,
    };

    let mut output = Stream(Vec::new());
    output.0.extend_from_slice(&[0xff, 0xd8]);
    output.metadata(jpeg, options);
    let sof = match (options.arithmetic.is_some(), script.is_some()) {
        (true, true) => 0xca,
        (true, false) => 0xc9,
        (false, true) => 0xc2,
        (false, false) => 0xc0,
    };
    output.frame(&components, &quant, width as u16, height as u16, sof);
    if let Some(conditioning) = options.arithmetic {
        let all = Scan {
            components: &COMPONENT_INDICES[..components.len()],
            start: 0,
            end: 63,
            high: 0,
            low: 0,
        };
        arithmetic::write(
            &mut output,
            &components,
            columns,
            rows,
            options.restart,
            script.as_deref().unwrap_or(&[all]),
            conditioning,
        )?;
    } else if let Some(script) = script {
        progressive::write(
            &mut output,
            &components,
            columns,
            rows,
            options.restart,
            &script,
        )?;
    } else {
        #[cfg(feature = "stage-profile")]
        let _stage_timer = crate::profile::Timer::start(crate::profile::Stage::Entropy);
        huffman::sequential(
            &mut output,
            &components,
            columns,
            rows,
            restart,
            options.optimize_huffman,
        )?;
    }
    output.0.extend_from_slice(&[0xff, 0xd9]);
    Ok(output.0)
}

struct Component {
    id: u8,
    h: usize,
    v: usize,
    quant: usize,
    huffman: usize,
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
            huffman,
            width: 0,
            height: 0,
            blocks: Vec::new(),
        });
    }
    Ok(components)
}

fn validate_mcu(components: &[Component], selected: &[usize]) -> Result<(), Error> {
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

const COMPONENT_INDICES: [usize; 4] = [0, 1, 2, 3];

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

fn quantization_tables(
    options: &EncodeOptions<'_>,
    components: &[Component],
) -> Result<[Option<QuantizationTable>; 4], Error> {
    let mut tables = options.quantization_tables;
    for (i, base) in [&LUMA, &CHROMA].into_iter().enumerate() {
        tables[i].get_or_insert_with(|| {
            scale_quantization_table(base, quality_scale(options.quality), options.force_baseline)
        });
    }
    for component in components {
        let index = component.quant as u8;
        let table = tables
            .get(component.quant)
            .ok_or_else(|| error(ErrorKind::InvalidQuantizationTableIndex { index }))?
            .as_ref()
            .ok_or_else(|| error(ErrorKind::MissingQuantizationTable { index }))?;
        if table.iter().any(|&q| !(1..=32767).contains(&q)) {
            return Err(error(ErrorKind::InvalidTable));
        }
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

    fn frame(
        &mut self,
        components: &[Component],
        quant: &[Option<QuantizationTable>; 4],
        width: u16,
        height: u16,
        sof: u8,
    ) {
        let mut sent = [false; 4];
        let mut wide = false;
        for component in components {
            let index = component.quant;
            if sent[index] {
                continue;
            }
            sent[index] = true;
            let table = quant[index].as_ref().unwrap();
            let is_wide = table.iter().any(|&q| q > 255);
            wide |= is_wide;
            let mut data = Vec::with_capacity(129);
            data.push((u8::from(is_wide) << 4) | index as u8);
            for i in ZIGZAG {
                let bytes = table[i].to_be_bytes();
                data.extend_from_slice(if is_wide { &bytes } else { &bytes[1..] });
            }
            self.segment(0xdb, &data);
        }
        self.sof(
            components,
            width,
            height,
            8,
            if sof == 0xc0 && wide { 0xc1 } else { sof },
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

fn validate_image(width: usize, height: usize, options: &EncodeOptions<'_>) -> Result<(), Error> {
    if width == 0 || height == 0 {
        return Err(error(ErrorKind::EmptyImage));
    }
    if width.max(height) > usize::from(MAX_DIMENSION) {
        return Err(error(ErrorKind::ImageTooBig {
            maximum: MAX_DIMENSION,
        }));
    }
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
