//! Bounded XML parsing. External entities and document types are rejected.

use crate::MAX_FILE_BYTES;

#[derive(Debug)]
pub enum XmlError {
    TooLarge,
    ExternalEntity,
    Parse(String),
}

impl std::fmt::Display for XmlError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooLarge => write!(f, "XML file exceeds the size bound"),
            Self::ExternalEntity => write!(f, "XML external entities are not allowed"),
            Self::Parse(error) => write!(f, "XML parse error: {error}"),
        }
    }
}

impl std::error::Error for XmlError {}

pub fn parse_xml(bytes: &[u8]) -> Result<roxmltree::Document<'_>, XmlError> {
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(XmlError::TooLarge);
    }
    let text = std::str::from_utf8(bytes).map_err(|e| XmlError::Parse(e.to_string()))?;
    let lowered = text.to_ascii_lowercase();
    if lowered.contains("<!doctype") || lowered.contains("<!entity") {
        return Err(XmlError::ExternalEntity);
    }
    roxmltree::Document::parse(text).map_err(|e| XmlError::Parse(e.to_string()))
}

pub fn attr<'a>(node: roxmltree::Node<'a, 'a>, local: &str) -> Option<&'a str> {
    node.attributes()
        .find(|attr| attr.name() == local)
        .map(|attr| attr.value())
        .filter(|value| !value.is_empty())
}

pub fn child_text<'a>(node: roxmltree::Node<'a, 'a>, local: &str) -> Option<&'a str> {
    node.children()
        .find(|child| child.is_element() && child.tag_name().name() == local)
        .and_then(|child| child.text())
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

pub fn find_attr<'a>(doc: &'a roxmltree::Document<'a>, local: &str) -> Option<&'a str> {
    doc.descendants().find_map(|node| attr(node, local).or_else(|| child_text(node, local)))
}
