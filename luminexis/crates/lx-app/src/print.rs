//! Print composition from native pipeline frames and color-managed raster inputs.

mod file;
pub mod windows;

pub use file::{FileFormat, write_page};

use crate::export::{Intent, Result};
use lx_cms::{Flags, Format, PrinterInput, Profile, RgbCurve, Transform};
use lx_core::ImageF32;
use lx_op_colorout::{Piece, ProfileType, builtin_spec};
use lx_op_finalscale::{Interpolator, Roi, Sampling};
use lx_pipe::gpu::GpuPipe;
use serde::{Deserialize, Serialize};
use std::{
    borrow::Borrow,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Paper {
    #[default]
    A4,
    Letter,
    A3,
    FourBySix,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub paper: Paper,
    pub landscape: bool,
    /// Top, right, bottom, left, in millimetres.
    pub margins: [f32; 4],
    pub gap: f32,
    pub border: f32,
    pub columns: u32,
    pub rows: u32,
    /// Horizontal and vertical coordinates from 0 (left/top) to 2 (right/bottom).
    pub alignment: [u32; 2],
    pub dpi: u32,
    pub printer_icc: Option<PathBuf>,
    pub intent: Intent,
    pub bpc: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            paper: Paper::A4,
            landscape: false,
            margins: [10.0; 4],
            gap: 4.0,
            border: 0.0,
            columns: 1,
            rows: 1,
            alignment: [1, 1],
            dpi: 300,
            printer_icc: None,
            intent: Intent::Perceptual,
            bpc: true,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Cell {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

pub struct Page {
    pub dimensions: [u32; 2],
    pub millimetres: [f32; 2],
    pub dpi: u32,
    pub pixels: Vec<u8>,
    pub icc: Vec<u8>,
}

impl Settings {
    pub fn validate(&self) -> Result<()> {
        self.dimensions()?;
        self.cells()?;
        Ok(())
    }

    pub fn millimetres(&self) -> [f32; 2] {
        let mut size = match self.paper {
            Paper::A4 => [210.0, 297.0],
            Paper::Letter => [215.9, 279.4],
            Paper::A3 => [297.0, 420.0],
            Paper::FourBySix => [101.6, 152.4],
        };
        if self.landscape {
            size.swap(0, 1);
        }
        size
    }

    pub fn capacity(&self) -> Result<usize> {
        if !(1..=8).contains(&self.columns) || !(1..=8).contains(&self.rows) {
            return Err("Use between 1 and 8 rows and columns".into());
        }
        Ok((self.columns * self.rows) as usize)
    }

    pub fn dimensions(&self) -> Result<[u32; 2]> {
        if !(1..=1200).contains(&self.dpi) {
            return Err("Choose a page resolution from 1 to 1200 dpi".into());
        }
        let dimensions = self.pixel_extents().map(|n| n as u32);
        if dimensions.contains(&0) {
            return Err("The resolution is too low for this paper size".into());
        }
        Ok(dimensions)
    }

    fn pixel_extents(&self) -> [f32; 2] {
        self.millimetres().map(|n| {
            let points = f64::from(n) / 25.4 * 72.0;
            (points / 72.0 * f64::from(self.dpi)) as f32
        })
    }

    fn cells(&self) -> Result<Vec<Cell>> {
        let capacity = self.capacity()?;
        if self
            .margins
            .into_iter()
            .chain([self.gap, self.border])
            .any(|n| !n.is_finite() || n < 0.0)
            || self.alignment.iter().any(|&a| a > 2)
        {
            return Err("Margins, spacing, and border must be finite and nonnegative".into());
        }
        let [pw, ph] = self.millimetres();
        let [t, r, b, l] = self.margins;
        let w = (pw - l - r - self.gap * (self.columns - 1) as f32) / self.columns as f32;
        let h = (ph - t - b - self.gap * (self.rows - 1) as f32) / self.rows as f32;
        if w <= self.border * 2.0 || h <= self.border * 2.0 {
            return Err("Margins, spacing, and borders leave no image area".into());
        }
        let [x_pixels, y_pixels] = self.pixel_extents();
        Ok((0..capacity as u32)
            .map(|i| Cell {
                x: ((l + (i % self.columns) as f32 * (w + self.gap) + self.border) / pw) * x_pixels,
                y: ((t + (i / self.columns) as f32 * (h + self.gap) + self.border) / ph) * y_pixels,
                w: ((w - 2.0 * self.border) / pw) * x_pixels,
                h: ((h - 2.0 * self.border) / ph) * y_pixels,
            })
            .collect())
    }
}

fn working_profile() -> Result<Profile> {
    let spec = builtin_spec(ProfileType::LinRec2020).ok_or("Missing linear Rec.2020")?;
    Ok(Profile::rgb_output(
        spec.white,
        spec.primaries,
        RgbCurve::Gamma(1.0),
    )?)
}

/// Files `open_raster` reads. Everything else is developed first.
pub fn is_raster(path: &Path) -> bool {
    let extension = path
        .extension()
        .and_then(|s| s.to_str())
        .map(str::to_ascii_lowercase);
    matches!(
        extension.as_deref(),
        Some("jpg" | "jpeg" | "png" | "tif" | "tiff")
    )
}

/// Read a raster source into the linear Rec.2020 pipeline, including its
/// embedded profile and orientation. Composite transparency on paper white.
pub fn open_raster(path: &Path) -> Result<ImageF32> {
    if !is_raster(path) {
        return Err(format!(
            "{} needs the native edited/RAW print pipeline. Choose a JPEG, PNG, or TIFF raster.",
            path.display()
        )
        .into());
    }
    let reader = image::ImageReader::open(path)?;
    use image::ImageDecoder;
    let mut decoder = reader.into_decoder()?;
    let source = match decoder.icc_profile()? {
        Some(profile) => Profile::from_bytes(&profile)?,
        None => Profile::srgb(),
    };
    let orientation = decoder.orientation()?;
    let mut image = image::DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(orientation);
    let pixels = image.into_rgba32f();
    let (w, h) = pixels.dimensions();
    let mut data = pixels.into_raw();
    Transform::new(
        &source,
        Format::Rgba,
        &working_profile()?,
        Format::Rgba,
        lx_cms::Intent::RelativeColorimetric,
        Flags::COPY_ALPHA,
    )?
    .apply_in_place_serial(&mut data)?;
    for pixel in data.chunks_exact_mut(4) {
        let alpha = pixel[3].clamp(0.0, 1.0);
        for channel in &mut pixel[..3] {
            *channel = *channel * alpha + (1.0 - alpha);
        }
        pixel[3] = 1.0;
    }
    Ok(ImageF32 {
        w,
        h,
        channels: 4,
        data,
    })
}

/// Render one sheet, at the requested printer DPI or at a lower preview DPI.
/// Input frames are full-resolution, post-edit linear Rec.2020 RGBA.
pub fn render_page(
    settings: &Settings,
    frames: &[ImageF32],
    preview: bool,
    gpu: Option<&mut GpuPipe>,
) -> Result<Page> {
    render_sheet(settings, frames.iter().map(Ok), preview, gpu)
}

pub(crate) fn render_sheet<T: Borrow<ImageF32>>(
    settings: &Settings,
    frames: impl ExactSizeIterator<Item = Result<T>>,
    preview: bool,
    mut gpu: Option<&mut GpuPipe>,
) -> Result<Page> {
    if frames.len() == 0 || frames.len() > settings.capacity()? {
        return Err("Choose at least one image and enough cells for the selection".into());
    }
    let dimensions @ [width, height] = settings.dimensions()?;
    let cells = settings.cells()?;
    let mut pixels = Vec::new();
    let len = width as usize * height as usize * 3;
    pixels.try_reserve_exact(len)?;
    pixels.resize(len, 255);
    let intermediate = Profile::darktable_srgb_output();
    let printer = settings
        .printer_icc
        .as_ref()
        .map(Profile::from_file)
        .transpose()?;
    let intent = match settings.intent {
        Intent::Perceptual => lx_cms::Intent::Perceptual,
        Intent::Relative => lx_cms::Intent::RelativeColorimetric,
        Intent::Saturation => lx_cms::Intent::Saturation,
        Intent::Absolute => lx_cms::Intent::AbsoluteColorimetric,
    };
    let to_lab = Transform::new(
        &working_profile()?,
        Format::Rgba,
        &Profile::lab(),
        Format::LabA,
        lx_cms::Intent::RelativeColorimetric,
        Flags::NONE,
    )?;
    let srgb = lx_op_colorout::commit(ProfileType::Srgb, lx_op_colorout::Intent::Perceptual)
        .map_err(|error| format!("Print colorout: {error:?}"))?;
    let proof = if preview {
        printer
            .as_ref()
            .map(|p| lx_op_colorout::commit_print_proof(&intermediate, p, intent, settings.bpc))
            .transpose()?
    } else {
        None
    };
    let border = (f64::from(settings.border) / 25.4 * f64::from(settings.dpi)).round() as u32;
    for (frame, cell) in frames.zip(cells) {
        let (w, h, lab) = scale_to_lab(frame?.borrow(), cell, &to_lab)?;
        let tile = if let Some(proof) = &proof {
            match gpu
                .as_deref_mut()
                .and_then(|gpu| gpu.eval_soft_proof(&lab, w, h, proof).ok())
            {
                Some(rgba) => rgba
                    .chunks_exact(4)
                    .flat_map(|p| [p[0], p[1], p[2]])
                    .collect(),
                None => rgb8(&encode_lab(proof, &lab)?),
            }
        } else {
            let rgb = encode_lab(&srgb, &lab)?;
            match &printer {
                Some(profile) if !preview => {
                    let data: Vec<u16> = rgb
                        .chunks_exact(4)
                        .flat_map(|p| {
                            p[..3]
                                .iter()
                                .map(|v| (v * 65535.0).clamp(0.0, 65535.0).round() as u16)
                        })
                        .collect();
                    lx_cms::printer_rgb8(
                        PrinterInput::Rgb16(&data),
                        w as usize,
                        &intermediate,
                        profile,
                        intent,
                        settings.bpc,
                    )?
                }
                _ => rgb8(&rgb),
            }
        };
        let x = (cell.x + (cell.w - w as f32) * settings.alignment[0] as f32 / 2.0) as u32;
        let y = (cell.y + (cell.h - h as f32) * settings.alignment[1] as f32 / 2.0) as u32;
        if x + w > width || y + h > height {
            return Err("The image box extends beyond the printable page".into());
        }
        for r in y.saturating_sub(border)..(y + h + border).min(height) {
            let start = (r as usize * width as usize + x.saturating_sub(border) as usize) * 3;
            let end = (r as usize * width as usize + (x + w + border).min(width) as usize) * 3;
            pixels[start..end].fill(0);
        }
        for (r, row) in tile.chunks_exact(w as usize * 3).enumerate() {
            let start = ((y as usize + r) * width as usize + x as usize) * 3;
            pixels[start..start + row.len()].copy_from_slice(row);
        }
    }
    let icc = if preview {
        &intermediate
    } else {
        printer.as_ref().unwrap_or(&intermediate)
    }
    .rgb_bytes()?;
    Ok(Page {
        dimensions,
        millimetres: settings.millimetres(),
        dpi: settings.dpi,
        pixels,
        icc,
    })
}

fn scale_to_lab(
    frame: &ImageF32,
    cell: Cell,
    transform: &Transform,
) -> Result<(u32, u32, Vec<f32>)> {
    if frame.w == 0
        || frame.h == 0
        || frame.channels != 4
        || frame.data.len() != frame.w as usize * frame.h as usize * 4
    {
        return Err("Invalid print input frame".into());
    }
    let scale = (f64::from(cell.w as u32) / f64::from(frame.w))
        .min(f64::from(cell.h as u32) / f64::from(frame.h))
        .min(100.0);
    let [w, h] = [frame.w, frame.h].map(|n| (f64::from(n) * scale).floor() as u32);
    if w == 0 || h == 0 {
        return Err("The image area is smaller than a raster pixel".into());
    }
    let mut lab = vec![0.0; w as usize * h as usize * 4];
    if scale == 1.0 {
        transform.apply(&frame.data, &mut lab)?;
    } else {
        let src = Roi::new(0, 0, frame.w.try_into()?, frame.h.try_into()?, 1.0);
        let dst = Roi::new(0, 0, w.try_into()?, h.try_into()?, scale as f32);
        lx_op_finalscale::process(
            Interpolator::Lanczos3,
            Sampling::Export,
            &mut lab,
            &dst,
            &frame.data,
            &src,
        )
        .map_err(|error| format!("Print finalscale: {error:?}"))?;
        transform.apply_in_place_serial(&mut lab)?;
    }
    Ok((w, h, lab))
}

fn encode_lab(piece: &Piece, lab: &[f32]) -> Result<Vec<f32>> {
    let mut out = vec![0.0; lab.len()];
    lx_op_colorout::process(piece, lab, &mut out, 4, lab.len() / 4)
        .map_err(|error| format!("Print colorout: {error:?}"))?;
    Ok(out)
}

fn rgb8(rgba: &[f32]) -> Vec<u8> {
    rgba.chunks_exact(4)
        .flat_map(|p| {
            p[..3]
                .iter()
                .map(|v| (v * 255.0).clamp(0.0, 255.0).round() as u8)
        })
        .collect()
}
