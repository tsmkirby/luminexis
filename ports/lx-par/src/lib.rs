//! One process-wide rayon pool for the ported kernels.
//!
//! Pixel arithmetic stays in the caller. This module only decides how many
//! workers share that work.
//!
//! `LX_THREADS`:
//! - unset or `0` — one worker per logical CPU, and no more than that
//! - `1` — this call runs on the caller. Checked every call, so a test can
//!   force the sequential path after the pool already exists
//! - any other `N` — at most `N` workers, and at most the logical CPU count
//!
//! The numeric width (everything except the `1` override) is read the first
//! time a parallel call runs, because a rayon global pool cannot be resized.
//!
//! # darktable
//!
//! A swapped `process` runs on the pixelpipe thread. In
//! `develop/pixelpipe_hb.c` that call is not inside `DT_OMP_FOR`. Tiling's
//! OpenMP regions only copy tile rows; they join before `process`. Workers
//! here run the kernel and return before the callback returns, and they do
//! not call back into darktable, so they never enter an OpenMP region.
//! The pool is capped at the logical CPU count.

use rayon::prelude::*;
use std::sync::OnceLock;

fn machine_threads() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .max(1)
}

fn env_width() -> Option<usize> {
    let raw = std::env::var("LX_THREADS").ok()?;
    let text = raw.trim();
    if text.is_empty() {
        None
    } else {
        text.parse().ok()
    }
}

thread_local! {
    static IN_TILE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Run nested kernels locally when the outer tile loop already owns parallelism.
pub fn within_tile<R>(work: impl FnOnce() -> R) -> R {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) { IN_TILE.set(self.0); }
    }
    let _restore = Restore(IN_TILE.replace(true));
    work()
}

fn single_thread_override() -> bool {
    env_width() == Some(1)
}

fn pool_width() -> usize {
    static N: OnceLock<usize> = OnceLock::new();
    *N.get_or_init(|| {
        let cap = machine_threads();
        let n = match env_width() {
            Some(0) | None => cap,
            Some(k) => k.min(cap).max(1),
        };
        if n > 1 {
            // A second build_global fails if something else won the race.
            // The default pool is the same cap, so either way the width is bounded.
            let _ = rayon::ThreadPoolBuilder::new()
                .num_threads(n)
                .thread_name(|i| format!("lx-par-{i}"))
                .build_global();
        }
        n
    })
}

/// Workers for this call. `1` when `LX_THREADS=1`.
pub fn threads() -> usize {
    if single_thread_override() {
        1
    } else {
        pool_width()
    }
}

fn band_len(count: usize, min_count: usize) -> Option<usize> {
    if count <= min_count || IN_TILE.get() { return None; }
    let workers = threads();
    if workers <= 1 {
        None
    } else {
        Some((count / (workers * 4)).max(1))
    }
}

/// `f(start_group, band)` over contiguous groups of `group` elements.
/// One band is at least one group. The sequential path is a single call
/// covering the whole slice.
pub fn par_bands_mut<T, F>(data: &mut [T], group: usize, min_groups: usize, f: F)
where
    T: Send,
    F: Fn(usize, &mut [T]) + Sync + Send,
{
    if group == 0 || data.is_empty() {
        return;
    }
    let groups = data.len() / group;
    if groups == 0 {
        return;
    }
    let data = &mut data[..groups * group];
    let Some(per) = band_len(groups, min_groups) else {
        f(0, data);
        return;
    };
    let chunk = per * group;
    data.par_chunks_mut(chunk)
        .enumerate()
        .for_each(|(c, band)| f(c * per, band));
}

