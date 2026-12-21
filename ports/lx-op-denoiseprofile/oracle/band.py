"""Capture one wavelet band using the installed darktable OpenCL program."""
import os
from pathlib import Path
import struct
import subprocess
import sys

install = Path(sys.argv[1]).resolve() / "install"
work = Path(sys.argv[2]).resolve()
config, cache = work / "cl-config", work / "cl-cache"
config.mkdir(exist_ok=True)
cache.mkdir(exist_ok=True)
source, output = work / "band-input.f32", work / "band-opencl.f32"
params = work / "band-params.bin"
params.write_bytes(
    struct.pack("<14fi", 1, 7, 1, 1, 0, 0, 0.1, 1, 0.0001, 0.0001, 0.0001, 0, 0, 0, 1)
    + struct.pack("<84f", *([i / 6 for i in range(7)] * 6), *([0.5] * 42))
    + struct.pack("<5i", 1, 1, 1, 1, 0)
)
with source.open("wb") as file:
    for y in range(9):
        for x in range(13):
            edge = 19 if x >= 6 else 0
            file.write(struct.pack("<4f", edge + (x % 4) * 0.25,
                                   edge + (y % 3) * 0.5,
                                   edge + ((x + y) % 5) * 0.125, x + y))
env = os.environ | {"PATH": str(install / "bin") + os.pathsep + os.environ["PATH"]}
subprocess.run([str(arg) for arg in [
    work / "capture.exe", install / "lib/darktable/plugins/libdenoiseprofile.dll",
    params, source, output, 13, 9, 8, 1,
    install / "share/darktable", config, cache, "band",
]], env=env, check=True, timeout=600)
assert output.stat().st_size == 13 * 9 * 4 * 4 * 3
