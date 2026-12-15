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
    std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1).max(1)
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
    let workers = threads();
    if workers <= 1 || count <= min_count {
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
    data.par_chunks_mut(chunk).enumerate().for_each(|(c, band)| f(c * per, band));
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
