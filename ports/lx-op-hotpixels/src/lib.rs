//! darktable 5.6.2 iop/hotpixels.c, Bayer and X-Trans. GPL-3.0-or-later.
pub type Cfa = [[u8; 6]; 6];

/// Signed linear offsets, shared by the CPU and resident GPU kernels.
pub fn offsets(width: usize, cfa: Option<&Cfa>, origin: [usize; 2]) -> [[i32; 4]; 36] {
    let w = width as i32;
    let Some(cfa) = cfa else {
        return [[-2, -2 * w, 2, 2 * w]; 36];
    };
    const SEARCH: [(i32, i32); 20] = [
        (-1, 0),
        (1, 0),
        (0, -1),
        (0, 1),
        (-1, -1),
        (-1, 1),
        (1, -1),
        (1, 1),
        (-2, 0),
        (2, 0),
        (0, -2),
        (0, 2),
        (-2, -1),
        (-2, 1),
        (2, -1),
        (2, 1),
        (-1, -2),
        (1, -2),
        (-1, 2),
        (1, 2),
    ];
    std::array::from_fn(|i| {
        let x = (origin[0] + i % 6) % 6;
        let y = (origin[1] + i / 6) % 6;
        let mut found = SEARCH.iter().filter_map(|&(dx, dy)| {
            let other = cfa[(y as i32 + dy + 6) as usize % 6][(x as i32 + dx + 6) as usize % 6];
            (other == cfa[y][x]).then_some(dx + w * dy)
        });
        std::array::from_fn(|_| found.next().unwrap_or(0))
    })
}

/// Collect sparse replacements before modifying the input. Paired defects
/// must see each other at their original intensities, even across worker bands.
pub fn repair(
    data: &mut [f32],
    width: usize,
    cfa: Option<&Cfa>,
    origin: [usize; 2],
    threshold: f32,
    permissive: bool,
) {
    if width < 5 || data.len() / width < 5 {
        return;
    }
    let height = data.len() / width;
    let delta = offsets(width, cfa, origin);
    let mut changes = vec![Vec::new(); height];
    lx_par::par_bands_mut(&mut changes, 1, 1, |start, rows| {
        for (j, edits) in rows.iter_mut().enumerate() {
            let y = start + j;
            if y < 2 || y >= height - 2 {
                continue;
            }
            for x in 2..width - 2 {
                let i = y * width + x;
                if data[i] > threshold {
                    let mid = data[i] * 0.125;
                    let mut count = 0;
                    let mut best = 0.;
                    for offset in delta[if cfa.is_some() { y % 6 * 6 + x % 6 } else { 0 }] {
                        let other = data[(i as isize + offset as isize) as usize];
                        if mid > other {
                            count += 1;
                            if other > best {
                                best = other;
                            }
                        }
                    }
                    if count >= if permissive { 3 } else { 4 } {
                        edits.push((x, best));
                    }
                }
            }
        }
    });
    lx_par::par_bands_mut(data, width, 1, |start, rows| {
        for (j, row) in rows.chunks_exact_mut(width).enumerate() {
            for &(x, v) in &changes[start + j] {
                row[x] = v;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    const PATTERN: &[u8; 36] = b"121101010212121101101121212010101121";
    #[test]
    fn stars_edges_and_pairs() {
        let w = 137;
        let mut a = vec![0.001; w * 91];
        for i in [
            0,
            1,
            w * 91 - 1,
            8 * w + 1,
            10 * w + 10,
            22 * w + 22,
            22 * w + 24,
            30 * w + 30,
            30 * w + 32,
        ] {
            a[i] = 1.;
        }
        a[30 * w + 32] = 0.25;
        a[40 * w + 40] = 0.05;
        a[50 * w + 50] = 0.03;
        repair(&mut a, w, None, [0; 2], 0.05, false);
        assert_eq!(a[10 * w + 10], 0.001);
        for i in [
            0,
            1,
            w * 91 - 1,
            8 * w + 1,
            22 * w + 22,
            22 * w + 24,
            30 * w + 30,
        ] {
            assert_eq!(a[i], 1.);
        }
        assert_eq!(a[40 * w + 40], 0.05);
        repair(&mut a, w, None, [0; 2], 0.02, true);
        for i in [22 * w + 22, 22 * w + 24, 50 * w + 50] {
            assert_eq!(a[i], 0.001);
        }
    }

    #[test]
    #[cfg(windows)]
    #[ignore = "requires separate shipped darktable DLL driver"]
    fn oracle() {
        use std::{
            io::Write,
            process::{Command, Stdio},
        };
        let w = 2049;
        let h = 1537;
        let cfa: Cfa = std::array::from_fn(|y| std::array::from_fn(|x| PATTERN[y * 6 + x] - b'0'));
        let mut seed = 159u32;
        let mut src: Vec<_> = (0..w * h)
            .map(|_| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                (seed >> 8) as f32 * (0.009 / 16777216.)
            })
            .collect();
        for i in (0..src.len() - 2).step_by(719) {
            src[i] = 0.9;
            src[i + 2] = 0.8;
        }
        for filters in [0x94949494u32, 0x16161616, 0x61616161, 0x49494949, 9] {
            for (threshold, permissive) in [(0.05, false), (0.02, true)] {
                let mut child = Command::new(std::env::var_os("LX_HOT_DRIVER").unwrap())
                    .arg(std::env::var_os("LX_HOT_DLL").unwrap())
                    .args([
                        w.to_string(),
                        h.to_string(),
                        filters.to_string(),
                        threshold.to_string(),
                        lx_par::threads().to_string(),
                        (permissive as u8).to_string(),
                    ])
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .spawn()
                    .unwrap();
                let bytes =
                    unsafe { std::slice::from_raw_parts(src.as_ptr().cast::<u8>(), src.len() * 4) };
                child.stdin.take().unwrap().write_all(bytes).unwrap();
                let out = child.wait_with_output().unwrap();
                assert!(out.status.success(), "{:?}", out.status);
                let mut dst = src.clone();
                let start = std::time::Instant::now();
                repair(
                    &mut dst,
                    w,
                    (filters == 9).then_some(&cfa),
                    [0; 2],
                    threshold,
                    permissive,
                );
                eprintln!("Rust {filters:x} {permissive} {:?}", start.elapsed());
                assert_eq!(out.stdout.len(), dst.len() * 4);
                for (i, (v, b)) in dst.iter().zip(out.stdout.chunks_exact(4)).enumerate() {
                    assert_eq!(v.to_ne_bytes(), b, "pixel {i}");
                }
            }
        }
    }
}
