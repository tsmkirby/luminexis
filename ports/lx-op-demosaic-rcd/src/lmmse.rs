// SPDX-License-Identifier: GPL-3.0-or-later
// Derived from darktable lmmse.c, Copyright (C) 2021-2026 darktable developers.

//! Darktable 5.6.2 LMMSE (iop/demosaicing/lmmse.c).
//!
//! Each of 32 virtual workers owns six planes, zeroed once, and walks a static
//! block of collapsed tiles. Plane 5 holds the gamma-encoded mosaic. Planes 0
//! through 4 are reused for RGB and median corrections after directional estimation.
//! Loop tails follow the shipped GCC worker's scalar and packed arithmetic.

use crate::{fc, ppg::demosaic_ppg};
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread::{self, JoinHandle};

thread_local! {
    static SERIAL_ROWS: Cell<bool> = const { Cell::new(false) };
}

fn serial_rows() -> bool {
    SERIAL_ROWS.get() || lx_par::threads() <= 1
}

const STRIDE: usize = 136;
const PLANE: usize = STRIDE * STRIDE;
const BORDER: usize = 4;
const OVERLAP: usize = 8;
const INTERIOR: usize = STRIDE - 2 * BORDER;
const STEP: usize = INTERIOR - 2 * OVERLAP;

struct Gamma {
    forward: Vec<f32>,
    inverse: Vec<f32>,
}

fn gamma_tables() -> &'static Gamma {
    static TABLES: OnceLock<Gamma> = OnceLock::new();
    TABLES.get_or_init(|| {
        let (forward, inverse) = (0..65536)
            .map(|i| {
                let x = f64::from(i) * (1.0 / 65535.0);
                let forward = if i <= 122 {
                    x * 17.0
                } else {
                    1.044445 * (x.ln() * (1.0 / 2.4)).exp() - 0.044445
                };
                let inverse = if i <= 2080 {
                    x * (1.0 / 17.0)
                } else {
                    (((x + 0.044445) * (1.0 / 1.044445)).ln() * 2.4).exp()
                };
                (forward as f32, inverse as f32)
            })
            .unzip();
        Gamma { forward, inverse }
    })
}

/// Forward and inverse LMMSE gamma tables, shared with the device implementation.
pub fn lmmse_gamma_tables() -> [&'static [f32]; 2] {
    let tables = gamma_tables();
    [&tables.forward, &tables.inverse]
}

#[inline]
fn gamma(value: f32, table: &[f32]) -> f32 {
    let index = value * 65535.0;
    if index < 0.0 {
        return 0.0;
    }
    if index > 65534.99 {
        return 1.0;
    }
    let i = index as usize;
    table[i] + (table[i + 1] - table[i]) * (index - i as f32)
}

#[inline]
fn low_pass(data: &[f32], i: usize, stride: usize) -> f32 {
    // Constants and association from the shipped optimized worker.
    let center = data[i] * 0.204_163_7;
    let near = (data[i - stride] + data[i + stride]) * 0.180_173_83;
    let second = (data[i - 2 * stride] + data[i + 2 * stride]) * 0.123_831_55;
    let third = (data[i - 3 * stride] + data[i + 3 * stride]) * 0.066_282_25;
    let far = (data[i - 4 * stride] + data[i + 4 * stride]) * 0.027_630_553;
    (third + far) + ((near + second) + center)
}

#[inline]
fn estimate(diff: &[f32], low: &[f32], i: usize, stride: usize) -> (f32, f32) {
    let first = i - 4 * stride;
    let p: [f32; 9] = std::array::from_fn(|j| low[first + j * stride]);
    let mean =
        ((p[8] + (p[4] + p[5])) + ((p[6] + (p[0] + p[1])) + (p[7] + (p[2] + p[3])))) * (1.0 / 9.0);
    let variance = |v: [f32; 9]| {
        let s = v.map(|x| x * x);
        ((s[7] + (s[0] + s[1])) + 1e-7) + ((s[6] + (s[2] + s[3])) + (s[8] + (s[4] + s[5])))
    };
    let signal = variance(p.map(|x| x - mean));
    let noise = variance(std::array::from_fn(|j| p[j] - diff[first + j * stride]));
    let denominator = signal + noise;
    (
        (signal * diff[i] + noise * low[i]) / denominator,
        (signal * noise) / denominator,
    )
}

#[inline]
fn median9(p: [f32; 9]) -> f32 {
    // math.h's MIN and MAX use ordered comparisons. In particular they pick
    // the second operand for an unordered comparison or equal values.
    fn min(a: f32, b: f32) -> f32 {
        if a < b {
            a
        } else {
            b
        }
    }
    fn max(a: f32, b: f32) -> f32 {
        if a > b {
            a
        } else {
            b
        }
    }
    median_network(p, min, max)
}

