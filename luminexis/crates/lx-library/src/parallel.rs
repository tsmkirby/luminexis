use std::sync::atomic::{AtomicBool, Ordering};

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
    let chunk = items.len().div_ceil(n);
    std::thread::scope(|scope| {
        let mut joins = Vec::new();
        for slice in items.chunks(chunk) {
            let f = &f;
            joins.push(scope.spawn(move || {
                slice
                    .iter()
                    .map(|item| {
                        if cancel.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
                            None
                        } else {
                            Some(f(item))
                        }
                    })
                    .collect::<Vec<_>>()
            }));
        }
        joins
            .into_iter()
            .flat_map(|join| join.join().unwrap_or_default())
            .collect()
    })
}
