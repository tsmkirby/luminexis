use super::{MetadataMode, Result, Settings};
use chrono::{DateTime, Utc};
use lx_library::{Flag, PhotoMetadata};
use std::{fmt::Write, fs, path::Path};

#[derive(Clone, Debug, Default)]
pub struct Metadata {
    pub photo: PhotoMetadata,
    pub rating: Option<i8>,
    pub label: Option<String>,
    pub keywords: Vec<String>,
    pub creator: String,
    pub copyright: String,
    pub contact: String,
    pub gps: Option<(f64, f64)>,
    pub gps_override: bool,
    pub people: Vec<String>,
    pub history_xmp: Option<String>,
}

impl Metadata {
    pub fn from_catalogue(
        catalogue: &lx_library::Catalogue,
        photo: &lx_library::Photo,
        preferences: &super::Preferences,
    ) -> Result<Self> {
        Ok(Self {
            photo: photo.file.metadata.clone(),
            rating: Some(if photo.decision.flag == Flag::Reject {
                -1
            } else {
                photo.decision.rating as i8
            }),
            label: photo.decision.label.clone(),
            keywords: catalogue.tags(photo.id)?,
            creator: preferences.creator.clone(),
            copyright: preferences.copyright.clone(),
            contact: preferences.contact.clone(),
            gps: photo
                .file
                .metadata
                .gps
                .map(|gps| (gps.latitude(), gps.longitude())),
            gps_override: photo.gps_override,
            ..Self::default()
        })
    }

    pub(crate) fn capture_time(&self) -> Option<DateTime<Utc>> {
        let offset = i64::from(self.photo.offset_minutes.unwrap_or_default()) * 60_000_000;
        DateTime::from_timestamp_micros(self.photo.capture_us?.checked_add(offset)?)
    }

