use std::{collections::BTreeMap, sync::LazyLock};

use crate::{HistoryError, Result};

pub const BLEND_VERSION: i32 = 14;
pub const BLEND_SIZE: usize = 420;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NumberKind {
    Float,
    Double,
    Int,
    ByteBool,
}

#[derive(Clone, Debug)]
pub struct NumericField {
    pub name: &'static str,
    pub description: String,
    pub offset: usize,
    pub kind: NumberKind,
}

impl NumericField {
    pub(crate) fn read(&self, data: &[u8]) -> f64 {
        let bytes = &data[self.offset..];
        match self.kind {
            NumberKind::Float => f32::from_le_bytes(bytes[..4].try_into().unwrap()) as f64,
            NumberKind::Double => f64::from_le_bytes(bytes[..8].try_into().unwrap()),
            NumberKind::Int => i32::from_le_bytes(bytes[..4].try_into().unwrap()) as f64,
            NumberKind::ByteBool => bytes[0] as f64,
        }
    }

    pub(crate) fn write(&self, data: &mut [u8], value: f64) -> Result<()> {
        let bytes = &mut data[self.offset..];
        match self.kind {
            NumberKind::Float => bytes[..4].copy_from_slice(&(value as f32).to_le_bytes()),
            NumberKind::Double => bytes[..8].copy_from_slice(&value.to_le_bytes()),
            NumberKind::Int => {
                let value = value.trunc();
                if !(i32::MIN as f64..=i32::MAX as f64).contains(&value) {
                    return Err(HistoryError::IntegerOutOfRange);
                }
                bytes[..4].copy_from_slice(&(value as i32).to_le_bytes());
            }
            NumberKind::ByteBool => bytes[0] = u8::from(value != 0.0),
        }
        Ok(())
    }
}

#[derive(Debug)]
pub struct Module {
    pub operation: &'static str,
    pub version: i32,
    pub flags: u32,
    pub reloads_defaults: bool,
    pub fields: Vec<NumericField>,
    pub(crate) baseline: ModuleDefaults,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModuleDefaults {
    pub params: Vec<u8>,
    pub blend: Vec<u8>,
    pub enabled: bool,
    pub hide_enable_button: bool,
}

impl Module {
    pub fn allows_multiple_instances(&self) -> bool {
        self.flags & (1 << 7) == 0
    }

    pub fn records_history(&self) -> bool {
        self.flags & (1 << 9) == 0
    }

    pub fn params_size(&self) -> usize {
        self.baseline.params.len()
    }

    pub fn numeric_field(&self, name: &str) -> Option<NumericField> {
        if let Some(field) = self.fields.iter().find(|field| field.name == name) {
            return Some(field.clone());
        }
        // Generated introspection describes scalar array elements by their first slot.
        if let Some((array, index)) = name
            .strip_suffix(']')
            .and_then(|name| name.rsplit_once('['))
        {
            let index: usize = index.parse().ok()?;
            if let Some((start, length)) = array_layout(self.operation, array)
                && index < length
            {
                let mut field = self
                    .fields
                    .iter()
                    .find(|field| field.offset == start)?
                    .clone();
                field.offset += 4 * index;
                return Some(field);
            }
        }
        self.fields
            .iter()
            .find(|field| {
                field.name.eq_ignore_ascii_case(name)
                    || (!field.description.is_empty()
                        && field.description.eq_ignore_ascii_case(name))
            })
            .cloned()
    }
}

fn array_layout(op: &str, name: &str) -> Option<(usize, usize)> {
    let offset = match (op, name) {
        ("channelmixerrgb", "red") => 0,
        ("channelmixerrgb", "green") => 16,
        ("channelmixerrgb", "blue") => 32,
        ("channelmixerrgb", "saturation") => 48,
        ("channelmixerrgb", "lightness") => 64,
        ("channelmixerrgb", "grey") => 80,
        _ => return None,
    };
    Some((offset, 4))
}

pub fn modules() -> &'static BTreeMap<&'static str, Module> {
    &MODULES
}

static MODULES: LazyLock<BTreeMap<&'static str, Module>> = LazyLock::new(|| {
    let source = include_str!("../data/registry.tsv");
    let blends: Vec<_> = source
        .lines()
        .filter_map(|line| line.strip_prefix("B\t"))
        .map(decode_sparse)
        .collect();
    let mut modules = BTreeMap::new();
    for line in source.lines() {
        let cells: Vec<_> = line.split('\t').collect();
        match cells.as_slice() {
            [
                "M",
                operation,
                version,
                flags,
                "0",
                enabled,
                hide,
                reload,
                params,
                blend,
            ] => {
                modules.insert(
                    *operation,
                    Module {
                        operation,
                        version: version.parse().unwrap(),
                        flags: flags.parse().unwrap(),
                        reloads_defaults: *reload == "1",
                        fields: Vec::new(),
                        baseline: ModuleDefaults {
                            params: decode_sparse(params),
                            blend: blends[blend.parse::<usize>().unwrap()].clone(),
                            enabled: *enabled == "1",
                            hide_enable_button: *hide == "1",
                        },
                    },
                );
            }
            ["F", operation, name, kind, offset, description] => {
                let kind = match *kind {
                    "f32" => NumberKind::Float,
                    "f64" => NumberKind::Double,
                    "i32" => NumberKind::Int,
                    "b8" => NumberKind::ByteBool,
                    _ => unreachable!("invalid registry field type"),
                };
                modules
                    .get_mut(operation)
                    .unwrap()
                    .fields
                    .push(NumericField {
                        name,
                        kind,
                        offset: offset.parse().unwrap(),
                        description: String::from_utf8(decode_hex(description).unwrap()).unwrap(),
                    });
            }
            _ => {}
        }
    }
    modules
});

pub(crate) fn decode_hex(s: &str) -> Result<Vec<u8>> {
    if !s.is_ascii() || !s.len().is_multiple_of(2) {
        return Err(HistoryError::InvalidBlob);
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).map_err(|_| HistoryError::InvalidBlob))
        .collect()
}

pub(crate) fn decode_sparse(s: &str) -> Vec<u8> {
    let mut result = Vec::new();
    for (i, segment) in s.split('+').enumerate() {
        if i % 2 == 0 {
            result.extend(decode_hex(segment).unwrap());
        } else {
            result.resize(result.len() + segment.parse::<usize>().unwrap(), 0);
        }
    }
    result
}
