// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw src/decoders/decoders_dcraw.cpp and src/metadata/identify.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use super::{sr2::decode_with_file_key, Sony};
use crate::tiff::Order;
use crate::Error::{self, InvalidRawImage};

impl Sony<'_> {
    pub(super) fn unpack_srf(&self, payload: &[u8]) -> Result<Vec<u16>, Error> {
        let selector = *self.data.get(200896).ok_or(InvalidRawImage)?;
        let offset = 200896 + usize::from(selector) * 4;
        let key = Order::Big.u32(self.data.get(offset..offset + 4).ok_or(InvalidRawImage)?);
        let mut header: [u8; 40] = self
            .data
            .get(164600..164640)
            .ok_or(InvalidRawImage)?
            .try_into()
            .map_err(|_| InvalidRawImage)?;
        decode_with_file_key(&mut header, key);
        let key = Order::Little.u32(&header[22..26]);
        let mut raster = payload
            .get(..self.width * self.height * 2)
            .ok_or(InvalidRawImage)?
            .to_vec();
        decode_with_file_key(&mut raster, key);
        Ok(raster
            .as_chunks::<2>()
            .0
            .iter()
            .map(|word| u16::from_be_bytes(*word))
            .collect())
    }
}