    pub(crate) fn xmp(&self, settings: &Settings, source: &Path) -> Option<String> {
        if settings.metadata == MetadataMode::None {
            return None;
        }
        if settings.metadata == MetadataMode::All {
            let mut sidecar_path = source.as_os_str().to_os_string();
            sidecar_path.push(".xmp");
            let sidecar = self
                .history_xmp
                .clone()
                .filter(|packet| packet.contains("<x:xmpmeta") || packet.contains("<rdf:RDF"))
                .or_else(|| {
                    fs::read_to_string(&sidecar_path).ok().filter(|packet| {
                        packet.contains("<x:xmpmeta") || packet.contains("<rdf:RDF")
                    })
                });
            let embedded = lx_exiv2::read::xmp_packet(source)
                .ok()
                .flatten()
                .flatten()
                .filter(|packet| packet.contains("<x:xmpmeta") || packet.contains("<rdf:RDF"));
            if let Some(packet) = merge_xmp(embedded, sidecar, source, self.rating) {
                return Some(packet);
            }
        }
        let mut xmp = String::from(concat!(
            "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">",
            "<rdf:Description rdf:about=\"\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\" ",
            "xmlns:tiff=\"http://ns.adobe.com/tiff/1.0/\" xmlns:exif=\"http://ns.adobe.com/exif/1.0/\" ",
            "xmlns:aux=\"http://ns.adobe.com/exif/1.0/aux/\" xmlns:Iptc4xmpCore=\"http://iptc.org/std/Iptc4xmpCore/1.0/xmlns/\" ",
            "xmlns:Iptc4xmpExt=\"http://iptc.org/std/Iptc4xmpExt/2008-02-29/\" ",
            "xmlns:xmpMM=\"http://ns.adobe.com/xap/1.0/mm/\">",
        ));
        if !self.creator.is_empty() {
            list(&mut xmp, "dc:creator", "Seq", [&self.creator]);
        }
        if !self.copyright.is_empty() {
            let _ = write!(
                xmp,
                "<dc:rights><rdf:Alt><rdf:li xml:lang=\"x-default\">{}</rdf:li></rdf:Alt></dc:rights>",
                xml(&self.copyright)
            );
        }
        if !self.contact.is_empty() {
            xmp.push_str("<Iptc4xmpCore:CreatorContactInfo rdf:parseType=\"Resource\">");
            value(&mut xmp, "Iptc4xmpCore:CiEmailWork", &self.contact);
            xmp.push_str("</Iptc4xmpCore:CreatorContactInfo>");
        }
        if settings.metadata == MetadataMode::All {
            if let Some(name) = source.file_name() {
                value(&mut xmp, "xmpMM:DerivedFrom", &name.to_string_lossy());
            }
            if let Some(rating) = self.rating {
                value(&mut xmp, "xmp:Rating", &rating.to_string());
            }
            if let Some(label) = &self.label {
                value(&mut xmp, "xmp:Label", label);
            }
            if !self.keywords.is_empty() {
                list(&mut xmp, "dc:subject", "Bag", &self.keywords);
            }
            value(&mut xmp, "tiff:Model", &self.photo.camera);
            value(&mut xmp, "aux:Lens", &self.photo.lens);
            for (key, number) in [
                ("exif:ExposureTime", self.photo.exposure),
                ("exif:FNumber", self.photo.aperture),
                ("exif:FocalLength", self.photo.focal_length),
            ] {
                if let Some(number) = number.filter(|n| n.is_finite() && *n > 0.0) {
                    value(
                        &mut xmp,
                        key,
                        &format!("{}/1000000", (number * 1_000_000.0).round() as u64),
                    );
                }
            }
            if let Some(iso) = self.photo.iso.filter(|n| n.is_finite() && *n > 0.0) {
                list(
                    &mut xmp,
                    "exif:ISOSpeedRatings",
                    "Seq",
                    [&(iso.round() as u64).to_string()],
                );
            }
            if let Some(date) = self.capture_time() {
                let local = date.naive_utc().format("%Y-%m-%dT%H:%M:%S");
                let offset = self
                    .photo
                    .offset_minutes
                    .and_then(|m| chrono::FixedOffset::east_opt(m.checked_mul(60)?));
                let date = match offset {
                    Some(offset) => format!("{local}{offset}"),
                    None => local.to_string(),
                };
                value(&mut xmp, "exif:DateTimeOriginal", &date);
            }
            if !settings.strip_gps {
                if let Some((lat, lon)) = self
                    .gps
                    .filter(|(lat, lon)| lat.abs() <= 90.0 && lon.abs() <= 180.0)
                {
                    value(&mut xmp, "exif:GPSLatitude", &coordinate(lat, 'N', 'S'));
                    value(&mut xmp, "exif:GPSLongitude", &coordinate(lon, 'E', 'W'));
                }
            }
            if !settings.strip_people && !self.people.is_empty() {
                list(&mut xmp, "Iptc4xmpExt:PersonInImage", "Bag", &self.people);
            }
        }
        xmp.push_str("</rdf:Description></rdf:RDF></x:xmpmeta>");
        Some(xmp)
    }

    pub(crate) fn ascii_tags(&self, mode: MetadataMode) -> Vec<(u16, &str)> {
        let mut tags = Vec::new();
        if mode != MetadataMode::None {
            tags.extend([
                (315, self.creator.as_str()),
                (33432, self.copyright.as_str()),
            ]);
        }
        if mode == MetadataMode::All {
            tags.push((272, &self.photo.camera));
        }
        tags.retain(|(_, text)| !text.is_empty() && text.bytes().all(|b| (32..127).contains(&b)));
        tags
    }

    /// Build a small TIFF IFD for EXIF containers from known fields. Original EXIF
    /// blobs can carry thumbnails and private maker notes, so they are never copied.
    pub(crate) fn exif(&self, mode: MetadataMode) -> Option<Vec<u8>> {
        let mut entries = self.ascii_tags(mode);
        if entries.is_empty() {
            return None;
        }
        entries.sort_by_key(|&(tag, _)| tag);
        let mut data = b"II\x2a\x00\x08\x00\x00\x00".to_vec();
        data.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        let mut values = Vec::new();
        let offset = data.len() + entries.len() * 12 + 4;
        for (tag, text) in entries {
            let count = text.len() + 1;
            data.extend_from_slice(&tag.to_le_bytes());
            data.extend_from_slice(&2u16.to_le_bytes());
            data.extend_from_slice(&(count as u32).to_le_bytes());
            if count <= 4 {
                let mut inline = [0; 4];
                inline[..text.len()].copy_from_slice(text.as_bytes());
                data.extend_from_slice(&inline);
            } else {
                data.extend_from_slice(&((offset + values.len()) as u32).to_le_bytes());
                values.extend_from_slice(text.as_bytes());
                values.push(0);
                if values.len() % 2 != 0 {
                    values.push(0);
                }
            }
        }
        data.extend_from_slice(&[0; 4]);
        data.extend_from_slice(&values);
        Some(data)
    }
}