/// Mutating bands with an exact integer count reduction. Integer addition is
/// associative and does not change the per-element arithmetic in each band.
pub fn par_bands_mut_count<T, F>(data: &mut [T], group: usize, min_groups: usize, f: F) -> usize
where
    T: Send,
    F: Fn(usize, &mut [T]) -> usize + Sync + Send,
{
    if group == 0 || data.is_empty() {
        return 0;
    }
    let groups = data.len() / group;
    if groups == 0 {
        return 0;
    }
    let data = &mut data[..groups * group];
    let Some(per) = band_len(groups, min_groups) else {
        return f(0, data);
    };
    let chunk = per * group;
    data.par_chunks_mut(chunk)
        .enumerate()
        .map(|(c, band)| f(c * per, band))
        .sum()
}

/// Band one scalar output per pixel alongside one RGBA output per pixel.
pub fn par_pixels2_mut<F>(scalar: &mut [f32], rgba: &mut [f32], min_pixels: usize, f: F)
where
    F: Fn(usize, &mut [f32], &mut [f32]) + Sync + Send,
{
    let pixels = scalar.len().min(rgba.len() / 4);
    let scalar = &mut scalar[..pixels];
    let rgba = &mut rgba[..pixels * 4];
    let Some(per) = band_len(pixels, min_pixels) else {
        f(0, scalar, rgba);
        return;
    };
    scalar
        .par_chunks_mut(per)
        .zip(rgba.par_chunks_mut(per * 4))
        .enumerate()
        .for_each(|(c, (s, r))| f(c * per, s, r));
}

/// Same split as [`par_bands_mut`], over equal-length slices.
pub fn zip_chunks_mut<T, U, F>(input: &[T], output: &mut [U], min_chunk: usize, f: F)
where
    T: Sync,
    U: Send,
    F: Fn(&[T], &mut [U]) + Sync + Send,
{
    let n = input.len().min(output.len());
    let input = &input[..n];
    let output = &mut output[..n];
    if n == 0 {
        return;
    }
    let Some(per) = band_len(n, min_chunk) else {
        f(input, output);
        return;
    };
    output
        .par_chunks_mut(per)
        .zip(input.par_chunks(per))
        .for_each(|(o, i)| f(i, o));
}

/// Same split as [`zip_chunks_mut`], with two independent output slices.
pub fn zip_chunks2_mut<T, U, V, F>(
    input: &[T],
    first: &mut [U],
    second: &mut [V],
    min_chunk: usize,
    f: F,
) where
    T: Sync,
    U: Send,
    V: Send,
    F: Fn(&[T], &mut [U], &mut [V]) + Sync + Send,
{
    let n = input.len().min(first.len()).min(second.len());
    let input = &input[..n];
    let first = &mut first[..n];
    let second = &mut second[..n];
    if n == 0 {
        return;
    }
    let Some(per) = band_len(n, min_chunk) else {
        f(input, first, second);
        return;
    };
    first
        .par_chunks_mut(per)
        .zip(second.par_chunks_mut(per))
        .zip(input.par_chunks(per))
        .for_each(|((a, b), i)| f(i, a, b));
}

/// `f(i)` for `i` in `0..n`. Bands of indices, so a column loop does not
/// spawn one task per column. `f` must not touch another index's outputs.
pub fn par_index<F>(n: usize, min_n: usize, f: F)
where
    F: Fn(usize) + Sync + Send,
{
    let Some(per) = band_len(n, min_n) else {
        for i in 0..n {
            f(i);
        }
        return;
    };
    let bands = (n + per - 1) / per;
    (0..bands).into_par_iter().for_each(|b| {
        let start = b * per;
        let end = (start + per).min(n);
        for i in start..end {
            f(i);
        }
    });
}

/// Evaluate one independent result per index, preserving index order in the returned vector.
/// The closure may read shared inputs but must keep its state local to the index.
pub fn par_map_index<T, F>(n: usize, min_n: usize, f: F) -> Vec<T>
where
    T: Send,
    F: Fn(usize) -> T + Sync + Send,
{
    if band_len(n, min_n).is_none() {
        return (0..n).map(f).collect();
    }
    (0..n).into_par_iter().map(f).collect()
}
