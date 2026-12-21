// SPDX-License-Identifier: LGPL-2.1-or-later
// Derived from RawSpeed adt/Point.h, NotARational.h, NORangesSet.h,
// Array2DRef.h and VariableLengthLoad.h.
// Copyright (C) 2009-2014 Klaus Post
// Copyright (C) 2017-2025 Roman Lebedev

use std::collections::BTreeMap;
use std::ops::{Add, Range, Sub};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

impl Point {
    pub const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }

    pub fn area(self) -> u64 {
        u64::from(self.x.unsigned_abs()) * u64::from(self.y.unsigned_abs())
    }

    pub fn has_positive_area(self) -> bool {
        self.x > 0 && self.y > 0
    }
}

impl Add for Point {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        Self::new(self.x + rhs.x, self.y + rhs.y)
    }
}

impl Sub for Point {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self {
        Self::new(self.x - rhs.x, self.y - rhs.y)
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Rectangle {
    pub position: Point,
    pub dimensions: Point,
}

impl Rectangle {
    pub const fn new(position: Point, dimensions: Point) -> Self {
        Self {
            position,
            dimensions,
        }
    }

    pub fn from_corners(top_left: Point, bottom_right: Point) -> Self {
        Self::new(top_left, bottom_right - top_left)
    }

    pub fn bottom_right(self) -> Point {
        self.position + self.dimensions
    }

    pub fn contains(self, point: Point) -> bool {
        let end = self.bottom_right();
        self.position.x <= point.x
            && point.x < end.x
            && self.position.y <= point.y
            && point.y < end.y
    }

    pub fn contains_inclusive(self, point: Point) -> bool {
        let x = i64::from(point.x) - i64::from(self.position.x);
        let y = i64::from(point.y) - i64::from(self.position.y);
        (0..=i64::from(self.dimensions.x)).contains(&x)
            && (0..=i64::from(self.dimensions.y)).contains(&y)
    }

