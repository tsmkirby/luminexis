"""Generate CPU timing XMPs in the ignored worktree target directory."""
from pathlib import Path
import struct
import sys

crate = Path(__file__).resolve().parents[1]
root = crate.parents[1]
sys.path.insert(0, str(root / "bench"))
from make_xmp import make_xmp

out = crate / "target/cref/full"
out.mkdir(parents=True, exist_ok=True)
for name, algorithm in (("gaussian", 0), ("bilateral", 1)):
    params = struct.pack("<i8fIfi", 0, 100, 50, 0, -50, 0, 50, 100, 50,
                         127, 1e-6, algorithm)
    make_xmp(out / (name + ".xmp"), [("shadhi", 5, params.hex())])
