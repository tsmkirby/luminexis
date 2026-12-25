use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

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
