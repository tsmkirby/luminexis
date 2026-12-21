"""Build the offscreen capture harness against the shipped build's headers."""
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
entry = next(row for row in commands if row["file"].endswith("/introspection_denoiseprofile.c"))
# The command contains absolute includes and a final output/source suffix.
flags = entry["command"].split(" -o ", 1)[0].split()
flags = flags[:flags.index("-include")]
subprocess.run([
    *flags, str(Path(__file__).with_name("capture.c")),
    str(dt / "install/bin/libdarktable.dll"),
    "-lintl", "-o", str(out / "capture.exe"),
], check=True, env=env, timeout=600)
