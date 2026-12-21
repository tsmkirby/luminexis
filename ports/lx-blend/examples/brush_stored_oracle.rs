// SPDX-License-Identifier: GPL-3.0-or-later
//! Compare stored brush sampling against the shipped outline and payload capture.

use lx_blend::{
    Roi,
    drawn::{PointTransform, brush},
};

struct Transform(usize, [u32; 2]);

impl PointTransform for Transform {
    fn forward(&self, points: &mut [[f32; 2]]) -> bool {
        match self.0 {
            0 => {}
            1 => points.iter_mut().for_each(|[x, y]| {
                *x -= 42.25;
                *y -= 27.125;
            }),
            2 => points
                .iter_mut()
                .for_each(|point| *point = [point[1] + 17.5, 160.0 - point[0]]),
            3 => lx_op_flip::distort_transform(
                6,
                self.1[0] as i32,
                self.1[1] as i32,
                points.as_flattened_mut(),
            ),
            _ => unreachable!(),
        }
        true
    }
    fn backward(&self, _: &mut [[f32; 2]]) -> bool {
        unreachable!()
    }
}

fn word(bytes: &mut &[u8]) -> u32 {
    u32::from_le_bytes(bytes.split_off(..4).unwrap().try_into().unwrap())
}

fn pair(bytes: &mut &[u8]) -> [f32; 2] {
    std::array::from_fn(|_| f32::from_bits(word(bytes)))
}

fn read_roi(bytes: &mut &[u8], tiled: bool) -> Roi {
    Roi {
        x: word(bytes) as i32,
        y: word(bytes) as i32,
        width: word(bytes) as usize,
        height: word(bytes) as usize,
        scale: if tiled {
            f32::from_bits(word(bytes))
        } else {
            1.0
        },
    }
}

fn compare_pixels(samples: &[f32], bytes: &mut &[u8]) {
    for (i, value) in samples.iter().enumerate() {
        assert_eq!(
            value.to_bits(),
            word(bytes),
            "stored brush raster sample {i}"
        );
    }
}

fn main() {
    let mut args = std::env::args_os().skip(1);
    let data = std::fs::read(args.next().expect("LXBP brush capture")).unwrap();
    let raster = std::fs::read(args.next().expect("LXB1 single-worker brush raster")).unwrap();
    let (raster_magic, mut raster) = raster.split_at(4);
    assert_eq!(raster_magic, b"LXB1");
    let (magic, mut bytes) = data.split_at(4);
    assert_eq!(magic, b"LXBP");
    let image = std::array::from_fn(|_| word(&mut bytes));
    let shapes = word(&mut bytes);
    assert_eq!(word(&mut bytes), 0);
    let transforms = word(&mut bytes);
    let raster_image: [u32; 2] = std::array::from_fn(|_| word(&mut raster));
    assert_eq!(image, raster_image);
    assert_eq!(shapes, word(&mut raster));
    let tiles = word(&mut raster);
    assert_eq!(transforms, word(&mut raster));
    let mut differences = 0;
    let mut full_samples = 0;
    let mut tile_samples = 0;
    let mut pairs = 0;
    for transform in 0..transforms {
        for shape in 0..shapes {
            let count = word(&mut bytes) as usize;
            assert_eq!(count, word(&mut raster) as usize);
            raster = &raster[count * 44..];
            let knots: Vec<_> = (0..count)
                .map(|_| {
                    let [corner, incoming, outgoing, border, [density, hardness]] =
                        std::array::from_fn(|_| pair(&mut bytes));
                    word(&mut bytes);
                    brush::Knot {
                        corner,
                        incoming,
                        outgoing,
                        border,
                        density,
                        hardness,
                    }
                })
                .collect();
            let centers = word(&mut bytes) as usize;
            assert_eq!(centers, word(&mut bytes) as usize);
            let skip = 3 * count;
            let planes: [Vec<_>; 3] = std::array::from_fn(|_| {
                (0..centers).map(|_| pair(&mut bytes)).skip(skip).collect()
            });
            let actual =
                brush::sample_stored(&knots, image, &Transform(transform as usize, image)).unwrap();
            assert_eq!(
                actual.len(),
                centers - skip,
                "shape {shape}, transform {transform}"
            );
            pairs += actual.len();
            let mut errors = [0; 6];
            for (i, s) in actual.iter().enumerate() {
                let [center, border, payload] = planes.each_ref().map(|p| p[i]);
                for (lane, (a, b)) in [s.center, s.border, [s.hardness, s.density]]
                    .into_iter()
                    .flatten()
                    .zip([center, border, payload].into_iter().flatten())
                    .enumerate()
                {
                    if a.to_bits() != b.to_bits() {
                        if errors[lane] == 0 {
                            eprintln!(
                                "shape {shape}, transform {transform}, sample {i}, lane {lane}: {a} vs {b}"
                            );
                        }
                        errors[lane] += 1;
                    }
                }
            }
            differences += errors.iter().sum::<usize>();
            let (full_roi, full) = brush::rasterize_full(&actual).unwrap();
            assert_eq!(full_roi, read_roi(&mut raster, false));
            compare_pixels(&full, &mut raster);
            full_samples += full.len();
            for _ in 0..tiles {
                let roi = read_roi(&mut raster, true);
                let mut output = vec![0.0; roi.width * roi.height];
                brush::rasterize_roi(&actual, roi, &mut output).unwrap();
                compare_pixels(&output, &mut raster);
                tile_samples += output.len();
            }
            println!(
                "shape {shape}, transform {transform}: {} samples, {errors:?} differences",
                actual.len()
            );
        }
    }
    assert!(bytes.is_empty() && raster.is_empty());
    println!("{full_samples} full-area and {tile_samples} ROI samples exact from stored knots");
    println!(
        "{pairs} stored brush center, border and payload records, {differences} unequal lanes"
    );
    assert_eq!(differences, 0);
}
