use std::sync::atomic::{AtomicBool, Ordering};

pub fn workers() -> usize {
    std::env::var("LX_THREADS")
        .ok()
        .and_then(|value| value.parse().ok())
        .filter(|&n: &usize| n > 0)
        .unwrap_or(1)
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
