"""Compare both original GreyCard modules in place. Argument: GreyCard's crates directory."""
import os
from pathlib import Path
import subprocess
import sys

port = Path(__file__).resolve().parent
gc = Path(sys.argv[1]).resolve(strict=True)
root = Path(os.environ["CARGO_TARGET_DIR"]) / "retouch-oracle"
(root / "src").mkdir(parents=True, exist_ok=True)
(root / "Cargo.toml").write_text(f"""[package]
name="retouch-oracle"
version="0.1.0"
edition="2024"
[dependencies]
serde={{version="1",features=["derive"]}}
rayon="1"
lx-gc-retouch={{path="{port.as_posix()}"}}
""", encoding="utf8")
source = (port / "oracle.rs").read_text(encoding="utf8")
(root / "src/main.rs").write_text(source.replace("@GC@", gc.as_posix()), encoding="utf8")
subprocess.run(["cargo", "build", "--offline", "--release"], cwd=root, check=True)
results = []
for workers in ["1", "8"]:
    env = dict(os.environ, LX_THREADS=workers, RAYON_NUM_THREADS=workers)
    results.append(subprocess.check_output(
        ["cargo", "run", "--offline", "--release", "--quiet"], cwd=root, env=env))
    print(workers, results[-1].decode().strip())
assert results[0] == results[1], "worker-dependent output"
