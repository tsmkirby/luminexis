//! Coefficient-domain transforms from libjpeg-turbo 3.2.1 transupp.c.
//! Copyright (C) 1997-2019, Thomas G. Lane, Guido Vollbeding.
//! Copyright (C) 2010-2026, the libjpeg-turbo contributors.
//! See LICENSE.md and README.ijg.

use std::str::FromStr;

use crate::decoder::{read_transcode_source, TranscodeSource};
use crate::{Block, CoefficientImage, CoefficientPlane, ColorSpace, Error, ErrorKind, QuantizationTable, Result};

use super::{
    error, progressive, validate_image, validate_mcu, validate_sequential, write_dct,
    ArithmeticConditioning, Component, EncodeOptions, FrameParameters, Progression,
    RestartInterval, Scan, COMPONENT_INDICES,
};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Transform {
    #[default]
    None,
    FlipHorizontal,
    FlipVertical,
    Transpose,
    Transverse,
    Rotate90,
    Rotate180,
    Rotate270,
    /// Shift by whole iMCUs with wraparound. The crop specifies signed offsets.
    Roll,
    /// Replace a crop-sized region with neutral gray, flattened DC, or reflection.
    Wipe,
}

impl Transform {
    pub(crate) fn transposes(self) -> bool {
        matches!(
            self,
            Self::Transpose | Self::Transverse | Self::Rotate90 | Self::Rotate270
        )
    }

