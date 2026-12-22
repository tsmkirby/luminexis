// SPDX-License-Identifier: LGPL-2.1-or-later
//! Persistent workers for RawSpeed row and tile bands.
//!
//! `std::thread::scope` starts a new OS thread for every decode. The archive
//! keeps OpenMP workers alive, so short files lose that startup cost here.

#![allow(unsafe_code)]

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread::{self, JoinHandle};

struct Job {
    work: *const (),
    call: unsafe fn(*const (), usize),
    workers: usize,
}

// The caller keeps the borrowed callback alive until every worker finishes.
unsafe impl Send for Job {}

struct Shared {
    generation: AtomicU64,
    finished: AtomicUsize,
    workers: AtomicUsize,
    stop: AtomicBool,
    job: Mutex<Option<Job>>,
    wake: Condvar,
    parked: Mutex<()>,
    done: Condvar,
    done_lock: Mutex<()>,
}

struct Pool {
    workers: usize,
    shared: Arc<Shared>,
    threads: Vec<JoinHandle<()>>,
}

impl Pool {
    fn start(workers: usize) -> Self {
        let shared = Arc::new(Shared {
            generation: AtomicU64::new(0),
            finished: AtomicUsize::new(0),
            workers: AtomicUsize::new(workers),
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
                    .name(format!("lx-rawspeed-{index}"))
                    .spawn(move || worker_loop(shared, index))
                    .expect("RawSpeed worker")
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
        unsafe fn call(ptr: *const (), index: usize) {
            let work = &*ptr.cast::<&(dyn Fn(usize) + Sync)>();
            work(index);
        }
        {
            let mut job = self.shared.job.lock().unwrap();
            *job = Some(Job {
                work: (&work as *const &(dyn Fn(usize) + Sync)).cast(),
                call,
                workers: self.workers,
            });
        }
        self.shared.workers.store(self.workers, Ordering::Relaxed);
        self.shared.finished.store(0, Ordering::Relaxed);
        self.shared.generation.fetch_add(1, Ordering::Release);
        self.shared.wake.notify_all();
        work(0);
        let mut spins = 0u32;
        while self.shared.finished.load(Ordering::Acquire) + 1 < self.workers {
            if spins < 2048 {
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

/// Apply `work` to each disjoint mutable item on the persistent pool.
pub(crate) fn map_mut<T, R>(
    items: &mut [T],
    workers: usize,
    work: impl Fn(usize, &mut T) -> R + Sync,
) -> Vec<R>
where
    T: Send,
    R: Send,
{
    let workers = workers.max(1).min(items.len().max(1));
    if workers == 1 {
        return items
            .iter_mut()
            .enumerate()
            .map(|(index, item)| work(index, item))
            .collect();
    }
    let mut results: Vec<Option<R>> = (0..items.len()).map(|_| None).collect();
    let item_ptr = items.as_mut_ptr() as usize;
    let result_ptr = results.as_mut_ptr() as usize;
    let len = items.len();
    let next = AtomicUsize::new(0);
    run(workers, |_| {
        loop {
            let index = next.fetch_add(1, Ordering::Relaxed);
            if index >= len {
                break;
            }
            // Each worker writes a distinct item and result slot.
            unsafe {
                let item = &mut *(item_ptr as *mut T).add(index);
                let slot = &mut *(result_ptr as *mut Option<R>).add(index);
                *slot = Some(work(index, item));
            }
        }
    });
    results.into_iter().map(Option::unwrap).collect()
}

impl Drop for Pool {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        self.shared.generation.fetch_add(1, Ordering::Release);
        self.shared.wake.notify_all();
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}

fn worker_loop(shared: Arc<Shared>, index: usize) {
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
            if spins < 4096 {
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
            job.as_ref()
                .map(|job| (job.work, job.call, job.workers))
        };
        if let Some((work, call, workers)) = job {
            if index < workers {
                unsafe { call(work, index) };
            }
            if shared.finished.fetch_add(1, Ordering::AcqRel) + 2 >= workers {
                let _guard = shared.done_lock.lock().unwrap();
                shared.done.notify_one();
            }
        }
    }
}

fn pool_slot() -> &'static Mutex<Pool> {
    static POOL: OnceLock<Mutex<Pool>> = OnceLock::new();
    POOL.get_or_init(|| Mutex::new(Pool::start(1)))
}

/// Run `work(0..workers)` on persistent threads. Worker 0 is the caller.
pub(crate) fn run(workers: usize, work: impl Fn(usize) + Sync) {
    let workers = workers.max(1);
    let mut pool = pool_slot().lock().unwrap();
    if pool.workers != workers {
        *pool = Pool::start(workers);
    }
    pool.run(&work);
}
