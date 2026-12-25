use super::*;
use chrono::{FixedOffset, NaiveDateTime, TimeZone};
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::{
    collections::HashMap,
    io::{BufReader, Read, Seek, SeekFrom},
    process::{Command, Output},
};

pub trait MetadataReader: Send + Sync {
    fn read(&self, path: &Path) -> Result<PhotoMetadata>;
    fn xmp(&self, _: &Path) -> Result<Option<ImportedXmp>> {
        Ok(None)
    }
    /// [`Self::read`] for a file whose content is already in memory.
    fn read_in(&self, path: &Path, _content: &[u8]) -> Result<PhotoMetadata> {
        self.read(path)
    }
    /// [`Self::xmp`] for a file whose content is already in memory.
    fn xmp_in(&self, path: &Path, _content: &[u8]) -> Result<Option<ImportedXmp>> {
        self.xmp(path)
    }
}
pub fn supported(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str(),
        "jpg"
            | "jpeg"
            | "tif"
            | "tiff"
            | "3fr"
            | "ari"
            | "arw"
            | "bay"
            | "cr2"
            | "cr3"
            | "crw"
            | "dcr"
            | "dng"
            | "erf"
            | "fff"
            | "iiq"
            | "kdc"
            | "mfw"
            | "mos"
            | "mrw"
            | "nef"
            | "nrw"
            | "orf"
            | "pef"
            | "raf"
            | "raw"
            | "rw2"
            | "rwl"
            | "sr2"
            | "srf"
            | "srw"
            | "x3f"
    )
}
#[derive(Clone)]
pub struct Exiv2 {
    executable: PathBuf,
}
impl Exiv2 {
    pub fn new(executable: impl Into<PathBuf>) -> Self {
        Self {
            executable: executable.into(),
        }
    }
    fn run(&self, args: &[&str], path: &Path) -> Result<Output> {
        let path = fs::canonicalize(path)?;
        // Exiv2 accepts URLs; canonical local paths prevent URL interpretation.
        let mut command = Command::new(&self.executable);
        command.args(args).arg(path);
        #[cfg(windows)]
        command.creation_flags(0x08000000);
        Ok(command.output()?)
    }
    pub fn embedded_preview(&self, path: &Path) -> Result<Option<image::DynamicImage>> {
        self.preview_in(path, 1024, &std::env::temp_dir())
    }

    /// The executable path used by the previous scan, kept for identity tests.
    pub fn read_via_executable(&self, path: &Path) -> Result<PhotoMetadata> {
        self.read_executable(path)
    }

    pub fn xmp_via_executable(&self, path: &Path) -> Result<Option<ImportedXmp>> {
        self.xmp_executable(path)
    }
    /// Extract only the chosen preview into private catalogue scratch.
    /// Exiv2's preview extraction ignores the stdout flag.
    pub fn import_thumbnail(
        &self,
        path: &Path,
        edge: u32,
        orientation: u8,
        store: &Path,
    ) -> Result<Option<image::DynamicImage>> {
        if crate::import::is_jpeg(path) && jpeg_without_exif(path)?.is_some() {
            return Ok(None);
        }
        if let Some(image) = native_preview_image(lx_exiv2::read::previews(path)?, edge, true) {
            return Ok(Some(crate::fit_embedded_preview(
                orient(image, orientation),
                edge,
            )));
        }
        let numbers = self.preview_numbers(path, edge, true)?;
        if numbers.is_empty() {
            return Ok(None);
        }
        let scratch = tempfile::tempdir_in(store)?;
        let destination = scratch.path().to_str().ok_or("Non-Unicode scratch path")?;
        let name = path.file_stem().ok_or("Missing filename")?.to_os_string();
        for (number, _, ext) in numbers {
            let out = self.run(&[&format!("-ep{number}"), "-l", destination], path)?;
            if out.status.success() {
                let mut thumbnail = name.clone();
                thumbnail.push(format!("-preview{number}.{ext}"));
                if let Ok(image) = image::open(scratch.path().join(thumbnail)) {
                    return Ok(Some(crate::fit_embedded_preview(
                        orient(image, orientation),
                        edge,
                    )));
                }
            }
        }
        Ok(None)
    }

    pub(crate) fn preview_in(
        &self,
        path: &Path,
        edge: u32,
        scratch_dir: &Path,
    ) -> Result<Option<image::DynamicImage>> {
        match native_preview_image(lx_exiv2::read::previews(path)?, edge, false) {
            Some(image) => Ok(Some(image)),
            None => self.preview_via_executable(path, edge, scratch_dir),
        }
    }

    /// The embedded preview of a file whose content is already in memory.
    pub(crate) fn content_preview(content: &[u8], edge: u32) -> Option<image::DynamicImage> {
        native_preview_image(lx_exiv2::read::previews_in(content), edge, false)
    }