#[inline]
pub(crate) fn median_network<T: Copy>(
    p: [T; 9],
    min: impl Fn(T, T) -> T,
    max: impl Fn(T, T) -> T,
) -> T {
    let sort3 = |a, b, c| {
        let lo = min(b, c);
        let hi = max(b, c);
        let mid = max(a, lo);
        (min(a, lo), min(mid, hi), max(mid, hi))
    };
    let (min0, mid0, max0) = sort3(p[0], p[1], p[2]);
    let (min1, mid1, max1) = sort3(p[3], p[4], p[5]);
    let (min2, mid2, max2) = sort3(p[6], p[7], p[8]);
    let lo = max(max(min0, min1), min2);
    let mid = min(max(mid0, min(mid1, mid2)), max(mid1, mid2));
    let hi = min(max0, min(max1, max2));
    min(max(mid, hi), max(lo, min(mid, hi)))
}

#[allow(unsafe_code)]
struct TileJob {
    work: *const (),
    call: unsafe fn(*const (), usize),
    workers: usize,
}

#[allow(unsafe_code)]
unsafe impl Send for TileJob {}

struct TileShared {
    generation: AtomicU64,
    finished: AtomicUsize,
    stop: AtomicBool,
    job: Mutex<Option<TileJob>>,
    wake: Condvar,
    parked: Mutex<()>,
    done: Condvar,
    done_lock: Mutex<()>,
}

struct TilePool {
    workers: usize,
    shared: Arc<TileShared>,
    threads: Vec<JoinHandle<()>>,
}

impl TilePool {
    fn start(workers: usize) -> Self {
        let shared = Arc::new(TileShared {
            generation: AtomicU64::new(0),
            finished: AtomicUsize::new(0),
            stop: AtomicBool::new(false),
            job: Mutex::new(None),
            wake: Condvar::new(),
            parked: Mutex::new(()),
            done: Condvar::new(),
            done_lock: Mutex::new(()),
        });
        let threads = (1..workers)
            .map(|index| {
                let shared = Arc::clone(&shared);
                thread::Builder::new()
                    .name(format!("lx-lmmse-{index}"))
                    .spawn(move || tile_worker_loop(shared, index))
                    .expect("LMMSE worker")
            })
            .collect();
        Self {
            workers,
            shared,
            threads,
        }
    }

    fn run(&self, work: &(dyn Fn(usize) + Sync)) {
        if self.workers == 1 {
            work(0);
            return;
        }
        #[allow(unsafe_code)]
        unsafe fn call(ptr: *const (), index: usize) {
            let work = &*ptr.cast::<&(dyn Fn(usize) + Sync)>();
            work(index);
        }
        {
            let mut job = self.shared.job.lock().unwrap();
            *job = Some(TileJob {
                work: (&work as *const &(dyn Fn(usize) + Sync)).cast(),
                call,
                workers: self.workers,
            });
        }
        self.shared.finished.store(0, Ordering::Relaxed);
        self.shared.generation.fetch_add(1, Ordering::Release);
        self.shared.wake.notify_all();
        work(0);
        let mut spins = 0u32;
        while self.shared.finished.load(Ordering::Acquire) + 1 < self.workers {
            if spins < 1_000_000 {
                std::hint::spin_loop();
                spins += 1;
            } else {
                let guard = self.shared.done_lock.lock().unwrap();
                if self.shared.finished.load(Ordering::Acquire) + 1 < self.workers {
                    drop(self.shared.done.wait(guard).unwrap());
                }
                spins = 0;
            }
        }
        *self.shared.job.lock().unwrap() = None;
    }
}

impl Drop for TilePool {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        self.shared.generation.fetch_add(1, Ordering::Release);
        self.shared.wake.notify_all();
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}

fn tile_worker_loop(shared: Arc<TileShared>, index: usize) {
    let mut seen = 0;
    loop {
        let mut spins = 0u32;
        loop {
            if shared.stop.load(Ordering::Acquire) {
                return;
            }
            let generation = shared.generation.load(Ordering::Acquire);
            if generation != seen {
                seen = generation;
                break;
            }
            if spins < 1_000_000 {
                std::hint::spin_loop();
                spins += 1;
            } else {
                let guard = shared.parked.lock().unwrap();
                if !shared.stop.load(Ordering::Acquire)
                    && shared.generation.load(Ordering::Acquire) == seen
                {
                    drop(shared.wake.wait(guard).unwrap());
                }
                spins = 0;
            }
        }
        let job = {
            let job = shared.job.lock().unwrap();
            job.as_ref().map(|job| (job.work, job.call, job.workers))
        };
        if let Some((work, call, workers)) = job {
            if index < workers {
                #[allow(unsafe_code)]
                unsafe {
                    call(work, index)
                };
            }
            if shared.finished.fetch_add(1, Ordering::AcqRel) + 2 >= workers {
                let _guard = shared.done_lock.lock().unwrap();
                shared.done.notify_one();
            }
        }
    }
}

fn tile_pool_slot() -> &'static Mutex<TilePool> {
    static POOL: OnceLock<Mutex<TilePool>> = OnceLock::new();
    POOL.get_or_init(|| Mutex::new(TilePool::start(1)))
}

fn run_tile_workers(workers: usize, work: impl Fn(usize) + Sync) {
    let workers = workers.max(1);
    let mut pool = tile_pool_slot().lock().unwrap();
    if pool.workers != workers {
        *pool = TilePool::start(workers);
    }
    pool.run(&work);
}

