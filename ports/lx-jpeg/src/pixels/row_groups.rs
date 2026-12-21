// The main buffer controller in libjpeg-turbo 3.2.1 jdmainct.c retains
// context across iMCU rows and postpones the last group until the next is ready.
// See LICENSE.md and README.ijg.

use std::mem::MaybeUninit;

use super::{error, Conversion, Geometry};
use crate::{
    CoefficientImage, CoefficientPlane, ColorSpace, DctMethod, DecodeOptions, ErrorKind,
    PixelImage, Result,
};

pub(super) fn render(
    image: &CoefficientImage,
    options: DecodeOptions,
) -> Result<Option<PixelImage>> {
    if image.components.iter().any(|c| c.quantization.is_none()) {
        return Ok(None);
    }
    let Some(mut controller) = Controller::new(image, options)? else {
        return Ok(None);
    };
    for index in 0..controller.groups {
        controller.push(image, index, index);
    }
    Ok(Some(controller.finish(image)))
}

pub(crate) struct Controller {
    width: usize,
    height: usize,
    vertical: usize,
    context: bool,
    groups: usize,
    next_group: usize,
    conversion: Conversion,
    current: Group,
    previous: Group,
    scratch: [Vec<u8>; 2],
    samples: Vec<u16>,
    count: usize,
}

impl Controller {
    pub(crate) fn new(image: &CoefficientImage, options: DecodeOptions) -> Result<Option<Self>> {
        if image.precision != 8
            || options.output_precision.is_some_and(|bits| bits != 8)
            || options.dct_method != DctMethod::Islow
            || options.desired_colors.is_some()
            || !options.match_x86_idct
            || !matches!(
                options.color_space,
                ColorSpace::Default | ColorSpace::Rgb | ColorSpace::Bgr
            )
            || crate::color::encoded_color(image) != ColorSpace::YCbCr
            || !std::arch::is_x86_feature_detected!("avx2")
        {
            return Ok(None);
        }
        let geometry = Geometry::new(image, options)?;
        let [y, cb, cr] = image.components.as_slice() else {
            return Ok(None);
        };
        if geometry.size != 8
            || y.horizontal_sampling != 2
            || !matches!(y.vertical_sampling, 1 | 2)
            || [cb, cr].iter().any(|c| {
                c.horizontal_sampling != 1
                    || c.vertical_sampling != 1
                    || geometry.component_scale(c).0 != 8
            })
        {
            return Ok(None);
        }

        let width = usize::from(image.width);
        let height = usize::from(image.height);
        let count = width
            .checked_mul(height)
            .and_then(|n| n.checked_mul(3))
            .filter(|&n| n <= options.max_samples)
            .ok_or_else(|| error(ErrorKind::ResourceLimit))?;
        let vertical = usize::from(y.vertical_sampling);
        let context = options.fancy_upsampling && width.div_ceil(2) > 2;
        let conversion = Conversion::new(image, options, 8)?;

        #[cfg(feature = "stage-profile")]
        let _allocation = crate::profile::Timer::start(crate::profile::Stage::PixelAllocation);
        let mut samples = Vec::new();
        samples
            .try_reserve_exact(count)
            .map_err(|_| error(ErrorKind::ResourceLimit))?;
        let current = Group::new([y, cb, cr])?;
        let previous = Group::new([y, cb, cr])?;
        let scratch = if context {
            [zeroed_bytes(width)?, zeroed_bytes(width)?]
        } else {
            [Vec::new(), Vec::new()]
        };
        let groups = height.div_ceil(8 * vertical);
        Ok(Some(Self {
            width,
            height,
            vertical,
            context,
            groups,
            next_group: 0,
            conversion,
            current,
            previous,
            scratch,
            samples,
            count,
        }))
    }

