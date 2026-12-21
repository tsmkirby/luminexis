use super::*;
use chrono::{FixedOffset, NaiveDateTime, TimeZone};
use std::os::windows::process::CommandExt;
use std::{
    collections::HashMap,
    process::{Command, Output},
};

pub trait MetadataReader {
    fn read(&self, path: &Path) -> Result<PhotoMetadata>;
    fn xmp(&self, _: &Path) -> Result<Option<ImportedXmp>> {
        Ok(None)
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
        Ok(Command::new(&self.executable)
            .args(args)
            .arg(path)
            .creation_flags(0x08000000)
            .output()?)
    }
    pub fn embedded_preview(&self, path: &Path) -> Result<Option<image::DynamicImage>> {
        self.preview_in(path, 1024, &std::env::temp_dir())
    }
    pub(crate) fn preview_in(
        &self,
        path: &Path,
        edge: u32,
        scratch_dir: &Path,
    ) -> Result<Option<image::DynamicImage>> {
        let out = self.run(&["-pp"], path)?;
        let listing = String::from_utf8_lossy(&out.stdout);
        let mut numbers: Vec<(usize, u32)> = listing
            .lines()
            .filter_map(|line| {
                let (number, rest) = line
                    .strip_prefix("Preview ")?
                    .split_once(": image/jpeg, ")?;
                let dimensions = rest.split_whitespace().next()?;
                let (w, h) = dimensions.split_once('x')?;
                Some((
                    number.parse().ok()?,
                    w.parse::<u32>().ok()?.max(h.parse().ok()?),
                ))
            })
            .collect();
        // Prefer the smallest preview that fills the requested box, else the largest available.
        numbers.sort_by_key(|&(n, size)| {
            (
                size < edge,
                if size >= edge { size } else { u32::MAX - size },
                n,
            )
        });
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
        for (n, _) in numbers {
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
}
impl MetadataReader for Exiv2 {
    fn xmp(&self, path: &Path) -> Result<Option<ImportedXmp>> {
        let out = self.run(&["-pX"], path)?;
        if !out.status.success() || out.stdout.is_empty() {
            return Ok(None);
        }
        Ok(Some(ImportedXmp::parse(&String::from_utf8_lossy(
            &out.stdout,
        ))?))
    }

    fn read(&self, path: &Path) -> Result<PhotoMetadata> {
        let out = self.run(&["-PEkv"], path)?;
        let mut m = parse_metadata(&out.stdout);
        if m.width == 0 || m.height == 0 {
            if let Ok((w, h)) = image::image_dimensions(path) {
                m.width = w;
                m.height = h;
            }
        }
        if !out.status.success() && m.width == 0 {
            return Err(format!(
                "Exiv2 could not read {}: {}",
                path.display(),
                String::from_utf8_lossy(&out.stderr)
            )
            .into());
        }
        Ok(m)
    }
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
        gps: gps_angle(get("Exif.GPSInfo.GPSLatitude"), get("Exif.GPSInfo.GPSLatitudeRef"), "N", "S")
            .zip(gps_angle(get("Exif.GPSInfo.GPSLongitude"), get("Exif.GPSInfo.GPSLongitudeRef"), "E", "W"))
            .and_then(|(lat, lon)| Coordinate::new(lat, lon)),
    }
}
fn gps_angle(value: &str, direction: &str, positive: &str, negative: &str) -> Option<f64> {
    let sign = if direction == positive { 1. } else if direction == negative { -1. } else { return None };
    let mut parts = value.split_whitespace();
    let degrees = rational(parts.next()?)?;
    let minutes = rational(parts.next()?)?;
    let seconds = rational(parts.next()?)?;
    (parts.next().is_none() && degrees >= 0. && (0.0..60.0).contains(&minutes)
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