fn xml(text: &str) -> String {
    let mut escaped = String::new();
    for c in text.chars() {
        match c {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '\t' | '\r' | '\n' => escaped.push(c),
            '\u{fffe}' | '\u{ffff}' => (),
            c if !c.is_control() => escaped.push(c),
            _ => (),
        }
    }
    escaped
}

fn value(xmp: &mut String, key: &str, text: &str) {
    if !text.is_empty() {
        let _ = write!(xmp, "<{key}>{}</{key}>", xml(text));
    }
}

fn list<'a>(xmp: &mut String, key: &str, kind: &str, values: impl IntoIterator<Item = &'a String>) {
    let _ = write!(xmp, "<{key}><rdf:{kind}>");
    for text in values {
        value(xmp, "rdf:li", text);
    }
    let _ = write!(xmp, "</rdf:{kind}></{key}>");
}

fn merge_xmp(
    embedded: Option<String>,
    sidecar: Option<String>,
    source: &Path,
    rating: Option<i8>,
) -> Option<String> {
    let packet = match (embedded, sidecar) {
        (Some(embedded), Some(sidecar)) => {
            let source_inner = rdf_inner(&embedded)?;
            let sidecar_inner = rdf_inner(&sidecar)?;
            format!(
                "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">{source_inner}{sidecar_inner}</rdf:RDF></x:xmpmeta>"
            )
        }
        (Some(embedded), None) => embedded,
        (None, Some(sidecar)) => sidecar,
        (None, None) => return None,
    };
    let packet = if packet.contains("darktable:iop_order_version") {
        packet
    } else {
        packet.replacen(
            "</rdf:RDF>",
            "<rdf:Description rdf:about=\"\" xmlns:darktable=\"http://darktable.sf.net/\" darktable:iop_order_version=\"4\" darktable:auto_presets_applied=\"1\"><darktable:masks_history><rdf:Seq/></darktable:masks_history></rdf:Description></rdf:RDF>",
            1,
        )
    };
    let packet = if packet.contains("xmp:Rating") {
        packet
    } else {
        let rating = rating.unwrap_or(1);
        packet.replacen(
            "</rdf:RDF>",
            &format!(
                "<rdf:Description rdf:about=\"\" xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\" xmp:Rating=\"{rating}\"/> </rdf:RDF>"
            ),
            1,
        )
    };
    if packet.contains("xmpMM:DerivedFrom") || packet.contains("DerivedFrom>") {
        Some(packet)
    } else if let Some(name) = source.file_name() {
        let derived = xml(&name.to_string_lossy());
        Some(packet.replacen(
            "</rdf:RDF>",
            &format!(
                "<rdf:Description rdf:about=\"\" xmlns:xmpMM=\"http://ns.adobe.com/xap/1.0/mm/\"><xmpMM:DerivedFrom>{derived}</xmpMM:DerivedFrom></rdf:Description></rdf:RDF>"
            ),
            1,
        ))
    } else {
        Some(packet)
    }
}

fn rdf_inner(packet: &str) -> Option<&str> {
    let start = packet.find("<rdf:RDF")?;
    let start = packet[start..].find('>')? + start + 1;
    let end = packet.rfind("</rdf:RDF>")?;
    (start <= end).then_some(&packet[start..end])
}

fn coordinate(degrees: f64, positive: char, negative: char) -> String {
    let direction = if degrees.is_sign_negative() {
        negative
    } else {
        positive
    };
    let magnitude = degrees.abs();
    format!(
        "{},{:.8}{direction}",
        magnitude.trunc(),
        magnitude.fract() * 60.0
    )
}