#[inline]
fn par_tile_rows(start: usize, end: usize, work: impl Fn(usize) + Sync) {
    if end <= start {
        return;
    }
    let workers = lx_par::threads();
    if serial_rows() || workers <= 1 || end - start < 8 {
        for row in start..end {
            work(row);
        }
        return;
    }
    let rows = end - start;
    let workers = workers.min(rows);
    run_tile_workers(workers, |index| {
        let first = start + index * rows / workers;
        let last = start + (index + 1) * rows / workers;
        for row in first..last {
            work(row);
        }
    });
}

fn plane_ptrs(planes: &mut [Vec<f32>; 6]) -> [usize; 6] {
    std::array::from_fn(|index| planes[index].as_mut_ptr() as usize)
}

#[allow(unsafe_code)]
unsafe fn plane_mut(ptrs: [usize; 6], index: usize) -> &'static mut [f32] {
    std::slice::from_raw_parts_mut(ptrs[index] as *mut f32, PLANE)
}

#[allow(unsafe_code)]
unsafe fn plane_ref(ptrs: [usize; 6], index: usize) -> &'static [f32] {
    std::slice::from_raw_parts(ptrs[index] as *const f32, PLANE)
}

fn color(filters: u32, row: usize, col: usize) -> usize {
    fc(filters, row as i64, col as i64)
}

fn directional(planes: &mut [Vec<f32>; 6], rows: usize, cols: usize, filters: u32, packed_input: bool) {
    let [horizontal, vertical, low_h, low_v, interp, cfa] = planes;
    // GCC counts the distance to the final column before using its
    // four-site loop. Two remaining sites go through the scalar loop.
    // Tile width fixes this lowering for every row.
    let mut lowering = [(false, false, false); STRIDE];
    for (col, flags) in lowering.iter_mut().enumerate().take(cols - 2).skip(2) {
        let start = 2 + (col & 1);
        let span = cols - 2 - start;
        let count = span.div_ceil(2);
        let lane = (col - start) / 2;
        let wide = (span - 1) / 8 * 4;
        let packed = lane < wide;
        let pair = !packed && count - wide >= 3 && lane < count / 2 * 2;
        *flags = (packed, pair, lane < wide + 2);
    }
    difference_rows(
        horizontal,
        vertical,
        cfa,
        rows,
        cols,
        filters,
        packed_input,
        &lowering,
    );
    low_pass_rows(horizontal, vertical, low_h, low_v, rows, cols);
    estimate_rows(horizontal, vertical, low_h, low_v, interp, rows, cols, filters);
}

fn difference_rows(
    horizontal: &mut [f32],
    vertical: &mut [f32],
    cfa: &[f32],
    rows: usize,
    cols: usize,
    filters: u32,
    packed_input: bool,
    lowering: &[(bool, bool, bool); STRIDE],
) {
    let write_row = |row: usize, horizontal: &mut [f32], vertical: &mut [f32]| {
        let green_sites = [color(filters, row, 0) == 1, color(filters, row, 1) == 1];
        let base = row * STRIDE;
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        let start = if packed_input {
            crate::simd::lmmse_difference_row(
                cfa,
                [horizontal, vertical],
                base + 2,
                base + cols - 2,
                STRIDE,
                green_sites[0],
            ) - base
        } else {
            2
        };
        #[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
        let start = {
            let _ = packed_input;
            2
        };
        for (col, &(packed, pair, first_pair)) in
            lowering.iter().enumerate().take(cols - 2).skip(start)
        {
            let i = row * STRIDE + col;
            let center = cfa[i];
            let green = green_sites[col & 1];
            let [ul, ur, dl, dr] = [
                cfa[i - STRIDE - 1],
                cfa[i - STRIDE + 1],
                cfa[i + STRIDE - 1],
                cfa[i + STRIDE + 1],
            ];
            let corners = if pair {
                (ul + dl) + (ur + dr)
            } else {
                (ul + ur) + (dl + dr)
            };
            let diagonal = corners * 0.0625 + center * 0.25;
            let difference = |step: usize| {
                let near: f32 = cfa[i - step];
                let far: f32 = cfa[i + step];
                let outer = (cfa[i - 2 * step] + cfa[i + 2 * step]) * 0.25;
                let inner = if step == STRIDE && (packed || (pair && !green)) {
                    ((near + far) + center) * 0.5
                } else if step == 1 && (packed || (pair && (first_pair || !green))) {
                    ((center + far) + near) * 0.5
                } else {
                    ((near + center) + far) * 0.5
                };
                if green {
                    (outer - inner).clamp(-1.0, 0.0) + center
                } else {
                    let value = inner - outer;
                    let limited = if center > 1.75 * (value * 0.5 + diagonal) {
                        value.min(near).max(value.max(near).min(far))
                    } else {
                        value.clamp(0.0, 1.0)
                    };
                    limited - center
                }
            };
            horizontal[i] = difference(1);
            vertical[i] = difference(STRIDE);
        }
    };
    if serial_rows() {
        for row in 2..rows - 2 {
            write_row(row, horizontal, vertical);
        }
        return;
    }
    let horizontal_ptr = horizontal.as_mut_ptr() as usize;
    let vertical_ptr = vertical.as_mut_ptr() as usize;
    par_tile_rows(2, rows - 2, |row| {
        // Each worker writes a distinct pair of rows and only reads the CFA.
        #[allow(unsafe_code)]
        unsafe {
            write_row(
                row,
                std::slice::from_raw_parts_mut(horizontal_ptr as *mut f32, PLANE),
                std::slice::from_raw_parts_mut(vertical_ptr as *mut f32, PLANE),
            );
        }
    });
}