    pub(crate) fn preview_via_executable(
        &self,
        path: &Path,
        edge: u32,
        scratch_dir: &Path,
    ) -> Result<Option<image::DynamicImage>> {
        let numbers = self.preview_numbers(path, edge, false)?;
        if numbers.is_empty() {
            return Ok(None);
        }
        // Preview extraction may write files. Give it a disposable copy.
        let scratch = tempfile::tempdir_in(scratch_dir)?;
        let copy = scratch
            .path()
            .join(path.file_name().ok_or("Missing filename")?);
        {
            let mut source = fs::File::open(path)?;
            let mut staged = fs::File::create_new(&copy)?;
            io::copy(&mut source, &mut staged)?;
        }
        for (n, _, _) in numbers {
            let out = self.run(&[&format!("-ep{n}"), "-f"], &copy)?;
            if out.status.success() {
                let name = format!(
                    "{}-preview{n}.jpg",
                    copy.file_stem()
                        .ok_or("Missing filename")?
                        .to_string_lossy()
                );
                if let Ok(img) = image::open(scratch.path().join(name)) {
                    return Ok(Some(img));
                }
            }
        }
        Ok(None)
    }

    fn preview_numbers(
        &self,
        path: &Path,
        edge: u32,
        tiff: bool,
    ) -> Result<Vec<(usize, u32, &'static str)>> {
        let out = self.run(&["-pp"], path)?;
        let listing = String::from_utf8_lossy(&out.stdout);
        let mut numbers: Vec<_> = listing
            .lines()
            .filter_map(|line| {
                let (number, rest) = line.strip_prefix("Preview ")?.split_once(": ")?;
                let (mime, rest) = rest.split_once(", ")?;
                let ext = match mime {
                    "image/jpeg" => "jpg",
                    "image/tiff" if tiff => "tif",
                    _ => return None,
                };
                let dimensions = rest.split_whitespace().next()?;
                let (w, h) = dimensions.split_once('x')?;
                Some((
                    number.parse().ok()?,
                    w.parse::<u32>().ok()?.saturating_mul(h.parse().ok()?),
                    ext,
                ))
            })
            .collect();
        let _ = edge;
        // darktable `dt_exif_get_thumbnail` takes the largest preview by pixel count.
        numbers.sort_by_key(|&(n, size, _)| (std::cmp::Reverse(size), n));
        Ok(numbers)
    }
}
impl Exiv2 {
    fn xmp_executable(&self, path: &Path) -> Result<Option<ImportedXmp>> {
        let out = self.run(&["-pX"], path)?;
        if !out.status.success() || out.stdout.is_empty() {
            return Ok(None);
        }
        Ok(Some(ImportedXmp::parse(&String::from_utf8_lossy(
            &out.stdout,
        ))?))
    }

    fn read_executable(&self, path: &Path) -> Result<PhotoMetadata> {
        if crate::import::is_jpeg(path) {
            if let Some((width, height)) = jpeg_without_exif(path)? {
                return Ok(PhotoMetadata {
                    width,
                    height,
                    orientation: 1,
                    ..Default::default()
                });
            }
        }
        let out = self.run(&["-PEkv"], path)?;
        finish_metadata(
            path,
            parse_metadata(&out.stdout),
            out.status.success(),
            &out.stderr,
        )
    }
}

fn finish_metadata(
    path: &Path,
    mut m: PhotoMetadata,
    success: bool,
    stderr: &[u8],
) -> Result<PhotoMetadata> {
    if m.width == 0 || m.height == 0 {
        if let Ok((w, h)) = image::image_dimensions(path) {
            m.width = w;
            m.height = h;
        }
    }
    if !success && m.width == 0 {
        return Err(format!(
            "Exiv2 could not read {}: {}",
            path.display(),
            String::from_utf8_lossy(stderr)
        )
        .into());
    }
    Ok(m)
}

fn native_preview_image(
    previews: Option<Vec<lx_exiv2::read::Preview>>,
    edge: u32,
    tiff: bool,
) -> Option<image::DynamicImage> {
    let mut chosen: Vec<_> = previews?
        .into_iter()
        .filter(|preview| preview.mime == "image/jpeg" || (tiff && preview.mime == "image/tiff"))
        .filter(|preview| !preview.bytes.is_empty())
        .collect();
    chosen.sort_by_key(|preview| {
        std::cmp::Reverse(u64::from(preview.width) * u64::from(preview.height))
    });
    for preview in chosen {
        if preview.mime == "image/jpeg" {
            if let Ok(image) = decode_jpeg_preview(&preview.bytes, edge) {
                return Some(image);
            }
        }
        if let Ok(image) = image::load_from_memory(&preview.bytes) {
            return Some(image);
        }
    }
    None
}

