// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from src/utils/utils_dcraw.cpp and src/utils/read_utils.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use crate::Error;
use Error::InvalidAtom;

const UNIT_BYTES: [usize; 20] = [1, 1, 1, 2, 4, 8, 1, 1, 2, 4, 8, 4, 8, 4, 2, 8, 8, 8, 8, 8];

#[derive(Debug, Clone, Copy)]
enum Order {
    Little,
    Big,
}

impl Order {
    fn u16(self, bytes: &[u8]) -> u16 {
        let bytes = bytes[..2].try_into().unwrap();
        match self {
            Self::Little => u16::from_le_bytes(bytes),
            Self::Big => u16::from_be_bytes(bytes),
        }
    }

    fn u32(self, bytes: &[u8]) -> u32 {
        let bytes = bytes[..4].try_into().unwrap();
        match self {
            Self::Little => u32::from_le_bytes(bytes),
            Self::Big => u32::from_be_bytes(bytes),
        }
    }

    fn u64(self, bytes: &[u8]) -> u64 {
        let bytes = bytes[..8].try_into().unwrap();
        match self {
            Self::Little => u64::from_le_bytes(bytes),
            Self::Big => u64::from_be_bytes(bytes),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct TiffTag<'a> {
    pub id: u16,
    pub kind: u16,
    pub count: usize,
    pub bytes: &'a [u8],
    order: Order,
    unit: usize,
}

impl<'a> TiffTag<'a> {
    pub(super) fn word(self, index: usize) -> Option<u16> {
        let start = index.checked_mul(2)?;
        Some(
            self.order
                .u16(self.bytes.get(start..start.checked_add(2)?)?),
        )
    }

    pub(super) fn long(self, index: usize) -> Option<u32> {
        let start = index.checked_mul(4)?;
        Some(
            self.order
                .u32(self.bytes.get(start..start.checked_add(4)?)?),
        )
    }

    pub fn unsigned_short(self, index: usize) -> Option<u16> {
        let bytes = self.value(index)?;
        (self.kind == 3).then(|| self.order.u16(bytes))
    }

    pub fn unsigned_long(self, index: usize) -> Option<u32> {
        let bytes = self.value(index)?;
        (self.kind == 4).then(|| self.order.u32(bytes))
    }

    /// Read a TIFF numeric value with LibRaw's zero-denominator rule.
    pub fn real(self, index: usize) -> Option<f64> {
        let bytes = self.value(index)?;
        let order = self.order;
        Some(match self.kind {
            3 => f64::from(order.u16(bytes)),
            4 => f64::from(order.u32(bytes)),
            5 => {
                let denominator = order.u32(&bytes[4..]);
                f64::from(order.u32(bytes)) / f64::from(denominator.max(1))
            }
            8 => f64::from(order.u16(bytes) as i16),
            9 => f64::from(order.u32(bytes) as i32),
            10 => {
                let denominator = order.u32(&bytes[4..]) as i32;
                f64::from(order.u32(bytes) as i32)
                    / f64::from(if denominator == 0 { 1 } else { denominator })
            }
            11 => f64::from(f32::from_bits(order.u32(bytes))),
            12 => f64::from_bits(order.u64(bytes)),
            _ => f64::from(bytes[0]),
        })
    }

    fn value(self, index: usize) -> Option<&'a [u8]> {
        let start = index.checked_mul(self.unit)?;
        self.bytes.get(start..start.checked_add(self.unit)?)
    }
}

pub struct TiffDirectory<'a> {
    data: &'a [u8],
    entries: &'a [[u8; 12]],
    order: Order,
}

impl<'a> TiffDirectory<'a> {
    pub fn from_cr3(data: &'a [u8]) -> Result<Self, Error> {
        let order = match data.get(..2) {
            Some(b"II") => Order::Little,
            Some(b"MM") => Order::Big,
            _ => return Err(InvalidAtom),
        };
        let header = data.get(..10).ok_or(InvalidAtom)?;
        if order.u16(&header[2..]) != 42 || order.u32(&header[4..]) != 8 {
            return Err(InvalidAtom);
        }
        let count = usize::from(order.u16(&header[8..]));
        let entries = data.get(10..10 + count * 12).ok_or(InvalidAtom)?;
        Ok(Self {
            data,
            entries: entries.as_chunks::<12>().0,
            order,
        })
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn tags(&self) -> impl Iterator<Item = Result<TiffTag<'a>, Error>> + '_ {
        self.entries.iter().map(move |entry| {
            let id = self.order.u16(entry);
            let kind = self.order.u16(&entry[2..]);
            let count = self.order.u32(&entry[4..]) as usize;
            let unit = UNIT_BYTES.get(usize::from(kind)).copied().unwrap_or(1);
            let size = count.checked_mul(unit).ok_or(InvalidAtom)?;
            let bytes = if size <= 4 {
                &entry[8..8 + size]
            } else {
                let offset = self.order.u32(&entry[8..]) as usize;
                self.data
                    .get(offset..)
                    .and_then(|tail| tail.get(..size))
                    .ok_or(InvalidAtom)?
            };
            Ok(TiffTag {
                id,
                kind,
                count,
                bytes,
                unit,
                order: self.order,
            })
        })
    }
}
