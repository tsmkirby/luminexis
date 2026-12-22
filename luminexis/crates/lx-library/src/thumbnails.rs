use super::*;
use image::{DynamicImage, GenericImageView, ImageFormat};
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
impl ThumbnailRenderer for lx_dtbridge::Engine {
    fn render(&self, path: &Path, edge: u32) -> Result<DynamicImage> {
        let id = self.load(path)?;
        let frame = self.render(id, lx_dtbridge::RenderSize::Fit(edge, edge))?;
        preview_from_linear_rec2020(frame.w, frame.h, &frame.data)
    }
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
        self.store.join(request.size.edge().to_string()).join(format!(
            "{}-{}.jpg", request.file.hash, request.file.metadata.orientation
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
            if hash_file(&f.path)? != f.hash {
                return Err("Source changed since catalogue scan".into());
            }
            let img = match self.exiv2.preview_in(&f.path, edge, &dir)? {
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
            let (w, h) = img.dimensions();
            let img = if w.max(h) > edge {
                img.thumbnail(edge, edge)
            } else {
                img
            };
            if hash_file(&f.path)? != f.hash {
                return Err("Source changed while generating thumbnail".into());
            }
            // Unique temporary files, then atomic rename. Another worker may win.
            let mut temp = tempfile::NamedTempFile::new_in(&dir)?;
            img.write_to(&mut temp, ImageFormat::Jpeg)?;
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
        self.db.execute(
            "UPDATE photos SET l=?,a=?,b=? WHERE hash=?",
            params![l, a, b, thumbnail.hash.as_bytes().as_slice()],
        )?;
        Ok(())
    }
}