fn low_pass_rows(
    horizontal: &[f32],
    vertical: &[f32],
    low_h: &mut [f32],
    low_v: &mut [f32],
    rows: usize,
    cols: usize,
) {
    let write_row = |row: usize, low_h: &mut [f32], low_v: &mut [f32]| {
        let start = row * STRIDE + 4;
        let end = row * STRIDE + cols - 4;
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        let start = crate::simd::lmmse_low_pass_row(
            [horizontal, vertical],
            [low_h, low_v],
            start,
            end,
            STRIDE,
        );
        for i in start..end {
            low_h[i] = low_pass(horizontal, i, 1);
            low_v[i] = low_pass(vertical, i, STRIDE);
        }
    };
    if serial_rows() {
        for row in 4..rows - 4 {
            write_row(row, low_h, low_v);
        }
        return;
    }
    let low_h_ptr = low_h.as_mut_ptr() as usize;
    let low_v_ptr = low_v.as_mut_ptr() as usize;
    par_tile_rows(4, rows - 4, |row| {
        #[allow(unsafe_code)]
        unsafe {
            write_row(
                row,
                std::slice::from_raw_parts_mut(low_h_ptr as *mut f32, PLANE),
                std::slice::from_raw_parts_mut(low_v_ptr as *mut f32, PLANE),
            );
        }
    });
}

fn estimate_rows(
    horizontal: &[f32],
    vertical: &[f32],
    low_h: &[f32],
    low_v: &[f32],
    interp: &mut [f32],
    rows: usize,
    cols: usize,
    filters: u32,
) {
    let write_row = |row: usize, interp: &mut [f32]| {
        let start = row * STRIDE + 4 + (color(filters, row, 4) & 1);
        let end = row * STRIDE + cols - 4;
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        let start = crate::simd::lmmse_estimate_row(
            [horizontal, vertical, low_h, low_v],
            interp,
            start,
            end,
            STRIDE,
        );
        for i in (start..end).step_by(2) {
            let (xh, vh) = estimate(horizontal, low_h, i, 1);
            let (xv, vv) = estimate(vertical, low_v, i, STRIDE);
            interp[i] = (xh * vv + vh * xv) / (vh + vv);
        }
    };
    if serial_rows() {
        for row in 4..rows - 4 {
            write_row(row, interp);
        }
        return;
    }
    let interp_ptr = interp.as_mut_ptr() as usize;
    par_tile_rows(4, rows - 4, |row| {
        #[allow(unsafe_code)]
        unsafe {
            write_row(
                row,
                std::slice::from_raw_parts_mut(interp_ptr as *mut f32, PLANE),
            );
        }
    });
}

fn reconstruct(
    planes: &mut [Vec<f32>; 6],
    rows: usize,
    cols: usize,
    origin: [usize; 2],
    size: [usize; 2],
    filters: u32,
) {
    let ptrs = plane_ptrs(planes);
    par_tile_rows(0, rows, |row| {
        #[allow(unsafe_code)]
        unsafe {
            let cfa = plane_ref(ptrs, 5);
            let interp = plane_ref(ptrs, 4);
            for col in 0..cols {
                let i = row * STRIDE + col;
                let c = color(filters, row, col);
                let source_row = origin[0] + row;
                let source_col = origin[1] + col;
                let inside = (BORDER..size[0] + BORDER).contains(&source_row)
                    && (BORDER..size[1] + BORDER).contains(&source_col);
                let sample = if inside { cfa[i] } else { 0.0 };
                *plane_mut(ptrs, c).get_unchecked_mut(i) = sample;
                if c != 1 {
                    *plane_mut(ptrs, 1).get_unchecked_mut(i) = if inside {
                        sample + interp[i]
                    } else {
                        0.0
                    };
                }
            }
        }
    });
    par_tile_rows(1, rows - 1, |row| {
        let start = 1 + (color(filters, row, 2) & 1);
        let span = cols - start - 1;
        let count = span.div_ceil(2);
        let wide = (span - 1) / 8 * 4;
        #[allow(unsafe_code)]
        unsafe {
            let green = plane_ref(ptrs, 1);
            for (lane, col) in (start..cols - 1).step_by(2).enumerate() {
                let i = row * STRIDE + col;
                let c = color(filters, row, col + 1);
                for (channel, step) in [(c, 1), (2 - c, STRIDE)] {
                    let a = i - step;
                    let b = i + step;
                    let plane = plane_ref(ptrs, channel);
                    let delta =
                        if step == STRIDE || lane < wide || (count % 2 == 1 && lane == count - 1) {
                            (plane[a] + plane[b]) - (green[a] + green[b])
                        } else {
                            (plane[a] - green[a]) + (plane[b] - green[b])
                        };
                    *plane_mut(ptrs, channel).get_unchecked_mut(i) = green[i] + 0.5 * delta;
                }
            }
        }
    });
    par_tile_rows(1, rows - 1, |row| {
        let start = 1 + (color(filters, row, 1) & 1);
        let span = cols - start - 1;
        let count = span.div_ceil(2);
        #[allow(unsafe_code)]
        unsafe {
            let green = plane_ref(ptrs, 1);
            for (lane, col) in (start..cols - 1).step_by(2).enumerate() {
                let i = row * STRIDE + col;
                let c = 2 - color(filters, row, col);
                let [u, l, r, d] = [i - STRIDE, i - 1, i + 1, i + STRIDE];
                let p = plane_ref(ptrs, c);
                let wide = (span - 1) / 8 * 4;
                let delta = if lane < wide {
                    (((p[u] + p[l]) - green[u]) - green[r]) + (((p[r] + p[d]) - green[l]) - green[d])
                } else if count % 2 == 1 && lane == count - 1 {
                    (((p[u] + p[r]) + p[d]) - ((green[r] + green[d]) + (green[u] + green[l]))) + p[l]
                } else if lane >= wide + 2 {
                    (((p[u] + p[r]) - green[r]) - green[d]) + (p[l] + ((p[d] - green[l]) - green[u]))
                } else {
                    (((p[u] + p[r]) - green[u]) + p[d]) + (((p[l] - green[l]) - green[r]) - green[d])
                };
                *plane_mut(ptrs, c).get_unchecked_mut(i) = green[i] + 0.25 * delta;
            }
        }
    });
}

