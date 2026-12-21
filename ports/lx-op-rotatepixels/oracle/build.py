"""Build a separate capture executable using the pinned s4 headers."""
import json
import os
from pathlib import Path
import shlex
import subprocess
import sys

dt = Path(sys.argv[1]).resolve()
out = Path(sys.argv[2]).resolve()
out.mkdir(parents=True, exist_ok=True)
tmp = out / "gcc-tmp"
tmp.mkdir(exist_ok=True)
env = os.environ | {key: str(tmp) for key in ("TMP", "TEMP", "TMPDIR")}
env["PATH"] = str(Path(sys.executable).parent) + os.pathsep + env["PATH"]
rows = json.loads((dt / "build/compile_commands.json").read_text())
entry = next(row for row in rows if row["file"].endswith("/introspection_rotatepixels.c"))
flags = shlex.split(entry["command"].replace(chr(92), "/").split(" -o ", 1)[0])
prefix = flags[:flags.index("-include")]
for name in ("capture", "corpus"):
    subprocess.run([
        *prefix, str(Path(__file__).with_name(f"{name}.c")),
        str(dt / "install/bin/libdarktable.dll"),
        "-lintl", "-lglib-2.0", "-o", str(out / f"{name}.exe"),
    ], check=True, env=env, timeout=600)
if "--dump-lowering" in sys.argv[3:]:
    subprocess.run([
        *flags, "-fdump-tree-optimized=" + str(out / "rotatepixels.gimple"),
        "-c", entry["file"], "-o", str(out / "lowering.obj"),
    ], check=True, env=env, timeout=600)