fn decode_jpeg_preview(bytes: &[u8], edge: u32) -> Result<image::DynamicImage> {
    let (width, height) = lx_exiv2::jpeg::dimensions(bytes).unwrap_or((0, 0));
    let mut denom = 1u32;
    // Keep at least 4x the output edge so the darktable 4-tap zoom still has
    // neighbouring samples, while skipping a full-resolution decode.
    if width > 0 && height > 0 && edge > 0 {
        for candidate in [8u32, 4, 2] {
            if width.max(height) / candidate >= edge.saturating_mul(4) {
                denom = candidate;
                break;
            }
        }
    }
    let mut options = lx_jpeg::DecodeOptions::default();
    options.color_space = lx_jpeg::ColorSpace::Rgb;
    options.block_smoothing = false;
    options.scale_num = 1;
    options.scale_denom = denom;
    let pixels = lx_jpeg::decode(bytes, options).map_err(|error| error.to_string())?;
    if pixels.components < 3 {
        return Err("Preview JPEG is not RGB".into());
    }
    let mut rgb = Vec::with_capacity((pixels.width * pixels.height * 3) as usize);
    for sample in pixels.samples.chunks_exact(pixels.components) {
        rgb.push(sample[0] as u8);
        rgb.push(sample[1] as u8);
        rgb.push(sample[2] as u8);
    }
    let image = image::RgbImage::from_raw(pixels.width, pixels.height, rgb)
        .ok_or("Invalid preview dimensions")?;
    Ok(image::DynamicImage::ImageRgb8(image))
}

impl MetadataReader for Exiv2 {
    fn xmp(&self, path: &Path) -> Result<Option<ImportedXmp>> {
        self.xmp_from(path, lx_exiv2::read::xmp_packet(path).ok().flatten())
    }

    fn xmp_in(&self, path: &Path, content: &[u8]) -> Result<Option<ImportedXmp>> {
        self.xmp_from(path, lx_exiv2::read::xmp_packet_in(content))
    }

    fn read(&self, path: &Path) -> Result<PhotoMetadata> {
        self.read_with(path, || lx_exiv2::read::scan_tags(path).ok().flatten())
    }

    fn read_in(&self, path: &Path, content: &[u8]) -> Result<PhotoMetadata> {
        self.read_with(path, || lx_exiv2::read::scan_tags_in(content))
    }
}

impl Exiv2 {
    fn xmp_from(&self, path: &Path, packet: Option<Option<String>>) -> Result<Option<ImportedXmp>> {
        match packet {
            Some(Some(packet)) => Ok(Some(ImportedXmp::parse(&packet)?)),
            Some(None) => Ok(None),
            None => self.xmp_executable(path),
        }
    }

    fn read_with(
        &self,
        path: &Path,
        scan: impl FnOnce() -> Option<lx_exiv2::read::ScanTags>,
    ) -> Result<PhotoMetadata> {
        if crate::import::is_jpeg(path) {
            if let Some((width, height)) = jpeg_without_exif(path)? {
                return Ok(PhotoMetadata {
                    width,
                    height,
                    orientation: 1,
                    ..Default::default()
                });
            }
        }
        match scan() {
            Some(tags) => finish_metadata(
                path,
                parse_metadata(tags.as_exiv2_lines().as_bytes()),
                true,
                &[],
            ),
            None => self.read_executable(path),
        }
    }
}

/// Check JPEG headers without reading the compressed pixels or starting a process.
/// Files with EXIF or unusual marker layouts take the normal metadata path.
fn jpeg_without_exif(path: &Path) -> io::Result<Option<(u32, u32)>> {
    let mut file = BufReader::new(fs::File::open(path)?);
    let mut marker = [0; 2];
    if file.read_exact(&mut marker).is_err() || marker != [0xff, 0xd8] {
        return Ok(None);
    }
    let mut dimensions = None;
    while file.read_exact(&mut marker).is_ok() && marker[0] == 0xff {
        if marker[1] == 0xda {
            return Ok(dimensions);
        }
        if matches!(marker[1], 0x00 | 0x01 | 0xd0..=0xd9 | 0xff) {
            break;
        }
        let mut length = [0; 2];
        file.read_exact(&mut length)?;
        let mut remaining = i64::from(u16::from_be_bytes(length)) - 2;
        if remaining < 0 {
            break;
        }
        if marker[1] == 0xe1 && remaining >= 6 {
            let mut id = [0; 6];
            file.read_exact(&mut id)?;
            if &id == b"Exif\0\0" {
                return Ok(None);
            }
            remaining -= 6;
        } else if matches!(marker[1], 0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf)
            && remaining >= 5
        {
            let mut size = [0; 5];
            file.read_exact(&mut size)?;
            let height = u16::from_be_bytes([size[1], size[2]]);
            let width = u16::from_be_bytes([size[3], size[4]]);
            if width > 0 && height > 0 {
                dimensions = Some((width.into(), height.into()));
            }
            remaining -= 5;
        }
        file.seek(SeekFrom::Current(remaining))?;
    }
    Ok(None)
}

