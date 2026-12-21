"""Dump RAW-backed Fit and full denoise input taps through the shipped CLI."""
import argparse
import hashlib
import os
import shutil
import struct
import subprocess
import sys
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parents[3] / "bench"))
from make_xmp import make_xmp

parser = argparse.ArgumentParser(description="Capture the denoise module's camera RGB input from RAW exports")
parser.add_argument("darktable", type=Path)
parser.add_argument("work", type=Path)
parser.add_argument("--image", action="append", required=True, metavar="LABEL=RAW")
args = parser.parse_args()

root = args.work.resolve() / "raw"
install = args.darktable.resolve() / "install"
sources = {}
for image in args.image:
    tag, raw = image.split("=", 1)
    if not tag or not all(c.isalnum() or c in "-_" for c in tag):
        parser.error("image labels must contain only letters, numbers, hyphens or underscores")
    sources[tag] = Path(raw).resolve()


def digest(path):
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def params():
    return (
        struct.pack("<14fi", 1, 3, 1, 1, 0, 0, 0.1, 1,
                    0.0001, 0.0001, 0.0001, 0, 0, 0, 1)
        + struct.pack("<84f", *([i / 6 for i in range(7)] * 6), *([0.5] * 42))
        + struct.pack("<5i", 1, 1, 1, 0, 1)
    )



for tag, original in sources.items():
    checksum = digest(original)
    print("hash before", tag, checksum, flush=True)
    work = root / tag
    raw = work / ("input" + original.suffix)
    try:
        work.mkdir(parents=True, exist_ok=True)
        cfg, cache = work/"cfg", work/"cache"
        cfg.mkdir(exist_ok=True)
        cache.mkdir(exist_ok=True)
        shutil.copyfile(original, raw)
        assert digest(raw) == checksum
        xmp = work/"input.xmp"
        make_xmp(xmp, [("denoiseprofile",12,params().hex())])
        for label in ("fit","full"):
            output = work / label
            output.mkdir(exist_ok=True)
            cmd = [install/"bin/darktable-cli.exe", raw, xmp, output/"render.jpg"]
            if label == "fit":
                cmd += ["--width","1600","--height","1600"]
            cmd += ["--hq","false" if label == "fit" else "true","--apply-custom-presets","false","--core",
                    "--datadir",install/"share/darktable","--configdir",cfg,"--cachedir",cache,
                    "--dumpdir",output,"--library",":memory:","--conf","write_sidecar_files=never",
                    "--threads","8","--disable-opencl","--dump-pipe","denoiseprofile","-d","perf"]
            with (output/"export.log").open("w") as log:
                subprocess.run([a.as_posix() if isinstance(a,Path) else a for a in cmd],
                    env=os.environ | {"OMP_NUM_THREADS":"8","OMP_DYNAMIC":"FALSE"},
                    stdout=log,stderr=subprocess.STDOUT,creationflags=subprocess.CREATE_NO_WINDOW,
                    check=True,timeout=600)
            captures=list(output.rglob("*denoiseprofile*in*.pfm"))
            assert len(captures) == 1, captures
            with captures[0].open("rb") as source, (output/"input.f32").open("wb") as dest:
                assert source.readline().strip() == b"PF"
                width,height=map(int,source.readline().split())
                assert source.readline().strip() == b"-1.0"
                start=source.tell()
                rgba=bytearray(width*16)
                for row in range(height-1,-1,-1):
                    source.seek(start+row*width*12)
                    rgb=source.read(width*12)
                    for channel in range(3):
                        for byte in range(4):
                            rgba[4*channel+byte::16]=rgb[4*channel+byte::12]
                    dest.write(rgba)
            print(tag,label,width,height,flush=True)
    finally:
        after = digest(original)
        print("hash after", tag, after, flush=True)
        assert after == checksum
        if raw.is_file():
            assert digest(raw) == checksum