    pub(crate) fn push(&mut self, image: &CoefficientImage, index: usize, coefficient_row: usize) {
        assert_eq!(index, self.next_group);
        let [y, cb, cr] = image.components.as_slice() else {
            unreachable!()
        };
        let mut renderer = Rows {
            width: self.width,
            vertical: self.vertical,
            context: self.context,
            conversion: &self.conversion,
            scratch: &mut self.scratch,
            output: &mut self.samples.spare_capacity_mut()[..self.count],
        };
        let group_height = 8 * self.vertical;
        let postpone = if self.context && self.vertical == 2 {
            self.vertical
        } else {
            0
        };
        let first = index * group_height;
        let lines = (self.height - first).min(group_height);
        // AVX2 was checked at construction. Each component buffer is block-padded.
        unsafe { self.current.reconstruct([y, cb, cr], coefficient_row) };
        if index != 0 && postpone != 0 {
            renderer.write(
                &self.previous,
                &self.previous,
                &self.current,
                first - group_height,
                group_height - postpone..group_height,
                group_height,
            );
        }
        let last = index + 1 == self.groups;
        let end = if last { lines } else { lines - postpone };
        renderer.write(
            &self.current,
            if index == 0 {
                &self.current
            } else {
                &self.previous
            },
            &self.current,
            first,
            0..end,
            lines,
        );
        std::mem::swap(&mut self.current, &mut self.previous);
        self.next_group += 1;
    }

    pub(crate) fn finish(mut self, image: &CoefficientImage) -> PixelImage {
        assert_eq!(self.next_group, self.groups);
        // The decoder delivers every iMCU row, including after entropy concealment.
        // Every output scanline, including the postponed rows, was written once.
        unsafe { self.samples.set_len(self.count) };
        PixelImage {
            width: image.width.into(),
            height: image.height.into(),
            precision: 8,
            components: 3,
            samples: self.samples,
            colormap: None,
        }
    }
}

struct Group {
    strides: [usize; 3],
    planes: [Vec<u8>; 3],
}

impl Group {
    fn new(components: [&CoefficientPlane; 3]) -> Result<Self> {
        let strides = components.map(|component| 8 * component.blocks_wide);
        let plane =
            |i: usize| zeroed_bytes(strides[i] * usize::from(components[i].vertical_sampling) * 8);
        Ok(Self {
            strides,
            planes: [plane(0)?, plane(1)?, plane(2)?],
        })
    }

    #[target_feature(enable = "avx2")]
    unsafe fn reconstruct(&mut self, components: [&CoefficientPlane; 3], index: usize) {
        #[cfg(feature = "stage-profile")]
        let _timer = crate::profile::Timer::start(crate::profile::Stage::Transform);
        for ((plane, stride), source) in self.planes.iter_mut().zip(self.strides).zip(components) {
            let rows = usize::from(source.vertical_sampling);
            let table = source.quantization.as_ref().unwrap();
            for (by, blocks) in source
                .blocks
                .chunks_exact(source.blocks_wide)
                .skip(index * rows)
                .take(rows)
                .enumerate()
            {
                for (bx, block) in blocks.iter().enumerate() {
                    let start = by * 8 * stride + bx * 8;
                    unsafe { crate::idct::islow_bytes(block, table, &mut plane[start..], stride) };
                }
            }
        }
    }

    fn row(&self, component: usize, row: usize, width: usize) -> &[u8] {
        let start = row * self.strides[component];
        &self.planes[component][start..start + width]
    }
}

struct Rows<'a> {
    width: usize,
    vertical: usize,
    context: bool,
    conversion: &'a Conversion,
    scratch: &'a mut [Vec<u8>; 2],
    output: &'a mut [MaybeUninit<u16>],
}