fn parse_metadata(stdout: &[u8]) -> PhotoMetadata {
    // Exiv2 may emit camera-specific encodings or malformed EXIF bytes.
    let text = String::from_utf8_lossy(stdout);
    let tags: HashMap<_, _> = text
        .lines()
        .filter_map(|l| {
            let (k, v) = l.split_once(char::is_whitespace)?;
            Some((k, v.trim_matches(|c: char| c.is_whitespace() || c == '\0')))
        })
        .collect();
    let get = |k: &str| tags.get(k).copied().unwrap_or("");
    let date = get("Exif.Photo.DateTimeOriginal");
    let (capture_us, offset_minutes) = capture_time(
        date,
        get("Exif.Photo.SubSecTimeOriginal"),
        get("Exif.Photo.OffsetTimeOriginal"),
    );
    let num = |k: &str| rational(get(k));
    PhotoMetadata {
        camera: format!("{} {}", get("Exif.Image.Make"), get("Exif.Image.Model"))
            .trim()
            .into(),
        lens: get("Exif.Photo.LensModel").into(),
        capture_us,
        offset_minutes,
        exposure: num("Exif.Photo.ExposureTime"),
        aperture: num("Exif.Photo.FNumber"),
        iso: num("Exif.Photo.ISOSpeedRatings"),
        focal_length: num("Exif.Photo.FocalLength"),
        width: num("Exif.Photo.PixelXDimension")
            .or_else(|| num("Exif.Image.ImageWidth"))
            .unwrap_or(0.) as u32,
        height: num("Exif.Photo.PixelYDimension")
            .or_else(|| num("Exif.Image.ImageLength"))
            .unwrap_or(0.) as u32,
        orientation: num("Exif.Image.Orientation").unwrap_or(1.) as u8,
        gps: gps_angle(
            get("Exif.GPSInfo.GPSLatitude"),
            get("Exif.GPSInfo.GPSLatitudeRef"),
            "N",
            "S",
        )
        .zip(gps_angle(
            get("Exif.GPSInfo.GPSLongitude"),
            get("Exif.GPSInfo.GPSLongitudeRef"),
            "E",
            "W",
        ))
        .and_then(|(lat, lon)| Coordinate::new(lat, lon)),
    }
}
fn gps_angle(value: &str, direction: &str, positive: &str, negative: &str) -> Option<f64> {
    let sign = if direction == positive {
        1.
    } else if direction == negative {
        -1.
    } else {
        return None;
    };
    let mut parts = value.split_whitespace();
    let degrees = rational(parts.next()?)?;
    let minutes = rational(parts.next()?)?;
    let seconds = rational(parts.next()?)?;
    (parts.next().is_none()
        && degrees >= 0.
        && (0.0..60.0).contains(&minutes)
        && (0.0..60.0).contains(&seconds))
    .then_some(sign * (degrees + minutes / 60. + seconds / 3600.))
}
fn rational(s: &str) -> Option<f64> {
    if let Some((a, b)) = s.split_once('/') {
        let b = b.parse::<f64>().ok()?;
        if b == 0. {
            None
        } else {
            Some(a.parse::<f64>().ok()? / b)
        }
    } else {
        s.parse().ok()
    }
}
pub fn capture_time(date: &str, subsec: &str, offset: &str) -> (Option<i64>, Option<i32>) {
    let fraction: String = subsec
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .take(6)
        .collect();
    let date = if fraction.is_empty() {
        date.to_owned()
    } else {
        format!("{date}.{fraction}")
    };
    let Ok(time) = NaiveDateTime::parse_from_str(&date, "%Y:%m:%d %H:%M:%S%.f") else {
        return (None, None);
    };
    let offset = offset.parse::<FixedOffset>().ok();
    match offset {
        Some(o) => (
            o.from_local_datetime(&time)
                .single()
                .map(|t| t.timestamp_micros()),
            Some(o.local_minus_utc() / 60),
        ),
        None => (Some(time.and_utc().timestamp_micros()), None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn malformed_exif_strings_are_text() {
        let metadata = parse_metadata(
            b"Exif.Image.Make Nikon\nExif.Image.Model D\xff750\0\nExif.Photo.LensModel 50\xfe mm\n",
        );
        assert_eq!(metadata.camera, "Nikon D\u{fffd}750");
        assert_eq!(metadata.lens, "50\u{fffd} mm");
    }
}