    fn mirrors(self) -> [bool; 2] {
        [
            matches!(
                self,
                Self::FlipHorizontal | Self::Rotate90 | Self::Rotate180 | Self::Transverse
            ),
            matches!(
                self,
                Self::FlipVertical | Self::Rotate270 | Self::Rotate180 | Self::Transverse
            ),
        ]
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum MarkerCopy {
    None,
    #[default]
    Comments,
    All,
    AllExceptIcc,
    Icc,
}

impl MarkerCopy {
    pub(crate) fn selects(self, code: u8) -> bool {
        match self {
            Self::None => false,
            Self::Comments => code == 0xfe,
            Self::All => true,
            Self::AllExceptIcc => code != 0xe2,
            Self::Icc => code == 0xe2,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum CropMode {
    /// Round the origin down and include the entire requested region.
    #[default]
    Cover,
    /// Round the origin down and keep the requested extent. For horizontal
    /// extension, fill with the adjacent edge block's DC coefficient.
    Force,
    /// Reflect the existing blocks when extending the image horizontally.
    Reflect,
}

/// A jpegtran crop in output coordinates. Parse a geometry string such as
/// "24x16+5-3" or set its size, offset, and mode per axis (width, then height).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct CropSpec {
    pub size: [Option<u32>; 2],
    /// Absolute offset from the leading (false) or trailing (true) edge.
    pub offset: [(u32, bool); 2],
    pub mode: [CropMode; 2],
}

impl FromStr for CropSpec {
    type Err = Error;

    fn from_str(mut spec: &str) -> Result<Self> {
        fn number(spec: &mut &str) -> Result<u32> {
            let len = spec.bytes().take_while(u8::is_ascii_digit).count();
            let value = spec[..len]
                .parse()
                .map_err(|_| error(ErrorKind::InvalidCrop))?;
            *spec = &spec[len..];
            Ok(value)
        }

        fn extent(spec: &mut &str) -> Result<(Option<u32>, CropMode)> {
            let value = number(spec)?;
            let mode = match spec.as_bytes().first() {
                Some(b'f' | b'F') => CropMode::Force,
                Some(b'r' | b'R') => CropMode::Reflect,
                _ => return Ok((Some(value), CropMode::Cover)),
            };
            *spec = &spec[1..];
            Ok((Some(value), mode))
        }

        let mut crop = Self::default();
        if spec.as_bytes().first().is_some_and(u8::is_ascii_digit) {
            (crop.size[0], crop.mode[0]) = extent(&mut spec)?;
        }
        if spec.starts_with(['x', 'X']) {
            spec = &spec[1..];
            (crop.size[1], crop.mode[1]) = extent(&mut spec)?;
        }
        for offset in &mut crop.offset {
            if !spec.starts_with(['+', '-']) {
                break;
            }
            let trailing = spec.starts_with('-');
            spec = &spec[1..];
            *offset = (number(&mut spec)?, trailing);
        }
        if spec.is_empty() {
            Ok(crop)
        } else {
            Err(error(ErrorKind::InvalidCrop))
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct TransformOptions<'a> {
    pub operation: Transform,
    pub perfect: bool,
    pub trim: bool,
    pub grayscale: bool,
    pub crop: Option<CropSpec>,
    pub copy_markers: MarkerCopy,
    /// Replacement ICC profile, written after the copied markers.
    pub icc_profile: &'a [u8],
    pub progression: Progression<'a>,
    pub optimize_huffman: bool,
    pub arithmetic: Option<ArithmeticConditioning>,
    pub restart: RestartInterval,
    /// Maximum visible blocks in either the source or the transformed image.
    pub max_blocks: usize,
}

impl Default for TransformOptions<'_> {
    fn default() -> Self {
        Self {
            operation: Transform::None,
            perfect: false,
            trim: false,
            grayscale: false,
            crop: None,
            copy_markers: MarkerCopy::Comments,
            icc_profile: &[],
            progression: Progression::Sequential,
            optimize_huffman: false,
            arithmetic: None,
            restart: RestartInterval::None,
            max_blocks: 4 * 1024 * 1024,
        }
    }
}

#[derive(Debug)]
struct Geometry {
    full: [usize; 2],
    size: [usize; 2],
    mcu: [usize; 2],
    offset: [usize; 2],
    mirror: [bool; 2],
    extend: [bool; 2],
    extension_mode: CropMode,
    transpose: bool,
    trim: bool,
    wipe: [usize; 2],
}

impl Geometry {
    fn new(image: &CoefficientImage, count: usize, options: &TransformOptions<'_>) -> Result<Self> {
        let transpose = options.operation.transposes();
        let full = axes(
            [usize::from(image.width), usize::from(image.height)],
            transpose,
        );
        let sampling = if count == 1 {
            [1, 1]
        } else {
            image.components.iter().fold([1, 1], |[h, v], plane| {
                [
                    h.max(usize::from(plane.horizontal_sampling)),
                    v.max(usize::from(plane.vertical_sampling)),
                ]
            })
        };
        let mcu = axes(sampling, transpose).map(|factor| factor * 8);
        let mirror = options.operation.mirrors();
        if options.perfect && (0..2).any(|axis| mirror[axis] && full[axis] % mcu[axis] != 0) {
            return Err(error(ErrorKind::ImperfectTransform));
        }
        let mut geometry = Self {
            full,
            size: full,
            mcu,
            offset: [0; 2],
            mirror,
            extend: [false; 2],
            extension_mode: CropMode::Cover,
            transpose,
            trim: options.trim,
            wipe: [0; 2],
        };
        let crop = options.crop.unwrap_or_default();
        let roll = options.operation == Transform::Roll;
        let wipe = options.operation == Transform::Wipe;
        if options.crop.is_none() && (roll || wipe) {
            return Ok(geometry);
        }
        if roll && crop.size.iter().any(Option::is_some) {
            return Err(error(ErrorKind::InvalidCrop));
        }
        for axis in 0..2 {
            let (offset, trailing) = crop.offset[axis];
            let offset = offset as usize;
            let full = full[axis];
            let unit = mcu[axis];
            if roll {
                if options.perfect && offset != 0 && full % unit != 0 {
                    return Err(error(ErrorKind::ImperfectTransform));
                }
                if offset >= full {
                    return Err(error(ErrorKind::InvalidCrop));
                }
                let shift = if trailing { full - offset } else { offset };
                geometry.offset[axis] = shift / unit;
                if options.trim && offset != 0 && full >= unit {
                    geometry.size[axis] = full / unit * unit;
                }
                continue;
            }
            let size = match crop.size[axis] {
                Some(size) => size as usize,
                None => full
                    .checked_sub(offset)
                    .ok_or_else(|| error(ErrorKind::InvalidCrop))?,
            };
            let extending = size > full;
            if size == 0
                || offset > full.abs_diff(size)
                || extending && options.operation != Transform::None
            {
                return Err(error(ErrorKind::InvalidCrop));
            }
            if options.perfect && extending && full % unit != 0 {
                return Err(error(ErrorKind::ImperfectTransform));
            }
            let offset = if trailing {
                full.abs_diff(size) - offset
            } else {
                offset
            };
            let start = offset / unit;
            geometry.offset[axis] = start;
            if wipe {
                geometry.wipe[axis] = (size + offset % unit).div_ceil(unit);
                continue;
            }
            let mut size = if extending || crop.mode[axis] == CropMode::Force {
                size
            } else {
                size + offset % unit
            };
            let units = size / unit;
            if options.trim && mirror[axis] && units > 0 && start + units == full / unit {
                size = units * unit;
            }
            geometry.size[axis] = size;
            geometry.extend[axis] = extending;
        }
        geometry.extension_mode = crop.mode[0];
        Ok(geometry)
    }
}

fn rolled_block(destination: usize, shift: usize, complete: usize) -> usize {
    if destination < complete {
        (destination + complete - shift) % complete
    } else {
        destination
    }
}

fn wipe_component(blocks: &[Block], stride: usize, geometry: &Geometry, component: &mut Component) {
    let left = geometry.offset[0] * component.h;
    let right = left + geometry.wipe[0] * component.h;
    let top = geometry.offset[1] * component.v;
    let bottom = top + geometry.wipe[1] * component.v;
    let reflect = geometry.extension_mode == CropMode::Reflect
        && top == 0 && bottom >= component.height && (left == 0 || right >= component.width);
    for (y, source_row) in blocks.chunks_exact(stride).take(component.height).enumerate() {
        let row = &source_row[..component.width];
        if !(top..bottom).contains(&y) {
            component.blocks.extend_from_slice(row);
            continue;
        }
        let mut fill = [0; 64];
        if geometry.extension_mode == CropMode::Force {
            let before = left.checked_sub(1).and_then(|index| row.get(index));
            fill[0] = match (before, row.get(right)) {
                (Some(a), Some(b)) => ((i32::from(a[0]) + i32::from(b[0])) >> 1) as i16,
                (Some(block), None) | (None, Some(block)) => block[0],
                _ => 0,
            };
        }
        for (x, &block) in row.iter().enumerate() {
            let block = if !(left..right).contains(&x) {
                block
            } else if reflect && left != 0 {
                let distance = x - left;
                let flip = (distance / left).is_multiple_of(2);
                let index = distance % left;
                transform_block(&row[if flip { left - 1 - index } else { index }], false, flip, false)
            } else if reflect && right < row.len() {
                let count = row.len() - right;
                let distance = right - 1 - x;
                let flip = (distance / count).is_multiple_of(2);
                let index = distance % count;
                transform_block(&row[if flip { right + index } else { row.len() - 1 - index }], false, flip, false)
            } else {
                fill
            };
            component.blocks.push(block);
        }
    }
}

fn axes<T>([x, y]: [T; 2], transpose: bool) -> [T; 2] {
    if transpose {
        [y, x]
    } else {
        [x, y]
    }
}

fn source_color(image: &CoefficientImage) -> ColorSpace {
    match image.components.as_slice() {
        [_] => ColorSpace::Gray,
        [_, _, _] if image.saw_jfif => ColorSpace::YCbCr,
        [_, _, _] if image.adobe_transform == Some(0) => ColorSpace::Rgb,
        [r, g, b] if image.adobe_transform.is_none() && [r.id, g.id, b.id] == *b"RGB" => {
            ColorSpace::Rgb
        }
        [_, _, _] => ColorSpace::YCbCr,
        [_, _, _, _] if image.adobe_transform.unwrap_or(0) == 0 => ColorSpace::Cmyk,
        [_, _, _, _] => ColorSpace::Ycck,
        _ => ColorSpace::Unknown,
    }
}

struct Placement {
    origin: [usize; 2],
    size: [usize; 2],
}

impl Placement {
    fn new(
        geometry: &Geometry, canvas: &CoefficientImage, insert: &CoefficientImage,
        count: usize, offset: [(u32, bool); 2],
    ) -> Result<Self> {
        let extents = [usize::from(insert.width), usize::from(insert.height)];
        let mut placement = Self { origin: [0; 2], size: [0; 2] };
        for axis in 0..2 {
            let (distance, trailing) = offset[axis];
            let free = geometry.full[axis].checked_sub(extents[axis])
                .and_then(|space| space.checked_sub(distance as usize))
                .ok_or_else(|| error(ErrorKind::InvalidCrop))?;
            let start = if trailing { free } else { distance as usize };
            let end = start + extents[axis];
            let unit = geometry.mcu[axis];
            placement.origin[axis] = start.div_ceil(unit);
            let end = if end == geometry.full[axis] { end.div_ceil(unit) } else { end / unit };
            placement.size[axis] = end.saturating_sub(placement.origin[axis]);
        }
        if !placement.size.contains(&0) {
            let canvas_max = max_sampling(canvas);
            let insert_max = max_sampling(insert);
            for (index, (a, b)) in canvas.components.iter().zip(&insert.components).take(count).enumerate() {
                let canvas = [a.horizontal_sampling, a.vertical_sampling];
                let insert = [b.horizontal_sampling, b.vertical_sampling];
                for axis in 0..2 {
                    if u16::from(canvas[axis]) * u16::from(insert_max[axis])
                        != u16::from(insert[axis]) * u16::from(canvas_max[axis])
                    {
                        return Err(error(ErrorKind::MismatchedDropSampling {
                            component: index as u8, vertical: axis == 1,
                            canvas: [canvas[axis], canvas_max[axis]],
                            insert: [insert[axis], insert_max[axis]],
                        }));
                    }
                }
            }
        }
        Ok(placement)
    }
}

fn max_sampling(image: &CoefficientImage) -> [u8; 2] {
    image.components.iter().fold([1, 1], |[h, v], plane| {
        [h.max(plane.horizontal_sampling), v.max(plane.vertical_sampling)]
    })
}

fn adjust_drop_coefficient(coefficient: i16, from: u16, to: u16, trim: bool) -> i16 {
    if from == to || trim && to == 0 {
        return coefficient;
    }
    let product = coefficient.wrapping_mul(from as i16);
    if trim {
        let negative = product < 0;
        let divisor = to as i16;
        let rounded = if negative { product.wrapping_neg() } else { product }
            .wrapping_add(divisor >> 1);
        let quotient = if rounded >= divisor { (i32::from(rounded) / i32::from(divisor)) as i16 } else { 0 };
        if negative { quotient.wrapping_neg() } else { quotient }
    } else if to == 0 {
        product
    } else {
        (i32::from(product) / i32::from(to)) as i16
    }
}

fn common_quantizer(a: u16, b: u16) -> u16 {
    let (mut a, mut b) = (i32::from(a as i16), i32::from(b as i16));
    if a != 0 {
        while b != 0 {
            (a, b) = (b, a % b);
        }
        a as u16
    } else {
        b as u16
    }
}

fn insert_component(
    component: &mut Component,
    placement: &Placement,
    base_quant: &QuantizationTable,
    quant: &mut QuantizationTable,
    insert: Option<(&CoefficientPlane, &QuantizationTable)>,
    trim: bool,
) {
    if let Some((_, insert_quant)) = insert {
        if !trim && base_quant != insert_quant {
            for (index, entry) in quant.iter_mut().enumerate() {
                if base_quant[index] != insert_quant[index] {
                    *entry = common_quantizer(base_quant[index], insert_quant[index]);
                }
            }
            for block in &mut component.blocks {
                for (index, value) in block.iter_mut().enumerate() {
                    *value = adjust_drop_coefficient(*value, base_quant[index], quant[index], false);
                }
            }
        }
    }
    let left = placement.origin[0] * component.h;
    let top = placement.origin[1] * component.v;
    let width = (placement.size[0] * component.h).min(component.width - left);
    let height = (placement.size[1] * component.v).min(component.height - top);
    for y in 0..height {
        let start = (y + top) * component.width + left;
        let row = &mut component.blocks[start..start + width];
        if let Some((insert, insert_quant)) = insert {
            if y >= insert.blocks_high {
                break;
            }
            let start = y * insert.blocks_wide;
            let end = start + width.min(insert.blocks_wide);
            for (dest, input) in row.iter_mut().zip(&insert.blocks[start..end]) {
                *dest = *input;
                if base_quant != insert_quant {
                    for (index, value) in dest.iter_mut().enumerate() {
                        *value = adjust_drop_coefficient(*value, insert_quant[index], quant[index], trim);
                    }
                }
            }
        } else {
            row.fill([0; 64]);
        }
    }
}

struct TransformPlan {
    geometry: Geometry,
    count: usize,
    output_color: ColorSpace,
}

fn plan_transform(image: &CoefficientImage, options: &TransformOptions<'_>) -> Result<TransformPlan> {
    let color = source_color(image);
    let first = &image.components[0];
    let output_color = if options.grayscale {
        if !matches!(color, ColorSpace::Gray | ColorSpace::YCbCr)
            || image.components.iter().any(|p| {
                p.horizontal_sampling > first.horizontal_sampling
                    || p.vertical_sampling > first.vertical_sampling
            })
        {
            return Err(error(ErrorKind::UnsupportedColorConversion));
        }
        ColorSpace::Gray
    } else {
        color
    };
    let count = if output_color == ColorSpace::Gray {
        1
    } else {
        image.components.len()
    };
    let geometry = Geometry::new(image, count, options)?;
    Ok(TransformPlan { geometry, count, output_color })
}

fn transpose_quantization(quantization: &mut [Option<QuantizationTable>; 4]) {
    for table in quantization.iter_mut().flatten() {
        for y in 0..8 {
            for x in 0..y {
                table.swap(y * 8 + x, x * 8 + y);
            }
        }
    }
}

/// A transupp workspace request made from the JPEG header, before reading coefficients.
pub struct TransformWorkspace<'data, 'options> {
    jpeg: &'data [u8],
    options: TransformOptions<'options>,
    plan: TransformPlan,
    source_size: [u16; 2],
}

impl<'data, 'options> TransformWorkspace<'data, 'options> {
    pub fn request(jpeg: &'data [u8], options: TransformOptions<'options>) -> Result<Self> {
        let header = crate::decoder::read_header(jpeg)?;
        let image = &header.image;
        if image.lossless {
            return Err(error(ErrorKind::UnsupportedProcess));
        }
        let plan = plan_transform(image, &options)?;
        let [width, height] = plan.geometry.size;
        validate_image(width, height, &EncodeOptions::default())?;
        Ok(Self { jpeg, options, plan, source_size: [image.width, image.height] })
    }

    pub fn output_dimensions(&self) -> [u16; 2] {
        self.plan.geometry.size.map(|size| size as u16)
    }

    pub fn imcu_dimensions(&self) -> [usize; 2] {
        self.plan.geometry.mcu
    }

    pub fn imcu_offset(&self) -> [usize; 2] {
        self.plan.geometry.offset
    }

    pub fn source_dimensions(&self) -> [u16; 2] {
        self.source_size
    }

    /// Reads coefficients with the workspace's limits and optional edge padding.
    pub fn read_coefficients(self) -> Result<TransformCoefficients<'data, 'options>> {
        let source = read_transcode_source(self.jpeg, self.options.max_blocks, self.options.crop.is_some())?;
        Ok(TransformCoefficients { workspace: self, source })
    }
}

/// Coefficients obtained after accepting a transupp workspace request.
pub struct TransformCoefficients<'data, 'options> {
    workspace: TransformWorkspace<'data, 'options>,
    source: TranscodeSource<'data>,
}

impl<'data, 'options> TransformCoefficients<'data, 'options> {
    pub fn coefficients(&self) -> &CoefficientImage {
        &self.source.image
    }

    /// Computes the destination dimensions, sampling factors and quantizers.
    pub fn adjust_parameters(self) -> Result<AdjustedTransform<'data, 'options>> {
        validate_quantization_slots(&self.source)?;
        let TransformPlan { geometry, output_color, count } = &self.workspace.plan;
        let [width, height] = self.workspace.output_dimensions();
        let mut quantization = self.source.quantization;
        if geometry.transpose {
            transpose_quantization(&mut quantization);
        }
        let components = self.source.image.components.iter().zip(&self.source.quantization_ids)
            .take(*count).map(|(plane, &slot)| super::coefficients::CriticalComponent {
                id: if self.workspace.options.grayscale { 1 } else { plane.id },
                sampling: if *count == 1 { [1, 1] } else {
                    axes([plane.horizontal_sampling, plane.vertical_sampling], geometry.transpose)
                },
                quantization_slot: slot as u8,
            }).collect();
        let parameters = super::coefficients::CriticalParameters {
            width, height, precision: self.source.image.precision, color: *output_color,
            components, quantization, jfif: self.source.jfif,
        };
        Ok(AdjustedTransform { coefficients: self, parameters })
    }
}

/// A transform whose destination parameters have been adjusted.
pub struct AdjustedTransform<'data, 'options> {
    coefficients: TransformCoefficients<'data, 'options>,
    parameters: super::coefficients::CriticalParameters,
}

impl<'data, 'options> AdjustedTransform<'data, 'options> {
    pub fn parameters(&self) -> &super::coefficients::CriticalParameters {
        &self.parameters
    }

    /// Applies the marker copy policy, automatic-header suppression and EXIF update.
    pub fn copy_markers(self) -> TransformWithMarkers<'data, 'options> {
        let workspace = &self.coefficients.workspace;
        let source = &self.coefficients.source;
        let markers = prepare_markers(
            source,
            &workspace.options,
            workspace.plan.output_color,
            workspace.output_dimensions(),
            None,
        );
        TransformWithMarkers { adjusted: self, markers }
    }
}

/// An adjusted transform with its marker copying decisions applied.
pub struct TransformWithMarkers<'data, 'options> {
    adjusted: AdjustedTransform<'data, 'options>,
    markers: CopiedMarkers<'data>,
}

impl TransformWithMarkers<'_, '_> {
    /// The copied APP and COM markers in output order.
    pub fn markers(&self) -> impl Iterator<Item = crate::Marker<'_>> {
        self.markers.iter()
    }

    /// Executes the coefficient rearrangement and writes the configured JPEG.
    pub fn execute(self) -> Result<Vec<u8>> {
        let TransformCoefficients { workspace, mut source } = self.adjusted.coefficients;
        transcode_planned(
            &mut source, &workspace.options, None, None, workspace.plan, Some(self.markers),
        )
    }
}

/// Transcode a DCT JPEG by rearranging its existing quantized coefficients.
/// The crop is applied in destination coordinates. Output defaults to
/// sequential Huffman with jpegtran's default comment copying policy.
pub fn transform(data: &[u8], options: &TransformOptions<'_>) -> Result<Vec<u8>> {
    transcode(data, options, None)
}

/// Insert an entire DCT JPEG at the requested signed offsets, rounded inward
/// to the canvas iMCU grid. With `trim`, requantize to the canvas tables.
/// Otherwise use common quantizers as in jpegtran's `-drop` operation.
pub fn drop_jpeg(
    canvas: &[u8], insert: &[u8], offset: [(u32, bool); 2], options: &TransformOptions<'_>,
) -> Result<Vec<u8>> {
    if options.operation != Transform::None || options.crop.is_some() {
        return Err(error(ErrorKind::InvalidCrop));
    }
    let insert = read_transcode_source(insert, options.max_blocks, false)?;
    transcode(canvas, options, Some((&insert, offset)))
}

fn transcode(
    data: &[u8], options: &TransformOptions<'_>,
    insert: Option<(&TranscodeSource<'_>, [(u32, bool); 2])>,
) -> Result<Vec<u8>> {
    let mut source = read_transcode_source(data, options.max_blocks, options.crop.is_some())?;
    transcode_source(&mut source, options, insert, None)
}

pub(crate) struct FilterRow<'a> {
    pub component: usize,
    pub row: usize,
    pub width: usize,
    pub height: usize,
    pub blocks: &'a mut [Block],
}

pub(crate) type TranscodeFilter<'a> = dyn FnMut(FilterRow<'_>) -> Result<()> + 'a;

pub(crate) struct TranscodeOutput<'a> {
    pub filter: Option<&'a mut TranscodeFilter<'a>>,
    pub no_output: bool,
    pub multiple: bool,
    pub exif: Option<&'a mut [u8]>,
}

pub(crate) fn transcode_source(
    source: &mut TranscodeSource<'_>,
    options: &TransformOptions<'_>,
    insert: Option<(&TranscodeSource<'_>, [(u32, bool); 2])>,
    output: Option<TranscodeOutput<'_>>,
) -> Result<Vec<u8>> {
    let plan = plan_transform(&source.image, options)?;
    transcode_planned(source, options, insert, output, plan, None)
}

struct CopiedMarkers<'a> {
    items: Vec<crate::Marker<'a>>,
    exif: Vec<u8>,
    jfif: Option<super::JfifHeader>,
    adobe: bool,
}

impl CopiedMarkers<'_> {
    fn iter(&self) -> impl Iterator<Item = crate::Marker<'_>> {
        self.items.iter().copied().enumerate().map(|(index, mut marker)| {
            if index == 0 && !self.exif.is_empty() {
                marker.payload = &self.exif;
            }
            marker
        })
    }
}

