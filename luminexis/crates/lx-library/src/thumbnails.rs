use super::*;
use image::DynamicImage;
use lx_chroma::colour::*;
use std::sync::{Arc, Mutex, mpsc};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThumbnailSize {
    Grid,
    Detail,
}
impl ThumbnailSize {
    pub fn edge(self) -> u32 {
        match self {
            Self::Grid => 256,
            Self::Detail => 1024,
        }
    }
}
#[derive(Clone, Debug)]
pub struct ThumbnailRequest {
    pub file: FileRecord,
    pub size: ThumbnailSize,
}
#[derive(Clone, Debug)]
pub struct Thumbnail {
    pub path: PathBuf,
    pub hash: blake3::Hash,
    pub colour: [f64; 3],
}
pub trait ThumbnailRenderer: Send + Sync {
    fn render(&self, path: &Path, edge: u32) -> Result<DynamicImage>;
}

/// Encode a linear Rec.2020 RGBA render for the library thumbnail cache.
pub fn preview_from_linear_rec2020(width: u32, height: u32, pixels: &[f32]) -> Result<DynamicImage> {
    let rgb = pixels.chunks_exact(4).flat_map(|p| {
        xyz_to_linear_srgb(linear_rec2020_to_xyz([p[0], p[1], p[2]]))
            .map(|v| (srgb_encode(v.clamp(0., 1.)) * 255. + 0.5) as u8)
    }).collect();
    let image = image::RgbImage::from_raw(width, height, rgb).ok_or("Invalid rendered frame")?;
    Ok(DynamicImage::ImageRgb8(image))
}
/// Fit an embedded preview the way darktable `dt_iop_flip_and_zoom_8` does:
/// 4-tap sample, no upscaling, orientation already applied.
pub fn fit_embedded_preview(img: DynamicImage, edge: u32) -> DynamicImage {
    let rgb = img.to_rgb8();
    let iw = rgb.width();
    let ih = rgb.height();
    if edge == 0 || iw == 0 || ih == 0 || iw.max(ih) <= edge {
        return DynamicImage::ImageRgb8(rgb);
    }
    DynamicImage::ImageRgb8(dt_zoom_rgb(&rgb, edge, edge))
}

fn dt_zoom_rgb(img: &image::RgbImage, ow: u32, oh: u32) -> image::RgbImage {
    let iw = img.width() as i32;
    let ih = img.height() as i32;
    let scale = (iw as f32 / ow as f32).max(ih as f32 / oh as f32).max(1.0);
    let wd = ow.min((iw as f32 / scale) as u32).max(1);
    let ht = oh.min((ih as f32 / scale) as u32).max(1);
    let half = (0.5 * scale) as i32;
    let raw = img.as_raw();
    let mut out = image::RgbImage::new(wd, ht);
    for j in 0..ht {
        let row = ((scale * j as f32) as i32).clamp(0, ih - 1);
        for i in 0..wd {
            let col = ((scale * i as f32) as i32).clamp(0, iw - 1);
            let mut acc = [0i32; 3];
            for (dx, dy) in [(0, 0), (half, 0), (0, half), (half, half)] {
                let x = (col + dx).clamp(0, iw - 1) as u32;
                let y = (row + dy).clamp(0, ih - 1) as u32;
                let idx = ((y * img.width() + x) * 3) as usize;
                acc[0] += i32::from(raw[idx]);
                acc[1] += i32::from(raw[idx + 1]);
                acc[2] += i32::from(raw[idx + 2]);
            }
            out.put_pixel(
                i,
                j,
                image::Rgb([
                    (acc[0] / 4).clamp(0, 255) as u8,
                    (acc[1] / 4).clamp(0, 255) as u8,
                    (acc[2] / 4).clamp(0, 255) as u8,
                ]),
            );
        }
    }
    out
}

pub fn orient(img: DynamicImage, orientation: u8) -> DynamicImage {
    match orientation {
        2 => img.fliph(),
        3 => img.rotate180(),
        4 => img.flipv(),
        5 => img.fliph().rotate270(),
        6 => img.rotate90(),
        7 => img.fliph().rotate90(),
        8 => img.rotate270(),
        _ => img,
    }
}
fn write_thumb_jpeg(img: &DynamicImage, dest: &mut tempfile::NamedTempFile) -> Result<()> {
    let rgb = img.to_rgb8();
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(dest, 89);
    encoder.encode(
        rgb.as_raw(),
        rgb.width(),
        rgb.height(),
        image::ExtendedColorType::Rgb8,
    )?;
    Ok(())
}

