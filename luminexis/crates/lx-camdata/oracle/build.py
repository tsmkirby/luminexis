"""Build a separate probe linked to the existing bridge and darktable DLL."""
import json
import os
from pathlib import Path
import subprocess
import sys

dt, runtime, out = (Path(value).resolve() for value in sys.argv[1:])
out.mkdir(parents=True, exist_ok=True)
tmp = out / "gcc-tmp"
tmp.mkdir(exist_ok=True)
env = os.environ | {key: str(tmp) for key in ("TMP", "TEMP", "TMPDIR")}
entries = json.loads((dt / "build/compile_commands.json").read_text())
entry = next(row for row in entries if row["file"].endswith("/introspection_denoiseprofile.c"))
flags = entry["command"].split(" -o ", 1)[0].split()
flags = flags[:flags.index("-include")]
here = Path(__file__).resolve().parent
subprocess.run([
    *flags, "-I" + str(here.parents[1] / "lx-dtbridge/c"),
    str(here / "capture.c"),
    str(dt / "install/bin/libdarktable.dll"),
    str(runtime / "bin/dtbridge.dll"),
    "-lglib-2.0", "-lintl", "-o", str(out / "capture.exe"),
], check=True, env=env, timeout=600)
