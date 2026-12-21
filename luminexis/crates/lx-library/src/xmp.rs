use super::*;
use std::collections::BTreeSet;

const XMP: &str = "http://ns.adobe.com/xap/1.0/";
const DC: &str = "http://purl.org/dc/elements/1.1/";
const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const LR: &str = "http://ns.adobe.com/lightroom/1.0/";

#[derive(Default, Debug)]
pub struct ImportedXmp {
    pub rating: Option<i8>,
    pub label: Option<String>,
    pub title: Option<String>,
    pub keywords: BTreeSet<String>,
}
impl ImportedXmp {
    pub fn parse(xml: &str) -> Result<Self> {
        let doc = roxmltree::Document::parse(xml)?;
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
