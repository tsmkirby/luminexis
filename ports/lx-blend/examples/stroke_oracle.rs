// SPDX-License-Identifier: GPL-3.0-or-later
//! Compare Rust stroke rasterization to one-worker darktable captures.

use lx_blend::{
    Roi,
    drawn::{brush, path},
};
use std::io::{Cursor, Read};

struct Capture(Cursor<Vec<u8>>);

impl Capture {
    fn open(path: &str, magic: &[u8; 4]) -> Self {
        let mut bytes = std::fs::read(path).unwrap();
        assert_eq!(&bytes[..4], magic);
        Self(Cursor::new(bytes.split_off(4)))
    }
    fn word(&mut self) -> u32 {
        let mut bytes = [0; 4];
        self.0.read_exact(&mut bytes).unwrap();
        u32::from_le_bytes(bytes)
    }
    fn int(&mut self) -> i32 {
        self.word() as i32
    }
    fn float(&mut self) -> f32 {
        f32::from_bits(self.word())
    }
    fn pairs(&mut self, count: usize) -> Vec<[f32; 2]> {
        (0..count).map(|_| [self.float(), self.float()]).collect()
    }
    fn skip_form(&mut self, words_per_knot: usize) -> usize {
        let knots = self.word() as usize;
        for _ in 0..knots * words_per_knot {
            self.word();
        }
        knots
    }
    fn roi(&mut self, tiled: bool) -> Roi {
        Roi {
            x: self.int(),
            y: self.int(),
            width: self.word() as usize,
            height: self.word() as usize,
            scale: if tiled { self.float() } else { 1.0 },
        }
    }
    fn done(self) {
        assert_eq!(self.0.position() as usize, self.0.get_ref().len());
    }
}

fn compare(
    oracle: &mut Capture,
    actual: &[f32],
    roi: Roi,
    case: usize,
    tile: Option<u32>,
) -> usize {
    assert_eq!(roi.width.checked_mul(roi.height), Some(actual.len()));
    let mut differences = 0;
    for (index, value) in actual.iter().enumerate() {
        let expected = oracle.word();
        if expected != value.to_bits() {
            if differences == 0 {
                eprintln!(
                    "case {case}, tile {tile:?}, ({}, {}): {:08x} != {expected:08x}",
                    index % roi.width,
                    index / roi.width,
                    value.to_bits()
                );
            }
            differences += 1;
        }
    }
    differences
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    assert_eq!(
        args.len(),
        3,
        "usage: stroke_oracle <sampled-outline> <raster>"
    );
    let brush_mode = std::fs::read(&args[1]).unwrap().starts_with(b"LXBP");
    let (outline_magic, raster_magic, stride) = if brush_mode {
        (b"LXBP", b"LXB1", 11)
    } else {
        (b"LXPO", b"LXP1", 9)
    };
    let mut outlines = Capture::open(&args[1], outline_magic);
    let mut raster = Capture::open(&args[2], raster_magic);
    for _ in 0..2 {
        assert_eq!(outlines.word(), raster.word());
    }
    let shapes = outlines.word();
    assert_eq!(shapes, raster.word());
    assert_eq!(outlines.word(), 0);
    let tiles = raster.word();
    let transforms = raster.word();
    assert_eq!(outlines.word(), transforms);
    let cases = (shapes * transforms) as usize;
    let mut samples_checked = [0, 0];
    let mut differences = 0;
    for case in 0..cases {
        let knots = outlines.skip_form(stride);
        assert_eq!(knots, raster.skip_form(stride));
        let centers = outlines.word() as usize;
        let borders = outlines.word() as usize;
        assert_eq!(centers, borders);
        let centers = outlines.pairs(centers);
        let borders = outlines.pairs(borders);
        let control = 3 * knots;
        let mut brush_samples = Vec::new();
        let mut path_borders = Vec::new();
        if brush_mode {
            let payload = outlines.pairs(borders.len());
            brush_samples.extend(
                centers[control..]
                    .iter()
                    .copied()
                    .zip(borders[control..].iter().copied())
                    .zip(&payload[control..])
                    .map(|((center, border), &[hardness, density])| brush::Sample {
                        center,
                        border,
                        hardness,
                        density,
                    }),
            );
        } else {
            path_borders.extend(borders[control..].iter().map(|&[x, y]| match (x, y) {
                (x, y) if x == -f32::MAX && y == -f32::MAX => path::Border::End,
                (x, y) if x == -f32::MAX => path::Border::SkipTo(y as usize - control),
                _ => path::Border::Point([x, y]),
            }));
        }
        let outline = path::Outline {
            centers: &centers[control..],
            borders: &path_borders,
        };
        let (roi, output) = if brush_mode {
            brush::rasterize_full(&brush_samples)
        } else {
            outline.rasterize_full()
        }
        .unwrap();
        assert_eq!(roi, raster.roi(false), "case {case}");
        differences += compare(&mut raster, &output, roi, case, None);
        samples_checked[0] += output.len();
        for tile in 0..tiles {
            let roi = raster.roi(true);
            let mut output = vec![0.0; roi.width.checked_mul(roi.height).unwrap()];
            if brush_mode {
                brush::rasterize_roi(&brush_samples, roi, &mut output).unwrap();
            } else {
                outline.rasterize_roi(roi, &mut output).unwrap();
            }
            differences += compare(&mut raster, &output, roi, case, Some(tile));
            samples_checked[1] += output.len();
        }
    }
    outlines.done();
    raster.done();
    println!(
        "{cases} full-area and {} ROI cases, {} and {} samples, {differences} differences",
        cases as u32 * tiles,
        samples_checked[0],
        samples_checked[1]
    );
    assert_eq!(differences, 0);
}
