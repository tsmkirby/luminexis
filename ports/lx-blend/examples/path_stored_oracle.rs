// SPDX-License-Identifier: GPL-3.0-or-later
//! Compare stored path sampling against the shipped outline and payload capture.

use lx_blend::{
    Roi,
    drawn::{PointTransform, path},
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
            "stored path raster sample {i}"
        );
    }
}

fn main() {
    let mut args = std::env::args_os().skip(1);
    let data = std::fs::read(args.next().expect("LXPO path capture")).unwrap();
    let raster_file = std::fs::read(args.next().expect("LXP1 single-worker path raster")).unwrap();
    let (magic, mut bytes) = data.split_at(4);
    let (raster_magic, mut raster) = raster_file.split_at(4);
    assert_eq!(magic, b"LXPO");
    assert_eq!(raster_magic, b"LXP1");
    let image = std::array::from_fn(|_| word(&mut bytes));
    let raster_image: [u32; 2] = std::array::from_fn(|_| word(&mut raster));
    assert_eq!(image, raster_image);
    let shapes = word(&mut bytes);
    assert_eq!(shapes, word(&mut raster));
    assert_eq!(word(&mut bytes), 0);
    let tiles = word(&mut raster);
    let transforms = word(&mut bytes);
    assert_eq!(transforms, word(&mut raster));
    let mut pairs = 0;
    let mut markers = 0;
    let mut full_samples = 0;
    let mut tile_samples = 0;
    for transform in 0..transforms {
        for shape in 0..shapes {
            let count = word(&mut bytes) as usize;
            assert_eq!(count, word(&mut raster) as usize);
            raster = &raster[count * 36..];
            let knots: Vec<_> = (0..count)
                .map(|_| {
                    let [corner, incoming, outgoing, border] =
                        std::array::from_fn(|_| pair(&mut bytes));
                    word(&mut bytes);
                    path::Knot {
                        corner,
                        incoming,
                        outgoing,
                        border,
                    }
                })
                .collect();
            let centers = word(&mut bytes) as usize;
            assert_eq!(centers, word(&mut bytes) as usize);
            let skip = 3 * count;
            let reference: [Vec<_>; 2] = std::array::from_fn(|_| {
                (0..centers).map(|_| pair(&mut bytes)).skip(skip).collect()
            });
            let sampled =
                path::sample_stored(&knots, image, &Transform(transform as usize, image)).unwrap();
            let outline = sampled.outline();
            assert_eq!(
                outline.centers.len(),
                centers - skip,
                "shape {shape}, transform {transform}"
            );
            pairs += outline.centers.len();
            let mut errors = [0; 2];
            for (i, (&center, &border)) in outline.centers.iter().zip(outline.borders).enumerate() {
                let [cx, bx] = reference.each_ref().map(|p| p[i]);
                let actual = match border {
                    path::Border::Point(point) => point,
                    path::Border::SkipTo(next) => {
                        markers += 1;
                        [-f32::MAX, (next + skip) as f32]
                    }
                    path::Border::End => {
                        markers += 1;
                        [-f32::MAX; 2]
                    }
                };
                for (lane, (a, b)) in [(center, cx), (actual, bx)].into_iter().enumerate() {
                    if a.map(f32::to_bits) != b.map(f32::to_bits) {
                        if errors[lane] == 0 {
                            eprintln!(
                                "shape {shape}, transform {transform}, sample {i}, plane {lane}: {a:?} vs {b:?}"
                            );
                        }
                        errors[lane] += 1;
                    }
                }
            }
            assert_eq!(errors, [0; 2], "shape {shape}, transform {transform}");
            let (full_roi, full) = outline.rasterize_full().unwrap();
            assert_eq!(full_roi, read_roi(&mut raster, false));
            compare_pixels(&full, &mut raster);
            full_samples += full.len();
            for _ in 0..tiles {
                let roi = read_roi(&mut raster, true);
                let mut output = vec![0.0; roi.width * roi.height];
                outline.rasterize_roi(roi, &mut output).unwrap();
                compare_pixels(&output, &mut raster);
                tile_samples += output.len();
            }
        }
    }
    assert!(bytes.is_empty() && raster.is_empty());
    println!(
        "{pairs} exact path coordinate records incl. {markers} markers, {full_samples} exact full-area and {tile_samples} exact ROI samples"
    );
}
