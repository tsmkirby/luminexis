use lx_jpeg::turbojpeg::{
    read_image, write_image, ImageFileFormat, ImageLoadOptions, ImagePrecision, ImageSaveOptions,
    PackedImage,
};
use lx_jpeg::{ColorSpace, JfifHeader};

const COLORS: [ColorSpace; 12] = [
    ColorSpace::ExtRgb,
    ColorSpace::Bgr,
    ColorSpace::Rgbx,
    ColorSpace::Bgrx,
    ColorSpace::Xbgr,
    ColorSpace::Xrgb,
    ColorSpace::Gray,
    ColorSpace::Rgba,
    ColorSpace::Bgra,
    ColorSpace::Abgr,
    ColorSpace::Argb,
    ColorSpace::Cmyk,
];

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [mode, input, output, storage, bits, pixel_format, bottom_up, stride, extra @ ..] =
        args.as_slice()
    else {
        return Err(
            "expected MODE INPUT OUTPUT STORAGE BITS PF BOTTOM_UP STRIDE [WIDTH HEIGHT]".into(),
        );
    };
    let precision = match storage.as_str() {
        "8" => ImagePrecision::Bits8,
        "12" => ImagePrecision::Bits12,
        "16" => ImagePrecision::Bits16,
        _ => return Err("invalid sample storage".into()),
    };
    let sample_bits = bits.parse::<u8>().ok();
    let bottom_up = bottom_up == "1";
    let color = if pixel_format == "-1" {
        ColorSpace::Default
    } else {
        COLORS[pixel_format.parse::<usize>()?]
    };
    let stride = stride.parse()?;
    if mode == "load" {
        let image = read_image(
            input,
            ImageLoadOptions {
                precision,
                sample_bits,
                bottom_up,
                color,
                alignment: stride,
                ..ImageLoadOptions::default()
            },
        )?;
        let density = image.density.unwrap_or(JfifHeader::default());
        let format = COLORS.iter().position(|&c| c == image.color).unwrap();
        println!(
            "{} {} {} {} {} {}",
            image.width,
            image.height,
            format,
            density.density_unit,
            density.density[0],
            density.density[1]
        );
        let bytes: Vec<_> = image.samples.iter().flat_map(|v| v.to_le_bytes()).collect();
        std::fs::write(output, bytes)?;
    } else {
        let [width, height] = extra else {
            return Err("save requires width and height".into());
        };
        let bytes = std::fs::read(input)?;
        let samples: Vec<_> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&v| u16::from_le_bytes(v))
            .collect();
        let format = if output.ends_with(".BMP") {
            ImageFileFormat::Bmp
        } else {
            ImageFileFormat::Netpbm
        };
        write_image(
            output,
            PackedImage {
                width: width.parse()?,
                height: height.parse()?,
                pitch: stride,
                color,
                samples: &samples,
            },
            format,
            ImageSaveOptions {
                precision,
                sample_bits,
                bottom_up,
                density: JfifHeader {
                    density_unit: 2,
                    density: [32, 44],
                    ..JfifHeader::default()
                },
            },
        )?;
    }
    Ok(())
}
