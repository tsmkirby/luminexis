use super::*;
use std::collections::BTreeSet;

const XMP: &str = "http://ns.adobe.com/xap/1.0/";
const DC: &str = "http://purl.org/dc/elements/1.1/";
const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const LR: &str = "http://ns.adobe.com/lightroom/1.0/";

/// The XML document inside an XMP packet.
///
/// A packet is an `xpacket` processing instruction around the XMP element and
/// may be padded with spaces or NULs to a fixed size: Phase One and Leaf IIQ
/// files carry a 15 KB packet whose XMP element ends after 183 bytes, followed
/// by 15 KB of padding. Parsing the raw bytes makes `roxmltree` reject the
/// packet, which used to abort the whole import. Exiv2 and darktable strip the
/// padding, so this does too.
fn xmp_document(xml: &str) -> &str {
    let xml = xml.trim_matches(|c: char| c.is_whitespace() || c == '\u{0}');
    let body = match xml.find("?>") {
        Some(end) if xml.starts_with("<?xpacket") => &xml[end + 2..],
        _ => xml,
    };
    let body = body.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{0}');
    match body.find("<?xpacket end") {
        Some(end) => body[..end].trim_end_matches(|c: char| c.is_whitespace() || c == '\u{0}'),
        None => body,
    }
}

#[derive(Default, Debug)]
pub struct ImportedXmp {
    pub rating: Option<i8>,
    pub label: Option<String>,
    pub title: Option<String>,
    pub keywords: BTreeSet<String>,
}
impl ImportedXmp {
    pub fn parse(xml: &str) -> Result<Self> {
        let doc = roxmltree::Document::parse(xmp_document(xml))?;
        let scalar = |name| {
            doc.descendants().find_map(|node| {
                node.attribute((XMP, name)).or_else(|| {
                    node.has_tag_name((XMP, name))
                        .then(|| node.text())
                        .flatten()
                })
            })
        };
        let rating = scalar("Rating")
            .and_then(|v| v.trim().parse::<i8>().ok())
            .filter(|v| (-1..=5).contains(v));
        let label = scalar("Label")
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_lowercase);
        let title = doc.descendants().find_map(|node| {
            if let Some(title) = node.attribute((DC, "title")).map(str::trim).filter(|s| !s.is_empty()) {
                return Some(title.to_owned());
            }
            if !node.has_tag_name((DC, "title")) {
                return None;
            }
            let alternatives = || node.descendants().filter(|n| n.has_tag_name((RDF, "li")));
            alternatives()
                .filter(|n| n.attribute(("http://www.w3.org/XML/1998/namespace", "lang")) == Some("x-default"))
                .chain(alternatives())
                .filter_map(|n| n.text())
                .chain(node.text())
                .map(str::trim)
                .find(|s| !s.is_empty())
                .map(str::to_owned)
        });
        let mut keywords = BTreeSet::new();
        for parent in doc.descendants().filter(|p| {
            p.has_tag_name((DC, "subject")) || p.has_tag_name((LR, "hierarchicalSubject"))
        }) {
            for item in parent.descendants().filter(|n| n.has_tag_name((RDF, "li"))) {
                if let Some(text) = item.text().map(str::trim).filter(|s| !s.is_empty()) {
                    keywords.insert(text.to_owned());
                }
            }
        }
        Ok(Self {
            rating,
            label,
            title,
            keywords,
        })
    }
    pub fn sidecar(path: &Path) -> Result<Option<Self>> {
        let mut extended = path.as_os_str().to_owned();
        extended.push(".xmp");
        for sidecar in [PathBuf::from(extended), path.with_extension("xmp")] {
            match fs::read_to_string(sidecar) {
                Ok(xml) => return Ok(Some(Self::parse(&xml)?)),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
        }
        Ok(None)
    }
    pub(crate) fn apply(&self, db: &Connection, id: PhotoId) -> Result<()> {
        if let Some(rating) = self.rating {
            if rating == -1 {
                db.execute("UPDATE photos SET flag=2 WHERE id=?", [id])?;
            } else {
                db.execute("UPDATE photos SET rating=? WHERE id=?", params![rating, id])?;
            }
        }
        if let Some(label) = &self.label {
            db.execute("UPDATE photos SET label=? WHERE id=?", params![label, id])?;
        }
        for keyword in &self.keywords {
            db.execute(
                "INSERT OR IGNORE INTO tags VALUES (?,?)",
                params![id, keyword],
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn padded_xpacket_is_still_read() {
        // Phase One and Leaf IIQ files embed a fixed 15 KB xpacket whose XMP
        // element ends after 183 bytes, then pad with spaces and NULs. Parsing
        // the raw bytes failed and aborted the whole import.
        let body = "<x:xmpmeta xmlns:x='adobe:ns:meta/' x:xmptk='Adobe XMP Core 5.2'>\
                    <rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'>\
                    <rdf:Description rdf:about='' xmlns:xmp='http://ns.adobe.com/xap/1.0/' \
                    xmp:Rating='3' xmp:Label='Green'/></rdf:RDF></x:xmpmeta>";
        let mut packet = String::from(
            "<?xpacket begin='\u{feff}' id='W5M0MpCehiHzreSzNTczkc9d' ?>",
        );
        packet.push_str(body);
        packet.push_str("<?xpacket end='w'?>");
        packet.push_str(&" ".repeat(15_000));
        packet.push('\u{0}');
        let parsed = ImportedXmp::parse(&packet).unwrap();
        assert_eq!(parsed.rating, Some(3));
        assert_eq!(parsed.label.as_deref(), Some("green"));

        // The same packet without the wrapper is a plain XML document.
        let bare = ImportedXmp::parse(body).unwrap();
        assert_eq!(bare.rating, Some(3));
        assert_eq!(bare.label.as_deref(), Some("green"));

        // Trailing NUL padding alone must not fail either.
        let padded = format!("{body}\u{0}\u{0}\u{0}");
        assert_eq!(ImportedXmp::parse(&padded).unwrap().rating, Some(3));
    }
}
