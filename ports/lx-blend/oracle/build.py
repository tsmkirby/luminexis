"""Build the blend and mask capture drivers against the shipped darktable DLL."""
import json
import os
from pathlib import Path
import subprocess
import sys


dt = Path(sys.argv[1]).resolve()
out = Path(sys.argv[2]).resolve()
out.mkdir(parents=True, exist_ok=True)
tmp = out / "gcc-tmp"
tmp.mkdir(exist_ok=True)
env = os.environ | {key: str(tmp) for key in ("TMP", "TEMP", "TMPDIR")}
commands = json.loads((dt / "build/compile_commands.json").read_text())
entry = next(row for row in commands if row["file"].replace("\\", "/").endswith("/blendif_raw.c"))
flags = entry["command"].split(" -o ", 1)[0].split()
compiler_bin = Path(flags[0]).parent
env["PATH"] = str(compiler_bin) + os.pathsep + env["PATH"]
# The optional names select drivers. Preserve the RAW-only default.
for driver in sys.argv[3:] or ["raw"]:
    subprocess.run([
        *flags, "-fno-fast-math", str(Path(__file__).with_name(driver + ".c")),
        str(dt / "install/bin/libdarktable.dll"), "-lintl",
        *(["-llcms2"] if driver == "color" else []),
        *(["-lglib-2.0"] if driver in {"refinement", "registration"} else []),
        "-o", str(out / ("capture-" + driver + ".exe")),
    ], check=True, env=env, timeout=600)
