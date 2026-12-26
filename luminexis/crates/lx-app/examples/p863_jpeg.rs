//! Offscreen JPEG queue and same-input encoder calibration for P8-63.
use lx_app::export::{self, Format, JpegSubsampling, Samples, Settings, Size};
use std::{path::Path, sync::atomic::AtomicBool};

fn main() -> export::Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if lx_par::threads() != 32 {
        return Err("expected 32 native workers".into());
    }
    match args.as_slice() {
        [mode, raw, xmp] if mode == "plan" => {
            lx_app::headless::p863_jpeg_plan(Path::new(raw), Path::new(xmp))
        }
        [mode, warm, raw, folder, percent, sharpen] if mode == "export" => {
            let size = if percent == "100" {
                Size::Original
            } else if percent == "50" {
                Size::Percent(50.0)
            } else {
                return Err("expected 100 or 50 percent".into());
            };
            lx_app::headless::p863_jpeg_export(
                Path::new(warm), Path::new(raw), Path::new(folder), size, sharpen == "on",
            )
        }
        [mode, raw, folder, pixels, w, h] if mode == "calibrate" => {
            let data = std::fs::read(pixels)?;
            let w = w.to_str().ok_or("invalid width")?.parse()?;
            let h = h.to_str().ok_or("invalid height")?.parse()?;
            let settings = Settings {
                destination: Path::new(folder).to_owned(),
                format: Format::Jpeg { quality: 95, subsampling: JpegSubsampling::S444 },
                ..Settings::default()
            };
            let icc = lx_cms::Profile::darktable_srgb_output().rgb_bytes()?;
            let output = export::publish_samples(
                Samples::Rgb8 { w, h, data: &data }, &icc, &settings,
                &export::Metadata::default(), Path::new(raw), 1, &AtomicBool::new(false),
            )?;
            println!("P863_CALIBRATED\t{}", output.display());
            Ok(())
        }
        [mode, left, right] if mode == "compare16" => {
            let open = |path| -> export::Result<image::ImageBuffer<image::Rgb<u16>, Vec<u16>>> {
                // Full-size pictures of our own, above the reader's default limit.
                let mut reader = image::ImageReader::open(Path::new(path))?;
                reader.no_limits();
                match reader.decode()? {
                    image::DynamicImage::ImageRgb16(pixels) => Ok(pixels),
                    _ => Err("expected a 16-bit RGB picture".into()),
                }
            };
            let (left, right) = (open(left)?, open(right)?);
            if left.dimensions() != right.dimensions() {
                return Err("16-bit pictures differ in size".into());
            }
            let (mut max, mut changed) = (0, 0u64);
            for (a, b) in left.as_raw().iter().zip(right.as_raw()) {
                max = max.max(a.abs_diff(*b));
                changed += u64::from(a != b);
            }
            println!("P863_COMPARE16\t{}\t{}\t{max}\t{changed}", left.width(), left.height());
            Ok(())
        }
        _ => Err("expected plan, export or calibrate arguments".into()),
    }
}
