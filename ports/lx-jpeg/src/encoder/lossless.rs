// Predictive compression follows jclossls.c and jclhuff.c.
use crate::{decoder::lossless::predictor, ColorSpace, Error, ErrorKind};

use super::{
    components, error,
    huffman::{amplitude, Bits, Table},
    validate_image, EncodeOptions, RestartInterval, Stream,
};

/// Parameters for predictive JPEG. A nonzero point transform drops low sample bits.
#[derive(Clone, Copy, Debug)]
pub struct LosslessSettings {
    pub precision: u8,
    pub predictor: u8,
    pub point_transform: u8,
}

impl Default for LosslessSettings {
    fn default() -> Self {
        Self {
            precision: 8,
            predictor: 1,
            point_transform: 0,
        }
    }
}

/// Encode packed unsigned samples as predictive Huffman JPEG.
///
/// Samples can be u8 or u16. The input layout determines the JPEG color
/// space, and RGB extensions ignore the extra channel. The restart and
/// metadata fields of options are applied.
pub fn encode_lossless<T: Copy + Into<u16>>(
    samples: &[T],
    width: usize,
    height: usize,
    input: ColorSpace,
    settings: LosslessSettings,
    options: &EncodeOptions<'_>,
) -> Result<Vec<u8>, Error> {
    validate_image(width, height, options)?;
    let LosslessSettings {
        precision,
        predictor: method,
        point_transform,
    } = settings;
    if !(2..=16).contains(&precision) {
        return Err(error(ErrorKind::UnsupportedDataPrecision { precision }));
    }
    if !(1..=7).contains(&method) || point_transform >= precision {
        return Err(error(ErrorKind::InvalidScanProgression {
            start: method,
            end: 0,
            high: 0,
            low: point_transform,
        }));
    }
    let (color, order, channels) = if let Some((order, channels)) = input.rgb_input_layout() {
        (ColorSpace::Rgb, order, channels)
    } else {
        let channels = match input {
            ColorSpace::Gray => 1,
            ColorSpace::YCbCr => 3,
            ColorSpace::Cmyk | ColorSpace::Ycck => 4,
            _ => return Err(error(ErrorKind::UnsupportedColorConversion)),
        };
        (input, [0, 1, 2, 3], channels)
    };
    let components = components(
        color,
        &EncodeOptions {
            sampling: Some([[1, 1]; 4]),
            ..EncodeOptions::default()
        },
    )?;
    let limit = 1u32 << precision;
    let length = width
        .checked_mul(height)
        .and_then(|n| n.checked_mul(channels))
        .ok_or_else(|| error(ErrorKind::ResourceLimit))?;
    if samples.len() != length
        || samples.chunks_exact(channels).any(|pixel| {
            order[..components.len()]
                .iter()
                .any(|&channel| u32::from(pixel[channel].into()) >= limit)
        })
    {
        return Err(error(ErrorKind::InvalidFrame));
    }

    let restart = match options.restart {
        RestartInterval::None => 0,
        RestartInterval::Mcus(mcus) => mcus,
        RestartInterval::Rows(rows) => (usize::from(rows) * width).min(65535) as u16,
    };
    if usize::from(restart) % width != 0 {
        return Err(error(ErrorKind::InvalidRestartInterval {
            interval: restart,
            mcus_per_row: width,
        }));
    }
    let restart_rows = usize::from(restart) / width;
    let get = |x, y, channel| {
        let sample: T = samples[(y * width + x) * channels + channel];
        sample.into() >> point_transform
    };
    let difference = |x, y, channel, first: bool| {
        let prediction = match (x, first) {
            (0, true) => 1 << (precision - point_transform - 1),
            (_, true) => get(x - 1, y, channel),
            (0, false) => get(x, y - 1, channel),
            (_, false) => predictor(
                usize::from(method),
                get(x - 1, y, channel),
                get(x, y - 1, channel),
                get(x - 1, y - 1, channel),
            ),
        };
        let delta = get(x, y, channel).wrapping_sub(prediction) as i16;
        amplitude(i32::from(delta))
    };
    let is_restart = |y| y != 0 && restart_rows != 0 && y % restart_rows == 0;

    let mut frequencies = [[0; 257]; 2];
    for y in 0..height {
        let first = y == 0 || is_restart(y);
        for x in 0..width {
            for (component, &channel) in components.iter().zip(&order) {
                let (_, bits) = difference(x, y, channel, first);
                frequencies[component.huffman[0]][usize::from(bits)] += 1;
            }
        }
    }
    let mut output = Stream(vec![0xff, 0xd8]);
    output.metadata(color, options);
    output.sof(&components, width as u16, height as u16, precision, 0xc3);
    let mut codes = [[(0, 0); 256]; 2];
    for (index, counts) in frequencies.into_iter().enumerate() {
        if counts.iter().any(|&count| count != 0) {
            let table = Table::optimal(counts);
            table.write(&mut output, index * 2);
            codes[index] = table.codes();
        }
    }
    if restart != 0 {
        output.segment(0xdd, &restart.to_be_bytes());
    }
    let mut scan = vec![components.len() as u8];
    for component in &components {
        scan.extend_from_slice(&[component.id, 0]);
    }
    scan.extend_from_slice(&[method, 0, point_transform]);
    output.segment(0xda, &scan);

    let mut writer = Bits::new(&mut output);
    let mut marker = 0;
    for y in 0..height {
        let restart = is_restart(y);
        if restart {
            writer.restart(marker);
            marker = (marker + 1) & 7;
        }
        let first = y == 0 || restart;
        for x in 0..width {
            for (component, &channel) in components.iter().zip(&order) {
                let (value, bits) = difference(x, y, channel, first);
                let (word, length) = codes[component.huffman[0]][usize::from(bits)];
                if bits == 16 {
                    // The modulo-65536 difference 32768 has no additional bits.
                    writer.put(u32::from(word), length);
                } else {
                    writer.put((u32::from(word) << bits) | value, length + bits);
                }
            }
        }
    }
    writer.flush();
    output.0.extend_from_slice(&[0xff, 0xd9]);
    Ok(output.0)
}