fn prepare_markers<'a>(
    source: &TranscodeSource<'a>,
    options: &TransformOptions<'_>,
    output_color: ColorSpace,
    dimensions: [u16; 2],
    external_exif: Option<Option<&'a mut [u8]>>,
) -> CopiedMarkers<'a> {
    let image = &source.image;
    let adobe = matches!(
        output_color,
        ColorSpace::Rgb | ColorSpace::Cmyk | ColorSpace::Ycck
    );
    let mut jfif = matches!(output_color, ColorSpace::Gray | ColorSpace::YCbCr);
    let mut markers: Vec<_> = source
        .markers
        .iter()
        .copied()
        .filter(|marker| {
            options.copy_markers.selects(marker.code)
                && (options.icc_profile.is_empty() || marker.code != 0xe2)
        })
        .collect();
    let mut exif = Vec::new();
    if let Some(state) = external_exif {
        if let Some(state) = state {
            jfif = false;
            if dimensions != [image.width, image.height] {
                adjust_exif(&mut state[6..], dimensions);
            }
            if let Some(marker) = markers.first_mut().filter(|m| is_exif(m)) {
                marker.payload = state;
            }
        }
    } else if let Some(marker) = markers.first().filter(|m| is_exif(m)) {
        jfif = false;
        if dimensions != [image.width, image.height] {
            exif.extend_from_slice(marker.payload);
            adjust_exif(&mut exif[6..], dimensions);
        }
    }
    markers.retain(|marker| {
        !(jfif && marker.code == 0xe0 && marker.payload.starts_with(b"JFIF\0")
            || adobe && marker.code == 0xee && marker.payload.starts_with(b"Adobe"))
    });
    CopiedMarkers { items: markers, exif, jfif: jfif.then_some(source.jfif), adobe }
}

