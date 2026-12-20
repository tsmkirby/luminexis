use lx_dtbridge::Engine;
use std::{path::Path, sync::Barrier, thread};

#[test]
fn concurrent_starts_have_one_owner() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let scratch =
        Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("ownership-{}", std::process::id()));
    std::fs::create_dir(&scratch).unwrap();
    let gate = Barrier::new(2);
    let results = thread::scope(|scope| {
        let start = |index: usize| {
            let data = scratch.join(index.to_string());
            gate.wait();
            Engine::start(
                root.join("../../runtime/darktable"),
                data.join("config"),
                data.join("cache"),
            )
        };
        let first = scope.spawn(move || start(0));
        let second = start(1);
        [first.join().unwrap(), second]
    });
    for r in &results {
        if let Err(e) = r {
            assert_eq!(e.to_string(), "darktable engine already active");
        }
    }
    assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
    drop(results);
    std::fs::remove_dir_all(scratch).unwrap();
}
