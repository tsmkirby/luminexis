use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard};

pub fn workers() -> usize {
    worker_count(std::env::var("LX_THREADS").ok().as_deref(),
        std::thread::available_parallelism().map_or(1, usize::from))
}

fn worker_count(raw: Option<&str>, available: usize) -> usize {
    match raw.and_then(|s| s.trim().parse::<usize>().ok()) {
        None | Some(0) => available,
        Some(n) => n.min(available),
    }
}

#[test]
fn library_defaults_to_all_logical_cpus() {
    for value in [None, Some("0"), Some(""), Some("bad"), Some("64")] {
        assert_eq!(worker_count(value, 32), 32);
    }
    assert_eq!(worker_count(Some(" 8 "), 32), 8);
    assert_eq!(worker_count(Some("1"), 32), 1);
}

/// Limits how many bytes of photos the workers hold in memory together. With
/// one whole RAW file per worker, a scan would hold more than a gigabyte.
pub struct ReadBudget {
    limit: u64,
    used: Mutex<u64>,
    freed: Condvar,
}

/// Bytes counted against a [`ReadBudget`] until this is dropped.
pub struct Claim<'a> {
    budget: &'a ReadBudget,
    bytes: u64,
}

impl ReadBudget {
    /// 69 RAW files of 38 MB scan as fast as without a limit, with 32 workers.
    /// 512 MB takes 14 % longer and 256 MB 44 % (P8-64).
    pub fn new() -> Self {
        Self::with_limit(768 << 20)
    }

    fn with_limit(limit: u64) -> Self {
        Self { limit, used: Mutex::new(0), freed: Condvar::new() }
    }

    fn used(&self) -> MutexGuard<'_, u64> {
        self.used.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Wait until `bytes` fit. A file above the limit waits until it is alone.
    pub fn claim(&self, bytes: u64) -> Claim<'_> {
        let mut used = self.used();
        while *used != 0 && used.saturating_add(bytes) > self.limit {
            used = self.freed.wait(used).unwrap_or_else(|poisoned| poisoned.into_inner());
        }
        *used += bytes;
        Claim { budget: self, bytes }
    }
}

impl Drop for Claim<'_> {
    fn drop(&mut self) {
        *self.budget.used() -= self.bytes;
        self.budget.freed.notify_all();
    }
}

#[test]
fn read_budget_is_kept_and_large_files_still_pass() {
    let budget = ReadBudget::with_limit(100);
    let held = std::sync::atomic::AtomicU64::new(0);
    // 250 is above the limit on its own; zero-byte files need no room.
    let sizes: Vec<u64> = (0..200).map(|i| [30, 60, 0, 250, 45][i % 5]).collect();
    let done = map(&sizes, None, |&bytes| {
        let claim = budget.claim(bytes);
        let total = held.fetch_add(bytes, Ordering::SeqCst) + bytes;
        // A large file may start while an empty one holds its claim of nothing.
        // Files that broke the limit together are seen by the last one to add.
        assert!(total <= 100 || total == bytes || bytes == 0, "{total} bytes held together");
        std::thread::yield_now();
        held.fetch_sub(bytes, Ordering::SeqCst);
        drop(claim);
        bytes
    });
    assert_eq!(done, sizes.iter().map(|&bytes| Some(bytes)).collect::<Vec<_>>());
    assert_eq!(*budget.used(), 0);
}

/// Map `items` in parallel, preserving order. A cancelled flag stops remaining work.
pub fn map<T, R, F>(items: &[T], cancel: Option<&AtomicBool>, f: F) -> Vec<Option<R>>
where
    T: Sync,
    R: Send,
    F: Fn(&T) -> R + Sync,
{
    if items.is_empty() {
        return Vec::new();
    }
    let n = workers().min(items.len()).max(1);
    if n == 1 {
        return items
            .iter()
            .map(|item| {
                if cancel.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
                    None
                } else {
                    Some(f(item))
                }
            })
            .collect();
    }
    // Files differ in size, so each worker takes the next free item.
    let next = AtomicUsize::new(0);
    let mut results: Vec<Option<R>> = std::iter::repeat_with(|| None).take(items.len()).collect();
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..n)
            .map(|_| {
                scope.spawn(|| {
                    let mut done = Vec::new();
                    while !cancel.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
                        let index = next.fetch_add(1, Ordering::Relaxed);
                        let Some(item) = items.get(index) else { break };
                        done.push((index, f(item)));
                    }
                    done
                })
            })
            .collect();
        for worker in workers {
            for (index, result) in worker.join().unwrap_or_default() {
                results[index] = Some(result);
            }
        }
    });
    results
}
