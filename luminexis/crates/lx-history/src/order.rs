use std::collections::HashSet;

use crate::{HistoryError, Instance, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum OrderVersion {
    Custom = 0,
    Legacy = 1,
    V30Raw = 2,
    V30Jpeg = 3,
    V50Raw = 4,
    V50Jpeg = 5,
}

impl TryFrom<i32> for OrderVersion {
    type Error = HistoryError;

    fn try_from(value: i32) -> Result<Self> {
        match value {
            0 => Ok(Self::Custom),
            1 => Ok(Self::Legacy),
            2 => Ok(Self::V30Raw),
            3 => Ok(Self::V30Jpeg),
            4 => Ok(Self::V50Raw),
            5 => Ok(Self::V50Jpeg),
            _ => Err(HistoryError::InvalidOrder),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IopOrder {
    entries: Vec<Instance>,
}

impl IopOrder {
    pub fn builtin(version: OrderVersion) -> Result<Self> {
        if version == OrderVersion::Custom {
            return Err(HistoryError::InvalidOrder);
        }
        let line = include_str!("../data/orders.txt")
            .lines()
            .nth(version as usize - 1)
            .unwrap();
        Ok(Self {
            entries: line.split(',').map(Instance::base).collect(),
        })
    }

    pub fn from_text(input: &str) -> Result<Self> {
        let mut parts = input.split(',');
        let mut entries = Vec::new();
        let mut seen = HashSet::new();
        while let Some(op) = parts.next() {
            let priority: i32 = parts
                .next()
                .ok_or(HistoryError::InvalidOrder)?
                .parse()
                .map_err(|_| HistoryError::InvalidOrder)?;
            let instance = Instance::new(op, priority);
            if op.is_empty() || op.len() > 19 || priority < 0 || !seen.insert(instance.clone()) {
                return Err(HistoryError::InvalidOrder);
            }
            entries.push(instance);
        }
        Self::checked(entries)
    }

    pub(crate) fn checked(entries: Vec<Instance>) -> Result<Self> {
        if entries.first().map(|id| id.operation.as_str()) != Some("rawprepare")
            || entries.last().map(|id| id.operation.as_str()) != Some("gamma")
            || entries.len() > i32::MAX as usize / 100
        {
            return Err(HistoryError::InvalidOrder);
        }
        Ok(Self { entries })
    }

    pub fn entries(&self) -> &[Instance] {
        &self.entries
    }

    pub fn position(&self, instance: &Instance) -> Option<i32> {
        self.entries
            .iter()
            .position(|entry| entry == instance)
            .map(|i| (i as i32 + 1) * 100)
    }

    pub fn to_text(&self) -> String {
        self.entries
            .iter()
            .map(|id| format!("{},{}", id.operation, id.priority))
            .collect::<Vec<_>>()
            .join(",")
    }

    pub fn version(&self) -> OrderVersion {
        let operations: Vec<_> = self.entries.iter().map(|id| id.operation.as_str()).fold(
            Vec::new(),
            |mut operations, op| {
                if operations.last() != Some(&op) {
                    operations.push(op);
                }
                operations
            },
        );
        [
            OrderVersion::Legacy,
            OrderVersion::V30Raw,
            OrderVersion::V30Jpeg,
            OrderVersion::V50Raw,
            OrderVersion::V50Jpeg,
        ]
        .into_iter()
        .find(|version| {
            let order = Self::builtin(*version).unwrap();
            operations.len() <= order.entries.len()
                && operations
                    .iter()
                    .zip(order.entries)
                    .all(|(op, entry)| *op == entry.operation)
        })
        .unwrap_or(OrderVersion::Custom)
    }

    pub fn from_preset(mut bytes: &[u8]) -> Result<Self> {
        let mut entries = Vec::new();
        let mut seen = HashSet::new();
        while !bytes.is_empty() {
            let (length, tail) = bytes
                .split_at_checked(4)
                .ok_or(HistoryError::InvalidOrder)?;
            let length = u32::from_le_bytes(length.try_into().unwrap()) as usize;
            if !(1..=19).contains(&length) {
                return Err(HistoryError::InvalidOrder);
            }
            let (name, tail) = tail
                .split_at_checked(length)
                .ok_or(HistoryError::InvalidOrder)?;
            let name = std::str::from_utf8(name).map_err(|_| HistoryError::InvalidOrder)?;
            let (priority, tail) = tail.split_at_checked(4).ok_or(HistoryError::InvalidOrder)?;
            let priority = i32::from_le_bytes(priority.try_into().unwrap());
            let instance = Instance::new(name, priority);
            if !(0..=1000).contains(&priority) || !seen.insert(instance.clone()) {
                return Err(HistoryError::InvalidOrder);
            }
            entries.push(instance);
            bytes = tail;
        }
        Self::checked(entries)
    }

    pub(crate) fn merge_presets(&mut self, operation: &str, count: i32) -> Result<()> {
        let index = self
            .entries
            .iter()
            .position(|entry| entry.operation == operation)
            .ok_or(HistoryError::InvalidOrder)?;
        if index == 0 || index == self.entries.len() - 1 {
            return Err(HistoryError::InvalidOrder);
        }
        self.entries.splice(
            index..index + 1,
            (0..count).map(|priority| Instance::new(operation, priority)),
        );
        Ok(())
    }

    pub(crate) fn insert_instance(&mut self, instance: Instance) -> Result<()> {
        if self.position(&instance).is_some() {
            return Ok(());
        }
        let position = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, current)| current.operation == instance.operation)
            .max_by_key(|(_, current)| current.priority)
            .map(|(i, _)| i)
            .ok_or(HistoryError::InvalidOrder)?;
        if position == 0 {
            return Err(HistoryError::InvalidOrder);
        }
        self.entries.insert(position, instance);
        Ok(())
    }

    pub(crate) fn insert_after_base(&mut self, instance: Instance) -> Result<()> {
        let base = Instance::base(&instance.operation);
        let index = self.entries.iter().position(|entry| *entry == base)
            .filter(|index| *index + 1 < self.entries.len())
            .ok_or(HistoryError::InvalidOrder)?;
        self.entries.insert(index + 1, instance);
        Ok(())
    }

    pub(crate) fn migrate_missing(&mut self) {
        for (before, op) in [
            ("nlmeans", "negadoctor"),
            ("negadoctor", "channelmixerrgb"),
            ("negadoctor", "censorize"),
            ("negadoctor", "primaries"),
            ("rgbcurve", "colorbalancergb"),
            ("ashift", "cacorrectrgb"),
            ("graduatednd", "crop"),
            ("flip", "enlargecanvas"),
            ("enlargecanvas", "overlay"),
            ("colorbalance", "diffuse"),
            ("nlmeans", "blurs"),
            ("filmicrgb", "sigmoid"),
            ("filmicrgb", "agx"),
            ("colorbalancergb", "colorequal"),
            ("highlights", "rasterfile"),
            ("colorbalance", "colorharmonizer"),
        ] {
            if !self.entries.iter().any(|entry| entry.operation == op)
                && let Some(index) = self
                    .entries
                    .iter()
                    .position(|entry| entry.operation == before)
            {
                self.entries.insert(index, Instance::base(op));
            }
        }
    }
}