pub fn colour_signature(img: &DynamicImage) -> [f64; 3] {
    let rgb = img.thumbnail(128, 128).to_rgb8();
    let mut sum = [0.; 3];
    for p in rgb.pixels() {
        let lab = xyz_to_oklab(linear_srgb_to_xyz(
            p.0.map(|v| srgb_decode(f32::from(v) / 255.)),
        ));
        for i in 0..3 {
            sum[i] += f64::from(lab[i]);
        }
    }
    sum.map(|v| v / f64::from(rgb.width() * rgb.height()).max(1.))
}
#[derive(Clone)]
pub struct ThumbnailCache {
    store: PathBuf,
    exiv2: Exiv2,
    renderer: Arc<dyn ThumbnailRenderer>,
}
impl ThumbnailCache {
    pub fn new(catalogue: &Catalogue, exiv2: Exiv2, renderer: Arc<dyn ThumbnailRenderer>) -> Self {
        Self {
            store: catalogue.store().join("thumbnails/v1"),
            exiv2,
            renderer,
        }
    }
    pub fn path_for(&self, request: &ThumbnailRequest) -> PathBuf {
        self.store
            .join(request.size.edge().to_string())
            .join(format!(
                "{}-{}.jpg",
                request.file.hash, request.file.metadata.orientation
            ))
    }
    pub fn generate(&self, request: &ThumbnailRequest) -> Result<Thumbnail> {
        let f = &request.file;
        let edge = request.size.edge();
        let dir = self.store.join(edge.to_string());
        fs::create_dir_all(&dir)?;
        let path = self.path_for(request);
        let thumb = if let Ok(img) = image::open(&path) {
            img
        } else {
            let content = fs::read(&f.path)?;
            if blake3::hash(&content) != f.hash {
                return Err("Source changed since catalogue scan".into());
            }
            let embedded = Exiv2::content_preview(&content, edge);
            drop(content);
            // The checked bytes gave this preview. The other ways read the
            // file again, so it is checked again after them.
            let checked = embedded.is_some();
            let embedded = match embedded {
                Some(image) => Some(image),
                None => self.exiv2.preview_via_executable(&f.path, edge, &dir)?,
            };
            let img = match embedded {
                Some(img) => orient(img, f.metadata.orientation),
                None => match self.renderer.render(&f.path, edge) {
                    Ok(image) => image,
                    Err(error) => {
                        // Some bridge configurations reject JPEG imports. Raster files can be decoded locally.
                        if !matches!(
                            f.path
                                .extension()
                                .and_then(|e| e.to_str())
                                .unwrap_or("")
                                .to_ascii_lowercase()
                                .as_str(),
                            "jpg" | "jpeg" | "tif" | "tiff"
                        ) {
                            return Err(error);
                        }
                        orient(image::open(&f.path)?, f.metadata.orientation)
                    }
                },
            };
            let img = fit_embedded_preview(img, edge);
            if !checked && hash_file(&f.path)? != f.hash {
                return Err("Source changed while generating thumbnail".into());
            }
            // Unique temporary files, then atomic rename. Another worker may win.
            let mut temp = tempfile::NamedTempFile::new_in(&dir)?;
            write_thumb_jpeg(&img, &mut temp)?;
            temp.as_file().sync_all()?;
            match temp.persist_noclobber(&path) {
                Ok(_) => {}
                Err(e) if e.error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e.error.into()),
            }
            image::open(&path)?
        };
        Ok(Thumbnail {
            path,
            hash: f.hash,
            colour: colour_signature(&thumb),
        })
    }
    /// Windows are submitted in visible-first order. At most `capacity` jobs
    /// are queued; results are delivered in completion order before returning.
    pub fn visible_first(
        &self,
        visible: impl IntoIterator<Item = ThumbnailRequest>,
        prefetch: impl IntoIterator<Item = ThumbnailRequest>,
        workers: usize,
        capacity: usize,
        mut completed: impl FnMut(Result<Thumbnail>),
    ) {
        let workers = workers.max(1);
        let capacity = capacity.max(1);
        let (jobs, rx) = mpsc::sync_channel::<ThumbnailRequest>(capacity);
        let rx = Mutex::new(rx);
        let (done, results) = mpsc::sync_channel(capacity);
        std::thread::scope(|scope| {
            for _ in 0..workers {
                let rx = &rx;
                let done = done.clone();
                scope.spawn(move || {
                    loop {
                        let job = rx.lock().unwrap().recv();
                        let Ok(job) = job else { break };
                        if done.send(self.generate(&job)).is_err() {
                            break;
                        }
                    }
                });
            }
            drop(done);
            let mut requests = visible.into_iter().chain(prefetch);
            // Interleave submissions and results so neither bounded channel stalls.
            let mut in_flight = 0;
            let max = capacity + workers;
            loop {
                while in_flight < max {
                    let Some(job) = requests.next() else { break };
                    jobs.send(job).unwrap();
                    in_flight += 1;
                }
                if in_flight == 0 {
                    break;
                }
                completed(results.recv().unwrap());
                in_flight -= 1;
            }
            drop(jobs);
        });
    }
}
impl Catalogue {
    pub fn save_signature(&self, thumbnail: &Thumbnail) -> Result<()> {
        let [l, a, b] = thumbnail.colour;
        // A write waits for the disk, so an unchanged signature is not written.
        self.db
            .prepare_cached(
                "UPDATE photos SET l=?1,a=?2,b=?3
                 WHERE hash=?4 AND (l IS NOT ?1 OR a IS NOT ?2 OR b IS NOT ?3)",
            )?
            .execute(params![l, a, b, thumbnail.hash.as_bytes().as_slice()])?;
        Ok(())
    }
}
