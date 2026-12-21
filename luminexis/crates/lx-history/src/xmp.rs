use std::{collections::BTreeMap, io::Read};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use flate2::read::ZlibDecoder;
use roxmltree::{Document, Node};

use crate::{
    HistoryError, Instance, IopOrder, MaskSnapshot, OrderVersion, Result, StoredForm,
    registry::decode_hex,
};

const DT: &str = "http://darktable.sf.net/";
const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const MAX_BLOB: usize = 64 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportedRow {
    pub instance: Instance,
    pub version: i32,
    pub enabled: bool,
    pub params: Vec<u8>,
    pub blend_version: i32,
    pub blend: Vec<u8>,
    pub instance_name: String,
    pub hand_edited: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportedHistory {
    pub rows: Vec<ImportedRow>,
    pub history_end: usize,
    pub order: IopOrder,
    pub auto_presets_applied: bool,
    pub masks_history: Vec<MaskSnapshot>,
}

fn property<'a>(node: Node<'a, '_>, name: &str) -> Option<&'a str> {
    node.attribute((DT, name)).or_else(|| {
        node.children()
            .find(|child| child.has_tag_name((DT, name)))
            .map(|child| child.text().unwrap_or(""))
    })
}

fn integer(node: Node<'_, '_>, name: &str, default: i32) -> Result<i32> {
    property(node, name).map_or(Ok(default), |value| {
        value
            .parse()
            .map_err(|_| HistoryError::InvalidXmp(name.into()))
    })
}

fn blob(value: &str) -> Result<Vec<u8>> {
    if let Some(encoded) = value.strip_prefix("gz") {
        let (factor, body) = encoded
            .split_at_checked(2)
            .ok_or(HistoryError::InvalidBlob)?;
        if !factor.as_bytes().iter().all(u8::is_ascii_digit) || body.len() > 2 * MAX_BLOB {
            return Err(HistoryError::InvalidBlob);
        }
        let compact: String = body.chars().filter(|c| !c.is_ascii_whitespace()).collect();
        let bytes = STANDARD
            .decode(compact)
            .map_err(|_| HistoryError::InvalidBlob)?;
        let mut result = Vec::new();
        ZlibDecoder::new(bytes.as_slice())
            .take(MAX_BLOB as u64 + 1)
            .read_to_end(&mut result)
            .map_err(|_| HistoryError::InvalidBlob)?;
        if result.len() > MAX_BLOB {
            return Err(HistoryError::InvalidBlob);
        }
        Ok(result)
    } else {
        if value.len() > 2 * MAX_BLOB {
            return Err(HistoryError::InvalidBlob);
        }
        decode_hex(value)
    }
}

fn sequence<'a, 'input>(
    description: Node<'a, 'input>,
    name: &str,
) -> Result<Option<Node<'a, 'input>>> {
    description
        .children()
        .find(|node| node.has_tag_name((DT, name)))
        .map(|field| {
            field
                .children()
                .find(|node| node.has_tag_name((RDF, "Seq")))
                .ok_or_else(|| HistoryError::InvalidXmp(format!("{name} has no RDF sequence")))
        })
        .transpose()
}

fn records<'a, 'input>(sequence: Node<'a, 'input>) -> impl Iterator<Item = Node<'a, 'input>> {
    sequence
        .children()
        .filter(|node| node.has_tag_name((RDF, "li")))
        .map(|li| {
            li.children()
                .find(|node| node.has_tag_name((RDF, "Description")))
                .unwrap_or(li)
        })
}

fn read_forms(description: Node<'_, '_>, numbers: &[i32]) -> Result<Vec<MaskSnapshot>> {
    let mut snapshots = BTreeMap::<usize, Vec<StoredForm>>::new();
    if let Some(sequence) = sequence(description, "masks_history")? {
        for record in records(sequence) {
            let number = integer(record, "mask_num", -1)?;
            let Some(row) = numbers.iter().position(|&n| n == number) else {
                continue;
            };
            let id = integer(record, "mask_id", -1)?;
            let kind = integer(record, "mask_type", 0)? as u32;
            let version = integer(record, "mask_version", 0)?;
            let point_count = usize::try_from(integer(record, "mask_nb", -1)?)
                .map_err(|_| HistoryError::InvalidBlob)?;
            let points = blob(property(record, "mask_points").unwrap_or(""))?;
            let source = blob(property(record, "mask_src").unwrap_or(""))?
                .try_into()
                .map_err(|_| HistoryError::InvalidBlob)?;
            snapshots.entry(row).or_default().push(StoredForm {
                id,
                kind,
                name: property(record, "mask_name").unwrap_or("").into(),
                version,
                point_count,
                points,
                source,
            });
        }
    }
    Ok(snapshots
        .into_iter()
        .map(|(row, forms)| MaskSnapshot { row, forms })
        .collect())
}

/// Parse version 4/5 sidecars, including their stored form snapshots.
pub fn read_xmp(xml: &str) -> Result<ImportedHistory> {
    let doc = Document::parse(xml).map_err(|error| HistoryError::InvalidXmp(error.to_string()))?;
    let description = doc
        .descendants()
        .find(|node| {
            node.has_tag_name((RDF, "Description")) && property(*node, "xmp_version").is_some()
        })
        .ok_or_else(|| HistoryError::InvalidXmp("missing darktable xmp_version".into()))?;
    let version = integer(description, "xmp_version", 0)?;
    if !(4..=5).contains(&version) {
        return Err(HistoryError::UnsupportedVersion {
            operation: "XMP".into(),
            version,
        });
    }
    let order = if let Some(text) = property(description, "iop_order_list") {
        let mut order = IopOrder::from_text(text)?;
        order.migrate_missing();
        order
    } else {
        IopOrder::builtin(OrderVersion::try_from(integer(
            description,
            "iop_order_version",
            1,
        )?)?)?
    };
    let mut numbered = Vec::new();
    if let Some(seq) = sequence(description, "history")? {
        for (index, source) in records(seq).enumerate() {
            let op = property(source, "operation")
                .ok_or_else(|| HistoryError::InvalidXmp("history operation".into()))?;
            let priority = integer(source, "multi_priority", 0)?;
            let params = property(source, "params")
                .ok_or_else(|| HistoryError::InvalidXmp("history params".into()))?;
            let modversion = integer(source, "modversion", 0)?;
            if priority < 0 || modversion == 0 || op.is_empty() {
                return Err(HistoryError::InvalidXmp(
                    "history instance or version".into(),
                ));
            }
            numbered.push((
                integer(source, "num", index as i32)?,
                ImportedRow {
                    instance: Instance::new(op, priority),
                    version: modversion,
                    enabled: integer(source, "enabled", 0)? == 1,
                    params: blob(params)?,
                    blend_version: integer(source, "blendop_version", 1)?,
                    blend: blob(property(source, "blendop_params").unwrap_or(""))?,
                    instance_name: property(source, "multi_name").unwrap_or("").into(),
                    hand_edited: integer(source, "multi_name_hand_edited", 0)? == 1,
                },
            ));
        }
    }
    numbered.sort_by_key(|(number, _)| *number);
    let history_end = integer(description, "history_end", numbered.len() as i32)?
        .max(0)
        .min(numbered.len() as i32) as usize;
    let auto_presets_applied =
        history_end > 0 && integer(description, "auto_presets_applied", 0)? > 0;
    let numbers: Vec<_> = numbered.iter().map(|(number, _)| *number).collect();
    let masks_history = read_forms(description, &numbers)?;
    Ok(ImportedHistory {
        rows: numbered.into_iter().map(|(_, row)| row).collect(),
        history_end,
        order,
        auto_presets_applied,
        masks_history,
    })
}