    pub fn overlap(self, other: Self) -> Self {
        let a = self.bottom_right();
        let b = other.bottom_right();
        Self::from_corners(
            Point::new(
                self.position.x.max(other.position.x),
                self.position.y.max(other.position.y),
            ),
            Point::new(a.x.min(b.x), a.y.min(b.y)),
        )
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Rational<T> {
    pub numerator: T,
    pub denominator: T,
}

impl<T> Rational<T> {
    pub const fn new(numerator: T, denominator: T) -> Self {
        Self {
            numerator,
            denominator,
        }
    }
}

/// Non-overlapping half-open ranges within one allocation.
#[derive(Debug, Default)]
pub struct NonOverlappingRanges {
    ends: BTreeMap<usize, usize>,
}

impl NonOverlappingRanges {
    pub fn insert(&mut self, range: Range<usize>) -> bool {
        if range.start > range.end || self.ends.contains_key(&range.start) {
            return false;
        }
        if let Some((_, &end)) = self.ends.range(..range.start).next_back() {
            if end > range.start {
                return false;
            }
        }
        if self.ends.range(range.start..range.end).next().is_some() {
            return false;
        }
        self.ends.insert(range.start, range.end);
        true
    }

    pub fn len(&self) -> usize {
        self.ends.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ends.is_empty()
    }
}

/// Borrowed, strided rows. Dimensions and stride are in elements.
#[derive(Debug, Clone, Copy)]
pub struct Array2D<S> {
    storage: S,
    width: usize,
    height: usize,
    stride: usize,
}

impl<S> Array2D<S> {
    pub fn new<T>(storage: S, width: usize, height: usize, stride: usize) -> Option<Self>
    where
        S: AsRef<[T]>,
    {
        if height != 0 {
            let end = (height - 1).checked_mul(stride)?.checked_add(width)?;
            if width > stride || end > storage.as_ref().len() {
                return None;
            }
        }
        Some(Self {
            storage,
            width,
            height,
            stride,
        })
    }

    pub fn width(&self) -> usize {
        self.width
    }
    pub fn height(&self) -> usize {
        self.height
    }

    pub fn stride(&self) -> usize {
        self.stride
    }

    pub fn as_contiguous<T>(&self) -> Option<&[T]>
    where
        S: AsRef<[T]>,
    {
        if self.height == 1 || self.width == self.stride {
            self.storage
                .as_ref()
                .get(..self.width.checked_mul(self.height)?)
        } else {
            None
        }
    }

    pub fn crop<T>(&self, rect: Rectangle) -> Option<Array2D<&[T]>>
    where
        S: AsRef<[T]>,
    {
        let (span, width, height) = self.crop_span(rect)?;
        Array2D::new(self.storage.as_ref().get(span)?, width, height, self.stride)
    }

    pub fn crop_mut<T>(&mut self, rect: Rectangle) -> Option<Array2D<&mut [T]>>
    where
        S: AsMut<[T]>,
        S: AsRef<[T]>,
    {
        let (span, width, height) = self.crop_span(rect)?;
        Array2D::new(
            self.storage.as_mut().get_mut(span)?,
            width,
            height,
            self.stride,
        )
    }

    fn crop_span(&self, rect: Rectangle) -> Option<(Range<usize>, usize, usize)> {
        let x = usize::try_from(rect.position.x).ok()?;
        let y = usize::try_from(rect.position.y).ok()?;
        let width = usize::try_from(rect.dimensions.x).ok()?;
        let height = usize::try_from(rect.dimensions.y).ok()?;
        if x.checked_add(width)? > self.width
            || y.checked_add(height)? > self.height
            || (width == 0) != (height == 0)
        {
            return None;
        }
        if width == 0 {
            return Some((0..0, width, height));
        }
        let start = y.checked_mul(self.stride)?.checked_add(x)?;
        let end = start
            .checked_add((height - 1).checked_mul(self.stride)?)?
            .checked_add(width)?;
        Some((start..end, width, height))
    }

    fn row_range(&self, y: usize) -> Option<Range<usize>> {
        if y >= self.height {
            return None;
        }
        let start = y * self.stride;
        Some(start..start + self.width)
    }

    pub fn row<T>(&self, y: usize) -> Option<&[T]>
    where
        S: AsRef<[T]>,
    {
        self.storage.as_ref().get(self.row_range(y)?)
    }

    pub fn row_mut<T>(&mut self, y: usize) -> Option<&mut [T]>
    where
        S: AsMut<[T]>,
    {
        let range = self.row_range(y)?;
        self.storage.as_mut().get_mut(range)
    }
}

pub(crate) fn zero_padded_load<const N: usize>(input: &[u8], offset: usize) -> [u8; N] {
    if let Some((chunk, _)) = input.get(offset..).and_then(<[u8]>::split_first_chunk::<N>) {
        return *chunk;
    }
    let mut bytes = [0; N];
    if let Some(tail) = input.get(offset..) {
        let copied = tail.len().min(N);
        bytes[..copied].copy_from_slice(&tail[..copied]);
    }
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adjacent_ranges_can_share_an_endpoint() {
        let mut ranges = NonOverlappingRanges::default();
        assert!(ranges.insert(4..8));
        assert!(ranges.insert(0..4));
        assert!(ranges.insert(8..10));
        assert!(!ranges.insert(3..5));
        assert!(!ranges.insert(0..10));
        assert_eq!(ranges.len(), 3);
    }

    #[test]
    fn strided_view_excludes_padding() {
        let mut storage = [1, 2, 99, 3, 4];
        let mut rows = Array2D::new(&mut storage[..], 2, 2, 3).unwrap();
        assert_eq!(rows.row(1), Some(&[3, 4][..]));
        assert_eq!(rows.row(2), None);
        rows.row_mut(1).unwrap()[0] = 7;
        assert_eq!(storage, [1, 2, 99, 7, 4]);
    }
}