fn median_pass(
    planes: &mut [Vec<f32>; 6],
    differences: &mut [f32],
    rows: usize,
    cols: usize,
    bounds: [usize; 4],
    filters: u32,
) {
    // Adjacent 3-by-3 windows share six color differences. Cache the
    // subtractions for every row and keep the shipped median operand order.
        for color_plane in [0usize, 2] {
        for row in 0..rows {
            let offset = row * STRIDE;
            for col in 0..cols {
                differences[offset + col] = planes[color_plane][offset + col] - planes[1][offset + col];
            }
        }
        let median_plane = 3 + color_plane / 2;
        let write_row = |row: usize, dest: &mut [f32]| {
            let top = &differences[(row - 1) * STRIDE..(row - 1) * STRIDE + cols];
            let center = &differences[row * STRIDE..row * STRIDE + cols];
            let bottom = &differences[(row + 1) * STRIDE..(row + 1) * STRIDE + cols];
            #[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
            let start = 1;
            #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
            let start = crate::simd::lmmse_median_row([top, center, bottom], dest);
            for col in start..cols - 1 {
                dest[col] = median9([
                    top[col - 1],
                    top[col],
                    top[col + 1],
                    center[col - 1],
                    center[col],
                    center[col + 1],
                    bottom[col - 1],
                    bottom[col],
                    bottom[col + 1],
                ]);
            }
        };
        if serial_rows() {
            for row in 1..rows - 1 {
                write_row(row, &mut planes[median_plane][row * STRIDE..row * STRIDE + cols]);
            }
        } else {
            let dest_ptr = planes[median_plane].as_mut_ptr() as usize;
            par_tile_rows(1, rows - 1, |row| {
                #[allow(unsafe_code)]
                unsafe {
                    write_row(
                        row,
                        std::slice::from_raw_parts_mut((dest_ptr as *mut f32).add(row * STRIDE), cols),
                    );
                }
            });
        }
    }
    let [top, bottom, left, right] = bounds;
    let ptrs = plane_ptrs(planes);
    par_tile_rows(top, bottom - 1, |row| {
        #[allow(unsafe_code)]
        unsafe {
            for col in left..right {
                let i = row * STRIDE + col;
                let c = color(filters, row, col);
                if c == 1 {
                    let green = plane_ref(ptrs, 1)[i];
                    *plane_mut(ptrs, 0).get_unchecked_mut(i) = green + plane_ref(ptrs, 3)[i];
                    *plane_mut(ptrs, 2).get_unchecked_mut(i) = green + plane_ref(ptrs, 4)[i];
                } else {
                    let opposite = 2 - c;
                    *plane_mut(ptrs, opposite).get_unchecked_mut(i) =
                        plane_ref(ptrs, 1)[i] + plane_ref(ptrs, 3 + opposite / 2)[i];
                    *plane_mut(ptrs, 1).get_unchecked_mut(i) = 0.5
                        * ((plane_ref(ptrs, 0)[i] + plane_ref(ptrs, 2)[i])
                            - (plane_ref(ptrs, 3)[i] + plane_ref(ptrs, 4)[i]));
                }
            }
        }
    });
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RefineLowering {
    FourAdjacentSites,
    TwoAdjacentSites,
    FirstGreenPair,
    ScalarSite,
}

#[derive(Clone, Copy)]
pub(crate) enum RefinePass {
    Green,
    ChromaAtGreen,
    Opposite,
}

#[inline]
pub(crate) fn refine_reciprocal(value: f32) -> f32 {
    crate::rcp_table::newton(value, crate::rcp_table::rcpss_pos(value))
}

#[inline]
fn correction(
    planes: &[Vec<f32>; 6],
    i: usize,
    center_channel: usize,
    across: usize,
    c: usize,
    lowering: RefineLowering,
    reciprocal: impl Fn(f32) -> f32,
) -> f32 {
    use RefineLowering::*;

    let green_site_wide = center_channel == 1 && lowering == FourAdjacentSites;
    let center = &planes[center_channel];
    let across = &planes[across];
    let d_h = (across[i + 1] - across[i - 1]).abs();
    let d_v = (across[i + STRIDE] - across[i - STRIDE]).abs();
    // The weights use rcpps and a Newton step even for the scalar-site tail,
    // where GCC packs directions instead of adjacent sites. Only the scalar
    // site's final division uses divss.
    let weight = |j: usize, d: f32| {
        let near = (center[j] - center[i]).abs();
        reciprocal(if green_site_wide {
            near + (d + 1.0)
        } else {
            (near + d) + 1.0
        })
    };
    let left = if lowering == FirstGreenPair {
        reciprocal(((center[i - 2] - center[i]).abs() + 1.0) + d_h)
    } else {
        weight(i - 2, d_h)
    };
    let right = weight(i + 2, d_h);
    let up = weight(i - 2 * STRIDE, d_v);
    let down = weight(i + 2 * STRIDE, d_v);
    let delta = |j| planes[1][j] - planes[c][j];
    let l = delta(i - 1) * left;
    let r = delta(i + 1) * right;
    let u = delta(i - STRIDE) * up;
    let d = delta(i + STRIDE) * down;
    if green_site_wide {
        ((l + u) + (r + d)) * reciprocal((left + up) + (right + down))
    } else if lowering == FirstGreenPair {
        ((l + d) + (r + u)) * reciprocal((left + down) + (right + up))
    } else if lowering != ScalarSite {
        ((l + r) + (u + d)) * reciprocal((left + right) + (up + down))
    } else {
        ((l + d) + (r + u)) / ((left + down) + (right + up))
    }
}

fn refine_lowering(lane: usize, span: usize, update_green: bool) -> RefineLowering {
    use RefineLowering::*;

    let wide = (span - 1) / 8 * 4;
    if lane < wide {
        FourAdjacentSites
    } else if lane >= span.div_ceil(2) / 2 * 2 {
        ScalarSite
    } else if update_green && lane < wide + 2 {
        FirstGreenPair
    } else {
        TwoAdjacentSites
    }
}

fn refine(
    planes: &mut [Vec<f32>; 6],
    bounds: [usize; 4],
    filters: u32,
    reciprocal: impl Fn(f32) -> f32 + Copy + Sync,
    kernel: Option<crate::simd::Kernel>,
) {
    let [top, bottom, left, right] = bounds;
    let planes_ptr = planes.as_mut_ptr() as usize;
    let refine_row = |row: usize, pass: RefinePass| {
        #[allow(unsafe_code)]
        let planes = unsafe { &mut *(planes_ptr as *mut [Vec<f32>; 6]) };
        match pass {
            RefinePass::Green => {
                let start = left + 2 + (color(filters, row, 2) & 1);
                let count = right - 2 - start;
                let c = color(filters, row, start);
                let done = kernel.map_or(0, |k| {
                    k.lmmse_refine_row(planes, row * STRIDE + start, count, STRIDE, c, pass)
                });
                for (lane, col) in (start..right - 2).step_by(2).enumerate().skip(done) {
                    let i = row * STRIDE + col;
                    let lowering = refine_lowering(lane, count, true);
                    planes[1][i] = planes[c][i] + correction(planes, i, c, 1, c, lowering, reciprocal);
                }
            }
            RefinePass::ChromaAtGreen => {
                let start = left + 2 + (color(filters, row, 3) & 1);
                let count = right - 2 - start;
                let c = color(filters, row, start + 1);
                let done = kernel.map_or(0, |k| {
                    k.lmmse_refine_row(planes, row * STRIDE + start, count, STRIDE, c, pass)
                });
                for (lane, col) in (start..right - 2).step_by(2).enumerate().skip(done) {
                    let i = row * STRIDE + col;
                    for c in [c, 2 - c] {
                        let lowering = refine_lowering(lane, count, false);
                        planes[c][i] =
                            planes[1][i] - correction(planes, i, 1, c, c, lowering, reciprocal);
                    }
                }
            }
            RefinePass::Opposite => {
                let start = left + 2 + (color(filters, row, 2) & 1);
                let count = right - 2 - start;
                let c = color(filters, row, start);
                let done = kernel.map_or(0, |k| {
                    k.lmmse_refine_row(planes, row * STRIDE + start, count, STRIDE, c, pass)
                });
                for (lane, col) in (start..right - 2).step_by(2).enumerate().skip(done) {
                    let i = row * STRIDE + col;
                    let lowering = refine_lowering(lane, count, false);
                    planes[2 - c][i] =
                        planes[1][i] - correction(planes, i, c, 1, 2 - c, lowering, reciprocal);
                }
            }
        }
    };
    par_tile_rows(top + 2, bottom - 2, |row| refine_row(row, RefinePass::Green));
    par_tile_rows(top + 2, bottom - 2, |row| {
        refine_row(row, RefinePass::ChromaAtGreen)
    });
    par_tile_rows(top + 2, bottom - 2, |row| refine_row(row, RefinePass::Opposite));
}

type LmmseScratch = ([Vec<f32>; 6], Vec<f32>);

fn lmmse_scratches() -> &'static [Mutex<LmmseScratch>; crate::omp32::THREADS] {
    static SCRATCHES: OnceLock<[Mutex<LmmseScratch>; crate::omp32::THREADS]> = OnceLock::new();
    SCRATCHES.get_or_init(|| {
        std::array::from_fn(|_| {
            Mutex::new((
                std::array::from_fn(|_| vec![0.0; PLANE]),
                vec![0.0; PLANE],
            ))
        })
    })
}

