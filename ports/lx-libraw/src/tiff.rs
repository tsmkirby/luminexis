// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from src/utils/utils_dcraw.cpp and src/utils/read_utils.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use crate::Error;
use Error::InvalidAtom;

const UNIT_BYTES: [usize; 20] = [1, 1, 1, 2, 4, 8, 1, 1, 2, 4, 8, 4, 8, 4, 2, 8, 8, 8, 8, 8];

#[derive(Debug, Clone, Copy)]
pub(crate) enum Order {
    Little,
    Big,
}

impl Order {
    pub(crate) fn u16(self, bytes: &[u8]) -> u16 {
        let bytes = bytes[..2].try_into().unwrap();
        match self {
            Self::Little => u16::from_le_bytes(bytes),
            Self::Big => u16::from_be_bytes(bytes),
        }
    }

    pub(crate) fn u32(self, bytes: &[u8]) -> u32 {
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
    pub(crate) offset: Option<usize>,
    order: Order,
    unit: usize,
}

impl<'a> TiffTag<'a> {
    pub(crate) fn order(self) -> Order {
        self.order
    }

    pub(crate) fn unsigned(self, index: usize) -> Option<usize> {
        self.unsigned_short(index)
            .map(usize::from)
            .or_else(|| self.unsigned_long(index).map(|value| value as usize))
    }

    pub(crate) fn word(self, index: usize) -> Option<u16> {
        let start = index.checked_mul(2)?;
        Some(
            self.order
                .u16(self.bytes.get(start..start.checked_add(2)?)?),
        )
    }

    pub(crate) fn long(self, index: usize) -> Option<u32> {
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
        let (order, offset) = Self::header(data)?;
        if offset != 8 {
            return Err(InvalidAtom);
        }
        Self::at(data, order, offset).map(|(directory, _)| directory)
    }

    pub(crate) fn header(data: &[u8]) -> Result<(Order, usize), Error> {
        Self::header_with_magic(data, 42)
    }

    pub(crate) fn header_with_magic(data: &[u8], magic: u16) -> Result<(Order, usize), Error> {
        let order = match data.get(..2) {
            Some(b"II") => Order::Little,
            Some(b"MM") => Order::Big,
            _ => return Err(InvalidAtom),
        };
        let header = data.get(..8).ok_or(InvalidAtom)?;
        if order.u16(&header[2..]) != magic {
            return Err(InvalidAtom);
        }
        Ok((order, order.u32(&header[4..]) as usize))
    }

    pub(crate) fn at(
        data: &'a [u8],
        order: Order,
        offset: usize,
    ) -> Result<(Self, &'a [u8]), Error> {
        let (count, tail) = data
            .get(offset..)
            .and_then(|bytes| bytes.split_first_chunk::<2>())
            .ok_or(InvalidAtom)?;
        let count = usize::from(order.u16(count));
        let (entries, rest) = tail.split_at_checked(count * 12).ok_or(InvalidAtom)?;
        Ok((
            Self {
                data,
                entries: entries.as_chunks::<12>().0,
                order,
            },
            rest,
        ))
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
            let offset = (size > 4).then(|| self.order.u32(&entry[8..]) as usize);
            let bytes = match offset {
                None => &entry[8..8 + size],
                Some(offset) => self
                    .data
                    .get(offset..)
                    .and_then(|tail| tail.get(..size))
                    .ok_or(InvalidAtom)?,
            };
            Ok(TiffTag {
                id,
                kind,
                count,
                bytes,
                offset,
                unit,
                order: self.order,
            })
        })
    }
}

/// Visit the top-level chain and each SubIFD in TIFF entry order.
pub(crate) fn image_directories(
    data: &[u8],
    order: Order,
    mut offset: usize,
) -> Result<Vec<TiffDirectory<'_>>, Error> {
    const IFD_MAX_COUNT: usize = 10;
    let mut directories = Vec::new();
    let mut visited = Vec::new();
    fn visit<'a>(
        data: &'a [u8],
        order: Order,
        offset: usize,
        directories: &mut Vec<TiffDirectory<'a>>,
        visited: &mut Vec<usize>,
    ) -> Result<Option<usize>, Error> {
        if visited.len() == IFD_MAX_COUNT {
            return Ok(None);
        }
        if offset < 8 || visited.contains(&offset) {
            return Err(InvalidAtom);
        }
        let (directory, rest) = TiffDirectory::at(data, order, offset)?;
        let mut children = Vec::new();
        for tag in directory.tags() {
            let tag = tag?;
            if tag.id == 330 {
                for index in 0..tag.count.min(1000) {
                    children.push(tag.long(index).ok_or(InvalidAtom)? as usize);
                }
            }
        }
        visited.push(offset);
        directories.push(directory);
        for child in children {
            if visit(data, order, child, directories, visited)?.is_none() {
                break;
            }
        }
        Ok(Some(
            order.u32(rest.first_chunk::<4>().ok_or(InvalidAtom)?) as usize
        ))
    }

    while offset != 0 {
        let Some(next) = visit(data, order, offset, &mut directories, &mut visited)? else {
            break;
        };
        offset = next;
    }
    Ok(directories)
}