fn transcode_planned(
    source: &mut TranscodeSource<'_>,
    options: &TransformOptions<'_>,
    insert: Option<(&TranscodeSource<'_>, [(u32, bool); 2])>,
    mut output: Option<TranscodeOutput<'_>>,
    TransformPlan { geometry, count, output_color }: TransformPlan,
    markers: Option<CopiedMarkers<'_>>,
) -> Result<Vec<u8>> {
    let image = &source.image;
    let mut quantization = source.quantization;
    let insert = if let Some((insert, offset)) = insert {
        let placement = Placement::new(&geometry, image, &insert.image, count, offset)?;
        (!placement.size.contains(&0)).then_some((insert, placement))
    } else {
        None
    };
    let [width, height] = geometry.size;
    let encode = EncodeOptions {
        icc_profile: options.icc_profile,
        ..EncodeOptions::default()
    };
    validate_image(width, height, &encode)?;
    if let Some(conditioning) = options.arithmetic {
        conditioning.validate()?;
    }

    validate_quantization_slots(source)?;

    let copied = markers.unwrap_or_else(|| prepare_markers(
        source, options, output_color, [width as u16, height as u16],
        output.as_mut().map(|output| output.exif.take()),
    ));
    let markers: Vec<_> = copied.iter().collect();
    let encode = EncodeOptions {
        jfif: Some(copied.jfif),
        adobe: Some(copied.adobe),
        markers: &markers,
        progression: options.progression,
        optimize_huffman: options.optimize_huffman,
        arithmetic: options.arithmetic,
        restart: options.restart,
        ..encode
    };

    let mut remaining = options.max_blocks;
    let mut components = Vec::with_capacity(count);
    for (ci, plane) in image.components.iter().take(count).enumerate() {
        let [h, v] = if count == 1 {
            [1, 1]
        } else {
            axes(
                [
                    usize::from(plane.horizontal_sampling),
                    usize::from(plane.vertical_sampling),
                ],
                geometry.transpose,
            )
        };
        let width = (width * h).div_ceil(geometry.mcu[0]);
        let height = (height * v).div_ceil(geometry.mcu[1]);
        remaining = remaining
            .checked_sub(width * height)
            .ok_or_else(|| error(ErrorKind::ResourceLimit))?;
        let mut component = Component {
            id: if options.grayscale { 1 } else { plane.id },
            h,
            v,
            quant: source.quantization_ids[ci],
            huffman: [usize::from(
                matches!(output_color, ColorSpace::YCbCr | ColorSpace::Ycck) && matches!(ci, 1 | 2),
            ); 2],
            width,
            height,
            blocks: Vec::with_capacity(width * height),
        };
        if options.operation == Transform::Wipe {
            wipe_component(&plane.blocks, plane.blocks_wide, &geometry, &mut component);
        } else if options.operation == Transform::Roll {
            let shifts = [geometry.offset[0] * h, geometry.offset[1] * v];
            let complete = [geometry.full[0] / geometry.mcu[0] * h, geometry.full[1] / geometry.mcu[1] * v];
            for y in 0..height {
                for x in 0..width {
                    let sx = rolled_block(x, shifts[0], complete[0]);
                    let sy = rolled_block(y, shifts[1], complete[1]);
                    component.blocks.push(plane.blocks[sy * plane.blocks_wide + sx]);
                }
            }
        } else if geometry.extend.contains(&true) {
            extend(source, ci, &geometry, &mut component)?;
        } else {
            let mirror_end = [
                geometry.full[0] / geometry.mcu[0] * h,
                geometry.full[1] / geometry.mcu[1] * v,
            ];
            let [x_start, y_start] = [geometry.offset[0] * h, geometry.offset[1] * v];
            for y in y_start..y_start + height {
                for x in x_start..x_start + width {
                    let flip_x = geometry.mirror[0] && x < mirror_end[0];
                    let flip_y = geometry.mirror[1] && y < mirror_end[1];
                    let x = if flip_x { mirror_end[0] - x - 1 } else { x };
                    let y = if flip_y { mirror_end[1] - y - 1 } else { y };
                    let [sx, sy] = axes([x, y], geometry.transpose);
                    let block = &plane.blocks[sy * plane.blocks_wide + sx];
                    component.blocks.push(transform_block(
                        block,
                        geometry.transpose,
                        flip_x,
                        flip_y,
                    ));
                }
            }
        }
        if let Some((insert, placement)) = &insert {
            let dest_quant = quantization[component.quant].as_mut().expect("validated quantizer");
            let overlay = insert.image.components.get(ci).map(|plane| {
                let quant = plane.quantization.as_ref().ok_or_else(|| {
                    error(ErrorKind::MissingQuantizationTable { index: insert.quantization_ids[ci] as u8 })
                })?;
                Ok((plane, quant))
            }).transpose()?;
            if let Some(base_quant) = &plane.quantization {
                insert_component(&mut component, placement, base_quant, dest_quant, overlay, options.trim);
            } else if overlay.is_some() {
                return Err(error(ErrorKind::MissingQuantizationTable { index: component.quant as u8 }));
            } else {
                let base_quant = *dest_quant;
                insert_component(&mut component, placement, &base_quant, dest_quant, None, options.trim);
            }
        }
        components.push(component);
    }
    if geometry.transpose {
        transpose_quantization(&mut quantization);
    }

    if let Some(output) = &mut output {
        if let Some(filter) = &mut output.filter {
            let aliases_source = match options.operation {
                Transform::None => geometry.offset == [0; 2] && !geometry.extend.contains(&true),
                Transform::FlipHorizontal => !output.multiple && geometry.offset[1] == 0,
                _ => false,
            };
            for (index, component) in components.iter_mut().enumerate() {
                let width = component.width;
                let height = component.height;
                for (row, blocks) in component.blocks.chunks_exact_mut(width).enumerate() {
                    filter(FilterRow {
                        component: index,
                        row,
                        width,
                        height,
                        blocks,
                    })?;
                }
                let plane = &mut source.image.components[index];
                let mut dummy = vec![[0; 64]; width];
                let h = component.h;
                let v = component.v;
                let [x_start, y_start] = [geometry.offset[0] * h, geometry.offset[1] * v];
                for row in height..height.next_multiple_of(v) {
                    for (x, block) in dummy.iter_mut().enumerate() {
                        let ([sx, sy], [flip_x, flip_y]) = if geometry.extend.contains(&true) {
                            let sx = if geometry.extend[0] {
                                x.checked_sub(x_start)
                            } else {
                                Some(x + x_start)
                            };
                            let sy = if geometry.extend[1] {
                                row.checked_sub(y_start)
                            } else {
                                Some(row + y_start)
                            };
                            let (Some(sx), Some(sy)) = (sx, sy) else {
                                *block = [0; 64];
                                continue;
                            };
                            ([sx, sy], [false, false])
                        } else {
                            let (x, y) = (x + x_start, row + y_start);
                            let mirror_x = geometry.full[0] / geometry.mcu[0] * h;
                            let mirror_y = geometry.full[1] / geometry.mcu[1] * v;
                            let flip_x = geometry.mirror[0] && x < mirror_x;
                            let flip_y = geometry.mirror[1] && y < mirror_y;
                            let x = if flip_x { mirror_x - x - 1 } else { x };
                            let y = if flip_y { mirror_y - y - 1 } else { y };
                            (axes([x, y], geometry.transpose), [flip_x, flip_y])
                        };
                        let original = if sy < plane.blocks_high && sx < plane.blocks_wide {
                            plane.blocks[sy * plane.blocks_wide + sx]
                        } else {
                            source.padding.get(&(index, sx, sy)).copied().unwrap_or([0; 64])
                        };
                        *block = transform_block(&original, geometry.transpose, flip_x, flip_y);
                    }
                    filter(FilterRow {
                        component: index,
                        row,
                        width,
                        height,
                        blocks: &mut dummy,
                    })?;
                    if aliases_source {
                        for (x, &block) in dummy.iter().enumerate() {
                            if row < plane.blocks_high && x < plane.blocks_wide {
                                plane.blocks[row * plane.blocks_wide + x] = block;
                            } else {
                                source.padding.insert((index, x, row), block);
                            }
                        }
                    }
                }
                if aliases_source && output.multiple {
                    for (dest, edited) in plane.blocks.chunks_exact_mut(plane.blocks_wide)
                        .zip(component.blocks.chunks_exact(width))
                    {
                        dest[..width].copy_from_slice(edited);
                    }
                }
            }
        }
        if output.no_output {
            return Ok(Vec::new());
        }
    }

    write_transcoded(
        &components,
        &quantization,
        FrameParameters {
            dimensions: [width as u16, height as u16],
            precision: source.image.precision,
            color: output_color,
        },
        &encode,
    )
}

pub(super) fn write_transcoded(
    components: &[Component],
    quantization: &[Option<QuantizationTable>; 4],
    frame: FrameParameters,
    encode: &EncodeOptions<'_>,
) -> Result<Vec<u8>> {
    let count = components.len();
    let all = Scan {
        components: &COMPONENT_INDICES[..count],
        start: 0,
        end: 63,
        high: 0,
        low: 0,
    };
    let default_script;
    let script = match encode.progression {
        Progression::Sequential => std::slice::from_ref(&all),
        Progression::DefaultScript => {
            default_script = progressive::script(frame.color, count);
            &default_script
        }
        Progression::Custom(script) => script,
    };
    if script
        .first()
        .is_some_and(|scan| scan.start != 0 || scan.end != 63)
    {
        progressive::validate(script, count, frame.precision)?;
    } else {
        validate_sequential(script, count)?;
    }
    for scan in script {
        validate_mcu(components, scan.components)?;
    }
    write_dct(
        components, quantization, frame, script, encode, &mut super::SentTables::default(), &super::HuffmanTables::default(),
        None,
    )
}

pub(super) fn validate_quantization_slots(source: &TranscodeSource<'_>) -> Result<()> {
    for (plane, &id) in source.image.components.iter().zip(&source.quantization_ids) {
        let slot = source
            .quantization
            .get(id)
            .copied()
            .flatten()
            .ok_or_else(|| error(ErrorKind::MissingQuantizationTable { index: id as u8 }))?;
        if plane.quantization.is_some_and(|latched| latched != slot) {
            return Err(error(ErrorKind::MismatchedQuantizationTable {
                index: id as u8,
            }));
        }
    }
    Ok(())
}

fn transform_block(block: &Block, transpose: bool, flip_x: bool, flip_y: bool) -> Block {
    if !transpose && !flip_x && !flip_y {
        return *block;
    }
    let mut output = [0; 64];
    for (index, value) in output.iter_mut().enumerate() {
        let [x, y] = [index % 8, index / 8];
        let [sx, sy] = axes([x, y], transpose);
        let coefficient = block[sy * 8 + sx];
        *value = if (flip_x && x % 2 != 0) ^ (flip_y && y % 2 != 0) {
            coefficient.wrapping_neg()
        } else {
            coefficient
        };
    }
    output
}

fn extend(
    source: &TranscodeSource<'_>,
    ci: usize,
    geometry: &Geometry,
    component: &mut Component,
) -> Result<()> {
    let plane = &source.image.components[ci];
    let count = |axis: usize| {
        if geometry.trim {
            geometry.full[axis] / geometry.mcu[axis]
        } else {
            geometry.full[axis].div_ceil(geometry.mcu[axis])
        }
    };
    let [cols, rows] = [count(0) * component.h, count(1) * component.v];
    let [x_start, y_start] = [
        geometry.offset[0] * component.h,
        geometry.offset[1] * component.v,
    ];
    let mode = if geometry.extend[0] {
        geometry.extension_mode
    } else {
        CropMode::Cover
    };
    if cols == 0 && mode != CropMode::Cover {
        return Err(error(ErrorKind::InvalidCrop));
    }
    let block_at = |x, y| {
        if x < plane.blocks_wide && y < plane.blocks_high {
            plane.blocks[y * plane.blocks_wide + x]
        } else {
            source.padding.get(&(ci, x, y)).copied().unwrap_or([0; 64])
        }
    };
    for y in 0..component.height {
        let source_y = if geometry.extend[1] {
            y.checked_sub(y_start).filter(|&y| y < rows)
        } else {
            Some(y + y_start)
        };
        for x in 0..component.width {
            let block = if let Some(sy) = source_y {
                if !geometry.extend[0] {
                    block_at(x + x_start, sy)
                } else if x >= x_start && x - x_start < cols {
                    block_at(x - x_start, sy)
                } else {
                    match mode {
                        CropMode::Cover => [0; 64],
                        CropMode::Force => {
                            let mut block = [0; 64];
                            block[0] = block_at(if x < x_start { 0 } else { cols - 1 }, sy)[0];
                            block
                        }
                        CropMode::Reflect => {
                            let phase = (x as isize - x_start as isize)
                                .rem_euclid((2 * cols) as isize)
                                as usize;
                            let flip = phase >= cols;
                            let sx = if flip { 2 * cols - phase - 1 } else { phase };
                            transform_block(&block_at(sx, sy), false, flip, false)
                        }
                    }
                }
            } else {
                [0; 64]
            };
            component.blocks.push(block);
        }
    }
    Ok(())
}

pub(crate) fn is_exif(marker: &crate::Marker<'_>) -> bool {
    marker.code == 0xe1 && marker.payload.starts_with(b"Exif\0\0")
}

fn adjust_exif(data: &mut [u8], dimensions: [u16; 2]) {
    if data.len() < 12 {
        return;
    }
    let big = match &data[..4] {
        b"MM\0\x2a" => true,
        b"II\x2a\0" => false,
        _ => return,
    };
    let read16 = |bytes: [u8; 2]| {
        if big {
            u16::from_be_bytes(bytes)
        } else {
            u16::from_le_bytes(bytes)
        }
    };
    let offset = |bytes: [u8; 4]| {
        let value = if big {
            u32::from_be_bytes(bytes)
        } else {
            u32::from_le_bytes(bytes)
        };
        u16::try_from(value).ok().map(usize::from)
    };
    let Some(first) = offset(data[4..8].try_into().unwrap()) else {
        return;
    };
    let Some(directory) = data.get(first..) else {
        return;
    };
    let Some(count) = directory.first_chunk::<2>() else {
        return;
    };
    let Some(exif) = directory[2..]
        .as_chunks::<12>()
        .0
        .iter()
        .take(usize::from(read16(*count)))
        .find(|tag| read16([tag[0], tag[1]]) == 0x8769)
        .and_then(|tag| offset(tag[8..12].try_into().unwrap()))
    else {
        return;
    };
    let Some(directory) = data.get_mut(exif..) else {
        return;
    };
    let Some(count) = directory.first_chunk::<2>().copied().map(read16) else {
        return;
    };
    if count < 2 {
        return;
    }
    for tag in directory[2..]
        .as_chunks_mut::<12>()
        .0
        .iter_mut()
        .take(usize::from(count))
    {
        let value = match read16([tag[0], tag[1]]) {
            0xa002 => dimensions[0],
            0xa003 => dimensions[1],
            _ => continue,
        };
        let value = u32::from(value);
        if big {
            tag[2..8].copy_from_slice(&[0, 4, 0, 0, 0, 1]);
            tag[8..12].copy_from_slice(&value.to_be_bytes());
        } else {
            tag[2..8].copy_from_slice(&[4, 0, 1, 0, 0, 0]);
            tag[8..12].copy_from_slice(&value.to_le_bytes());
        }
    }
}