impl Rows<'_> {
    fn write(
        &mut self,
        group: &Group,
        above: &Group,
        below: &Group,
        first: usize,
        rows: std::ops::Range<usize>,
        lines: usize,
    ) {
        let width = self.width;
        let chroma_width = width.div_ceil(2);
        let last_chroma = lines.div_ceil(self.vertical) - 1;
        for row in rows {
            let offset = (first + row) * width * 3;
            let output = &mut self.output[offset..offset + width * 3];
            let luma = group.row(0, row, width);
            let chroma = row / self.vertical;
            let cb = group.row(1, chroma, chroma_width);
            let cr = group.row(2, chroma, chroma_width);
            if self.context {
                let (other, index) = if self.vertical == 1 {
                    (group, chroma)
                } else if row.is_multiple_of(2) {
                    if chroma == 0 && !std::ptr::eq(group, above) {
                        (above, 7)
                    } else {
                        (group, chroma.saturating_sub(1))
                    }
                } else if chroma == last_chroma && !std::ptr::eq(group, below) {
                    (below, 0)
                } else {
                    (group, (chroma + 1).min(last_chroma))
                };
                #[cfg(feature = "stage-profile")]
                let timer = crate::profile::Timer::start(crate::profile::Stage::Sampling);
                for (i, near) in [cb, cr].into_iter().enumerate() {
                    let far = other.row(i + 1, index, chroma_width);
                    // The renderer is entered only after AVX2 detection.
                    unsafe {
                        if self.vertical == 2 {
                            crate::upsample::fancy_byte_row::<true>(
                                near,
                                far,
                                &mut self.scratch[i],
                            );
                        } else {
                            crate::upsample::fancy_byte_row::<false>(
                                near,
                                far,
                                &mut self.scratch[i],
                            );
                        }
                    }
                }
                #[cfg(feature = "stage-profile")]
                drop(timer);
                #[cfg(feature = "stage-profile")]
                let _timer = crate::profile::Timer::start(crate::profile::Stage::Color);
                unsafe {
                    self.conversion
                        .rgb_byte_row::<false>([luma, &self.scratch[0], &self.scratch[1]], output)
                };
            } else {
                #[cfg(feature = "stage-profile")]
                let _timer = crate::profile::Timer::start(crate::profile::Stage::Color);
                unsafe { self.conversion.rgb_byte_row::<true>([luma, cb, cr], output) };
            }
        }
    }
}

fn zeroed_bytes(count: usize) -> Result<Vec<u8>> {
    let mut buffer = Vec::new();
    buffer
        .try_reserve_exact(count)
        .map_err(|_| error(ErrorKind::ResourceLimit))?;
    buffer.resize(count, 0);
    Ok(buffer)
}

#[cfg(test)]
mod tests {
    use crate::{
        decode, decode_coefficients, encode_rgb, ColorSpace, DecodeOptions, EncodeOptions,
    };

    #[test]
    fn row_groups_match_full_planes_at_context_and_simd_boundaries() {
        let mut noise = 0x4a504547u32;
        for vertical in [1, 2] {
            for (width, height) in [(3, 17), (31, 16), (32, 17), (33, 32), (65, 33)] {
                let rgb: Vec<_> = (0..width * height * 3)
                    .map(|_| {
                        noise ^= noise << 13;
                        noise ^= noise >> 17;
                        noise ^= noise << 5;
                        noise as u8
                    })
                    .collect();
                let jpeg = encode_rgb(
                    &rgb,
                    width,
                    height,
                    &EncodeOptions {
                        sampling: Some([[2, vertical], [1, 1], [1, 1], [1, 1]]),
                        ..EncodeOptions::default()
                    },
                )
                .unwrap();
                let coefficients = decode_coefficients(&jpeg).unwrap();
                for fancy_upsampling in [false, true] {
                    let options = DecodeOptions {
                        fancy_upsampling,
                        color_space: ColorSpace::Bgr,
                        ..DecodeOptions::default()
                    };
                    let expected =
                        super::super::render_dct(&coefficients, options, None, None).unwrap();
                    let actual = decode(&jpeg, options).unwrap();
                    assert_eq!(
                        actual.samples, expected.samples,
                        "{width}x{height}, v{vertical}, fancy={fancy_upsampling}"
                    );
                }
            }
        }
    }
}