fn lmmse_call_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

pub(crate) fn demosaic(
    output: &mut [f32],
    input: &[f32],
    width: usize,
    height: usize,
    filters: u32,
    mode: i32,
    scaler: f32,
) {
    demosaic_ppg(output, input, width, height, filters, 0.0, BORDER as i32);
    if width < 2 * BORDER || height < 2 * BORDER {
        return;
    }

    let tables = gamma_tables();
    let revscaler = 1.0 / scaler;
    let packed_input = revscaler.is_normal() && !input[..width * height].iter().any(|value| value.is_nan());
    let tile_rows = 1 + height.saturating_sub(2 * OVERLAP + 1) / STEP;
    let tile_cols = 1 + width.saturating_sub(2 * OVERLAP + 1) / STEP;
    let tiles = tile_rows * tile_cols;
    let medians = if mode < 2 { mode } else { 3 };
    let refinements = (mode - 2).max(0);
    let kernel = (refinements > 0)
        .then(crate::simd::Kernel::detect)
        .flatten();
    let output_ptr = output.as_mut_ptr() as usize;
    let workers = lmmse_scratches();
    let _call = lmmse_call_lock().lock().unwrap();

    crate::omp32::run_virtual_workers(|tid| {
        let range = crate::omp32::static_range(tiles, tid);
        if range.is_empty() {
            return;
        }
        SERIAL_ROWS.set(true);
        let mut slot = workers[tid].lock().unwrap();
        let (planes, differences) = &mut *slot;
        for plane in planes.iter_mut() {
            plane.fill(0.0);
        }
        differences.fill(0.0);
        for index in range {
            let tile_row = index / tile_cols;
            let tile_col = index % tile_cols;
            let row_start = tile_row * STEP;
            let col_start = tile_col * STEP;
            let rows = (height - row_start).min(INTERIOR) + 2 * BORDER;
            let cols = (width - col_start).min(INTERIOR) + 2 * BORDER;

            let cfa_ptr = planes[5].as_mut_ptr() as usize;
            par_tile_rows(BORDER, rows - BORDER, |row| {
                let source = (row_start + row - BORDER) * width + col_start;
                let dest = row * STRIDE + BORDER;
                #[allow(unsafe_code)]
                unsafe {
                    let cfa = std::slice::from_raw_parts_mut(cfa_ptr as *mut f32, PLANE);
                    for col in 0..cols - 2 * BORDER {
                        cfa[dest + col] = gamma(revscaler * input[source + col], &tables.forward);
                    }
                }
            });
            directional(planes, rows, cols, filters, packed_input);
            reconstruct(
                planes,
                rows,
                cols,
                [row_start, col_start],
                [height, width],
                filters,
            );

            let first_row = tile_row == 0;
            let last_row = tile_row + 1 == tile_rows;
            let first_col = tile_col == 0;
            let last_col = tile_col + 1 == tile_cols;
            let bounds = [
                if first_row { 6 } else { 0 },
                rows - if last_row { 6 } else { 0 },
                if first_col { 6 } else { 0 },
                cols - if last_col { 6 } else { 0 },
            ];
            for _ in 0..medians {
                median_pass(planes, differences, rows, cols, bounds, filters);
            }
            let ptrs = plane_ptrs(planes);
            par_tile_rows(BORDER, rows - BORDER, |row| {
                #[allow(unsafe_code)]
                unsafe {
                    for col in BORDER..cols - BORDER {
                        let i = row * STRIDE + col;
                        *plane_mut(ptrs, color(filters, row, col)).get_unchecked_mut(i) =
                            plane_ref(ptrs, 5)[i];
                    }
                }
            });
            for _ in 0..refinements {
                if let Some(kernel) = kernel {
                    refine(planes, bounds, filters, |value| kernel.reciprocal(value), Some(kernel));
                } else {
                    refine(planes, bounds, filters, refine_reciprocal, None);
                }
            }
            let trim = |edge| if edge { BORDER } else { OVERLAP };
            let row_begin = BORDER + trim(first_row);
            let row_end = rows - BORDER - trim(last_row);
            let col_begin = BORDER + trim(first_col);
            let col_end = cols - BORDER - trim(last_col);
            let ptrs = plane_ptrs(planes);
            par_tile_rows(row_begin, row_end, |row| {
                #[allow(unsafe_code)]
                unsafe {
                    for col in col_begin..col_end {
                        let i = row * STRIDE + col;
                        let j = 4 * ((row_start + row - BORDER) * width + col_start + col - BORDER);
                        let dest = std::slice::from_raw_parts_mut((output_ptr as *mut f32).add(j), 4);
                        for c in 0..3 {
                            dest[c] = (scaler * gamma(plane_ref(ptrs, c)[i], &tables.inverse)).max(0.0);
                        }
                        dest[3] = 0.0;
                    }
                }
            });
        }
        SERIAL_ROWS.set(false);
    });
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{method, process, Ctx, Data, ImgFacts, Roi};

    // Grouped by input case, then CFA phase, then refinement 0 through 4.
    const DIGESTS: &str = include_str!("../tests/lmmse-shipped-digests.txt");
    pub(crate) const CASES: [(usize, usize, f32, i32, i32); 13] = [
        (33, 35, 1.0, -42, 128),
        (119, 95, 0.75, -42, 128),
        (289, 257, 1.25, -42, 128),
        (289, 257, 1.0, 0, 256),
        (16, 17, 1.0, -42, 128),
        (128, 130, 1.25, 0, 256),
        (34, 42, 1.0, -42, 128),
        (35, 42, 1.0, -42, 128),
        (36, 42, 1.0, -42, 128),
        (37, 42, 1.0, -42, 128),
        (38, 42, 1.0, -42, 128),
        (39, 42, 1.0, -42, 128),
        (40, 42, 1.0, -42, 128),
    ];
    pub(crate) const PHASES: [u32; 4] = [0x94949494, 0x61616161, 0x49494949, 0x16161616];

    pub(crate) fn compare(name: &str, values: &[f32], digest: &str) {
        if let Some(root) = std::env::var_os("LX_BAYER_ORACLE_BITS") {
            let path = std::path::Path::new(&root)
                .join("advanced")
                .join(format!("{name}.f32"));
            let bytes =
                std::fs::read(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()));
            assert_eq!(bytes.len(), values.len() * 4, "{name}");
            for (lane, (actual, expected)) in values.iter().zip(bytes.chunks_exact(4)).enumerate() {
                assert_eq!(
                    actual.to_bits(),
                    u32::from_le_bytes(expected.try_into().unwrap()),
                    "{name}, lane {lane}"
                );
            }
        }
        let hash = values.iter().fold(0xcbf29ce484222325u64, |hash, value| {
            (hash ^ u64::from(value.to_bits())).wrapping_mul(0x100000001b3)
        });
        assert_eq!(hash, u64::from_str_radix(digest, 16).unwrap(), "{name}");
    }

    #[test]
    fn gamma_tables_match_shipped_darktable() {
        let tables = gamma_tables();
        compare("lmmse-gamma-forward", &tables.forward, "3a8be1466a99e804");
        compare("lmmse-gamma-inverse", &tables.inverse, "10dd5434812218b5");
        println!("131072 shipped gamma values match");
    }

    #[test]
    fn all_refinements_match_32_thread_darktable() {
        let mut digests = DIGESTS.split_ascii_whitespace();
        let mut lanes = 0;
        for (case, (width, height, scaler, offset, divisor)) in CASES.into_iter().enumerate() {
            let input: Vec<_> = (0..height)
                .flat_map(|y| {
                    (0..width).map(move |x| {
                        let sample = ((17 * x + 31 * y + 7 * x * y) % 173) as i32;
                        (sample + offset) as f32 / divisor as f32
                    })
                })
                .collect();
            let roi = Roi::new(0, 0, width as i64, height as i64);
            for (phase, filters) in PHASES.into_iter().enumerate() {
                for mode in 0..5 {
                    let mut output = vec![0.0; width * height * 4];
                    if scaler < 1.0 {
                        // The worker accepts this direct input, while the module
                        // clamps its processed maximum to a minimum of one.
                        demosaic(&mut output, &input, width, height, filters, mode, scaler);
                    } else {
                        let ctx = Ctx {
                            processed_maximum: [scaler; 4],
                            ..Ctx::full(filters)
                        };
                        let data = Data {
                            demosaicing_method: method::LMMSE,
                            lmmse_refine: mode,
                            ..Data::default()
                        };
                        let result = process(
                            &data,
                            &ctx,
                            &ImgFacts::default(),
                            &roi,
                            &input,
                            &roi,
                            &mut output,
                        )
                        .unwrap();
                        assert_eq!(result.method, method::LMMSE);
                    }
                    compare(
                        &format!("{case}-{phase}-lmmse-{mode}"),
                        &output,
                        digests.next().unwrap(),
                    );
                    lanes += output.len();
                }
            }
        }
        assert!(digests.next().is_none());
        println!(
            "{} shipped outputs and {lanes} f32 lanes match",
            CASES.len() * PHASES.len() * 5
        );
    }
}
