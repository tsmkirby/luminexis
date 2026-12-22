use super::*;
use chrono::DateTime;

#[derive(Clone, Debug)]
pub struct ImportNaming {
    pub folders: String,
    pub filename: String,
}

impl Default for ImportNaming {
    fn default() -> Self {
        Self {
            folders: "{year}/{year}-{month}-{day}".into(),
            filename: "{name}.{ext}".into(),
        }
    }
}

fn safe_value(value: &str) -> String {
    value
        .chars()
        .map(|c| {
            if c.is_control() || r#"<>:"/\|?*"#.contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect()
}

fn component(value: &str) -> Result<()> {
    let stem = value
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    let device = matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || (stem.starts_with("COM") || stem.starts_with("LPT"))
        && stem[3..].chars().count() == 1
        && "123456789¹²³".contains(&stem[3..]);
    if value.is_empty()
        || value.ends_with(['.', ' '])
        || safe_value(value) != value
        || device
        || value.encode_utf16().count() > 255
    {
        return Err(format!("Invalid destination name: {value:?}").into());
    }
    Ok(())
}

fn date_format(token: &str) -> Option<&'static str> {
    Some(match token {
        "YEAR" | "EXIF.YEAR" | "EXIF_YEAR" | "EXIF.DATE.LONG_YEAR" => "%Y",
        "MONTH" | "EXIF.MONTH" | "EXIF_MONTH" | "EXIF.DATE.MONTH" => "%m",
        "DAY" | "EXIF.DAY" | "EXIF_DAY" | "EXIF.DATE.DAY" => "%d",
        "HOUR" | "EXIF.HOUR" | "EXIF_HOUR" | "EXIF.DATE.HOUR" => "%H",
        "MINUTE" | "EXIF.MINUTE" | "EXIF_MINUTE" | "EXIF.DATE.MINUTE" => "%M",
        "SECOND" | "EXIF.SECOND" | "EXIF_SECOND" | "EXIF.DATE.SECOND" => "%S",
        _ => return None,
    })
}

fn sequence_name(token: &str, sequence: usize) -> Result<String> {
    let (width, start) = if token.is_empty() {
        (4, 1)
    } else if let Some(args) = token.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        let (width, start) = args.split_once(',').unwrap_or((args, "1"));
        (width.parse()?, start.parse::<usize>()?)
    } else {
        (token.parse()?, 1)
    };
    if !(1..=18).contains(&width) || start == 0 {
        return Err("Sequence needs 1–18 digits and a positive starting value".into());
    }
    let number = sequence.checked_add(start - 1).ok_or("Sequence overflow")?;
    Ok(format!("{number:0width$}"))
}

fn expand(pattern: &str, file: &ImportFile, sequence: usize) -> Result<String> {
    let time = DateTime::from_timestamp_micros(
        file.capture_wall()
            .unwrap_or(file.mtime_ns.div_euclid(1000)),
    );
    let original = file.path.file_stem().unwrap_or_default().to_string_lossy();
    let ext = file.path.extension().unwrap_or_default().to_string_lossy();
    let mut out = String::new();
    let mut rest = pattern;
    while let Some(pos) = rest.find(['{', '$', '}']) {
        out.push_str(&rest[..pos]);
        rest = &rest[pos..];
        let (after, end) = if let Some(s) = rest.strip_prefix('{') {
            (s, '}')
        } else if let Some(s) = rest.strip_prefix("$(") {
            (s, ')')
        } else if let Some(s) = rest.strip_prefix('$') {
            out.push('$');
            rest = s;
            continue;
        } else {
            return Err("Unmatched } in import template".into());
        };
        let (name, tail) = after.split_once(end).ok_or("Unclosed import variable")?;
        let token = name.to_ascii_uppercase();
        let value = match token.as_str() {
            "NAME" | "FILE.NAME" | "FILE_NAME" | "IMAGE.BASENAME" => safe_value(&original),
            "EXT" | "FILE.EXTENSION" | "FILE_EXTENSION" => safe_value(&ext),
            "CAMERA" | "EXIF.MODEL" | "EXIF_MODEL" => {
                if file.metadata.camera.is_empty() {
                    "Unknown camera".into()
                } else {
                    safe_value(&file.metadata.camera)
                }
            }
            "SEQUENCE" | "SEQ" => sequence_name("", sequence)?,
            _ if token.starts_with("SEQUENCE") => {
                sequence_name(&token["SEQUENCE".len()..], sequence)?
            }
            _ => {
                let format =
                    date_format(&token).ok_or_else(|| format!("Unknown import variable {name}"))?;
                time.as_ref()
                    .ok_or("No usable capture or modified time")?
                    .format(format)
                    .to_string()
            }
        };
        out.push_str(&value);
        rest = tail;
    }
    out.push_str(rest);
    Ok(out)
}

impl ImportNaming {
    pub fn relative(&self, file: &ImportFile, sequence: usize) -> Result<PathBuf> {
        let mut path = PathBuf::new();
        if !self.folders.is_empty() {
            let folders = expand(&self.folders, file, sequence)?;
            for part in folders.split(['/', '\\']) {
                component(part)?;
                path.push(part);
            }
        }
        let filename = expand(&self.filename, file, sequence)?;
        component(&filename)?;
        if !Path::new(&filename)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case(file.path.extension().unwrap_or_default()))
        {
            return Err("Keep the original extension in the filename template with {ext}".into());
        }
        path.push(filename);
        Ok(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> ImportFile {
        ImportFile {
            path: PathBuf::from("IMG_0001.CR3"),
            root: PathBuf::new(),
            protected_volume: None,
            size: 0,
            mtime_ns: 0,
            imported: false,
            metadata: PhotoMetadata {
                capture_us: Some(1_000_000),
                offset_minutes: Some(-60),
                camera: "Camera:One/Two".into(),
                ..Default::default()
            },
        }
    }

    #[test]
    fn expands_capture_wall_clock_and_darktable_variables() {
        let file = sample();
        let naming = ImportNaming {
            folders: "$(EXIF.YEAR)/{year}-{month}-{day}".into(),
            filename: "$(FILE_NAME)_$(EXIF_HOUR){minute}{second}_$(SEQUENCE[3,8])_{camera}.$(FILE.EXTENSION)".into(),
        };
        assert_eq!(
            naming.relative(&file, 2).unwrap(),
            PathBuf::from("1969/1969-12-31/IMG_0001_230001_009_Camera_One_Two.CR3")
        );
        let mut undated = file;
        undated.metadata.capture_us = None;
        assert_eq!(
            ImportNaming::default().relative(&undated, 1).unwrap(),
            PathBuf::from("1970/1970-01-01/IMG_0001.CR3")
        );
    }

    #[test]
    fn rejects_escaping_paths_invalid_variables_and_changed_extension() {
        let file = sample();
        for folder in [
            "../photos",
            "/absolute",
            "c:\\absolute",
            "photos//nested",
            "NUL",
            "a\0b",
        ] {
            let naming = ImportNaming {
                folders: folder.into(),
                ..Default::default()
            };
            assert!(naming.relative(&file, 1).is_err(), "{folder}");
        }
        for filename in [
            "{missing}.{ext}",
            "{name}.{ext",
            "$(SEQUENCE[90]).{ext}",
            "other.jpg",
            "COM1.{ext}",
            "device:stream.{ext}",
        ] {
            let naming = ImportNaming {
                filename: filename.into(),
                ..Default::default()
            };
            assert!(naming.relative(&file, 1).is_err(), "{filename}");
        }
    }
}
