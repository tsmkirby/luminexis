//! Fixed 32-thread static partition matching libgomp on the oracle machine.
//!
//! darktable 5.6.2 AMaZE (`schedule(static) collapse(2)`) and LMMSE
//! (`schedule(simd:static) collapse(2)`) both assign contiguous blocks of the
//! collapsed tile index. Default `simd:static` on GCC 16.2 / libgomp uses the
//! same remainder split as plain `schedule(static)`: the first `n % 32`
//! threads take one extra iteration.

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread::{self, JoinHandle};

pub(crate) const THREADS: usize = 32;

pub(crate) fn static_range(n: usize, tid: usize) -> std::ops::Range<usize> {
    if n == 0 || tid >= THREADS {
        return 0..0;
    }
    let q = n / THREADS;
    let r = n % THREADS;
    if tid < r {
        let start = tid * (q + 1);
        start..start + q + 1
    } else {
        let start = r * (q + 1) + (tid - r) * q;
        start..start + q
    }
}

#[allow(unsafe_code)]
struct Job {
    work: *const (),
    call: unsafe fn(*const (), usize),
}

#[allow(unsafe_code)]
unsafe impl Send for Job {}

struct Shared {
    generation: AtomicU64,
    finished: AtomicUsize,
    stop: AtomicBool,
    job: Mutex<Option<Job>>,
    wake: Condvar,
    parked: Mutex<()>,
    done: Condvar,
    done_lock: Mutex<()>,
    real: usize,
}

struct Pool {
    real: usize,
    shared: Arc<Shared>,
    threads: Vec<JoinHandle<()>>,
}

impl Pool {
    fn start(real: usize) -> Self {
        let real = real.max(1);
        let shared = Arc::new(Shared {
            generation: AtomicU64::new(0),
            finished: AtomicUsize::new(0),
            stop: AtomicBool::new(false),
            job: Mutex::new(None),
            wake: Condvar::new(),
            parked: Mutex::new(()),
            done: Condvar::new(),
            done_lock: Mutex::new(()),
            real,
        });
        let threads = (1..real)
            .map(|index| {
                let shared = Arc::clone(&shared);
                thread::Builder::new()
                    .name(format!("lx-omp32-{index}"))
                    .spawn(move || worker_loop(shared, index))
                    .expect("AMaZE/LMMSE worker")
            })
            .collect();
        Self {
            real,
            shared,
            threads,
        }
    }

    fn run(&self, work: &(dyn Fn(usize) + Sync)) {
        if self.real == 1 {
            for tid in 0..THREADS {
                work(tid);
            }
            return;
        }
        #[allow(unsafe_code)]
        unsafe fn call(ptr: *const (), index: usize) {
            let work = &*ptr.cast::<&(dyn Fn(usize) + Sync)>();
            work(index);
        }
        {
            let mut job = self.shared.job.lock().unwrap();
            *job = Some(Job {
                work: (&work as *const &(dyn Fn(usize) + Sync)).cast(),
                call,
            });
        }
        self.shared.finished.store(0, Ordering::Relaxed);
        self.shared.generation.fetch_add(1, Ordering::Release);
        self.shared.wake.notify_all();
        run_slice(work, 0, self.real);
        let mut spins = 0u32;
        while self.shared.finished.load(Ordering::Acquire) + 1 < self.real {
            spins = spins.saturating_add(1);
            if spins < 1024 {
                std::hint::spin_loop();
            } else {
                let guard = self.shared.done_lock.lock().unwrap();
                if self.shared.finished.load(Ordering::Acquire) + 1 < self.real {
                    drop(self.shared.done.wait(guard));
                }
            }
        }
    }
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

fn run_slice(work: &(dyn Fn(usize) + Sync), index: usize, real: usize) {
    let mut tid = index;
    while tid < THREADS {
        work(tid);
        tid += real;
    }
}

fn worker_loop(shared: Arc<Shared>, index: usize) {
    let mut seen = 0u64;
    loop {
        let mut parked = shared.parked.lock().unwrap();
        while shared.generation.load(Ordering::Acquire) == seen && !shared.stop.load(Ordering::Acquire)
        {
            parked = shared.wake.wait(parked).unwrap();
        }
        drop(parked);
        if shared.stop.load(Ordering::Acquire) {
            return;
        }
        seen = shared.generation.load(Ordering::Acquire);
        let job = {
            let guard = shared.job.lock().unwrap();
            guard.as_ref().map(|job| (job.work, job.call))
        };
        if let Some((work, call)) = job {
            #[allow(unsafe_code)]
            unsafe {
                let real = shared.real;
                let mut tid = index;
                while tid < THREADS {
                    call(work, tid);
                    tid += real;
                }
            }
        }
        if shared.finished.fetch_add(1, Ordering::AcqRel) + 2 >= shared.real {
            let _guard = shared.done_lock.lock().unwrap();
            shared.done.notify_one();
        }
    }
}

fn pool_slot() -> &'static Mutex<Pool> {
    static POOL: OnceLock<Mutex<Pool>> = OnceLock::new();
    POOL.get_or_init(|| Mutex::new(Pool::start(1)))
}

pub(crate) fn run_virtual_workers(work: impl Fn(usize) + Sync) {
    let real = lx_par::threads().min(THREADS).max(1);
    if real == 1 {
        for tid in 0..THREADS {
            work(tid);
        }
        return;
    }
    let mut pool = pool_slot().lock().unwrap();
    if pool.real != real {
        *pool = Pool::start(real);
    }
    pool.run(&work);
}
