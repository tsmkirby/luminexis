"""Time the shipped OpenCL demosaic stage on a synthetic Bayer DNG."""
from array import array
import argparse
import hashlib
import os
import re
from pathlib import Path
import struct
import subprocess


INSTALL = Path("C:/Dev/LUMINEXIS/spikes/s4_dt_build/install")
WORK = Path(__file__).resolve().parents[1] / "target" / "bayer-opencl"
METHODS = (0, 2, 3, 4, 2053)


def dng(path):
    """Write a little-endian, uncompressed CFA TIFF with DNG tags."""
    w, h = 2048, 1536
    tags = []

    def numbers(tag, kind, code, *values):
        tags.append((tag, kind, len(values), struct.pack("<" + code * len(values), *values)))

    def text(tag, value):
        data = value.encode("ascii") + b"\0"
        tags.append((tag, 2, len(data), data))

    def rationals(tag, kind, *values):
        tags.append((tag, kind, len(values) // 2, struct.pack("<" + "i" * len(values), *values)))

    for tag, value in [(256, w), (257, h), (273, 0), (278, h), (279, w * h * 2), (50717, 4095)]:
        numbers(tag, 4, "I", value)
    for tag, value in [(258, 16), (259, 1), (262, 32803), (274, 1), (277, 1), (284, 1),
                       (50711, 1), (50714, 0), (50778, 21)]:
        numbers(tag, 3, "H", value)
    text(271, "Luminex")
    text(272, "Synthetic")
    text(50708, "Luminex Synthetic")
    numbers(33421, 3, "H", 2, 2)
    numbers(33422, 1, "B", 0, 1, 1, 2)
    numbers(50706, 1, "B", 1, 4, 0, 0)
    numbers(50707, 1, "B", 1, 1, 0, 0)
    numbers(50710, 1, "B", 0, 1, 2)
    rationals(50721, 10, 1, 1, 0, 1, 0, 1, 0, 1, 1, 1, 0, 1, 0, 1, 0, 1, 1, 1)
    rationals(50728, 5, 1, 1, 1, 1, 1, 1)
    tags.sort()
    header = bytearray(b"II" + struct.pack("<HIH", 42, 8, len(tags)) + bytes(12 * len(tags) + 4))
    for i, (tag, kind, count, data) in enumerate(tags):
        if len(data) > 4:
            offset = len(header)
            header.extend(data)
            if len(header) % 2:
                header.append(0)
            data = struct.pack("<I", offset)
        struct.pack_into("<HHI4s", header, 10 + 12 * i, tag, kind, count, data.ljust(4, b"\0"))
    strip = next(i for i, tag in enumerate(tags) if tag[0] == 273)
    struct.pack_into("<I", header, 18 + 12 * strip, len(header))
    with path.open("xb") as stream:
        stream.write(header)
        array("H", ((17 * x + 31 * y + 7 * x * y) % 173 * 20
                    for y in range(h) for x in range(w))).tofile(stream)


def sidecar(path, mode):
    params = struct.pack("<ifiiiffffifi", 0, 0, 0, mode, 1, 0.2, 0, 0.4, 0, 8, 0, 0)
    path.write_text(f"""<?xml version="1.0" encoding="UTF-8"?>
<x:xmpmeta xmlns:x="adobe:ns:meta:"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
<rdf:Description rdf:about="" xmlns:darktable="http://darktable.sf.net/" darktable:xmp_version="5"
 darktable:raw_params="0" darktable:auto_presets_applied="0" darktable:history_end="1">
<darktable:history><rdf:Seq>
<rdf:li darktable:num="0" darktable:operation="demosaic" darktable:enabled="1" darktable:modversion="6"
 darktable:params="{params.hex()}" darktable:multi_name="" darktable:multi_priority="0" />
</rdf:Seq></darktable:history></rdf:Description></rdf:RDF></x:xmpmeta>
""", encoding="utf-8")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--preview", action="store_true", help="request a 768×576 low-quality export")
    parser.add_argument("--repeats", type=int, default=3)
    cli = parser.parse_args()
    WORK.mkdir(parents=True, exist_ok=True)
    # Reuse the source as read-only on repeated runs and isolate new output files.
    source = WORK / "synthetic.dng"
    if not source.exists():
        dng(source)
    before = hashlib.sha256(source.read_bytes()).hexdigest()
    env = dict(os.environ, PATH="C:/msys64/ucrt64/bin;" + os.environ["PATH"])
    try:
        for mode in METHODS:
            xmp = WORK / f"{mode}.xmp"
            sidecar(xmp, mode)
            for run in range(cli.repeats):
                attempt = WORK / f"{mode}-{run}-{'preview' if cli.preview else 'full'}"
                suffix = 1
                while attempt.with_suffix(".tif").exists():
                    attempt = attempt.with_name(f"{attempt.stem.split('+')[0]}+{suffix}")
                    suffix += 1
                resize = ["--width", "768", "--height", "576", "--hq", "false"] if cli.preview else ["--hq", "true"]
                args = [
                    INSTALL / "bin/darktable-cli.exe", source, xmp, attempt.with_suffix(".tif").name,
                    *resize, "--apply-custom-presets", "false", "--core", "--threads", "8",
                    "--configdir", WORK / "config", "--cachedir", WORK / "cache",
                    "--library", ":memory:", "--conf", "write_sidecar_files=never",
                    "--conf", "opencl=TRUE", "-d", "perf", "-d", "opencl",
                ]
                log = attempt.with_suffix(".log")
                with log.open("wb") as stream:
                    subprocess.run(list(map(str, args)), cwd=WORK, env=env, stdout=stream,
                                   stderr=subprocess.STDOUT, timeout=540, check=True)
                for line in log.read_text(errors="replace").splitlines():
                    if re.search(
                        r"processed .demosaic|spent .* in "
                        r"(ppg_|border_interpolate|passthrough_|vng_|rcd_|clip_and_zoom_demosaic"
                        r"|color_smoothing|calc_Y0_mask|calc_scharr_mask|calc_detail_blend"
                        r"|gaussian_kernel_9x9|write_blended_dual)", line
                    ):
                        print(f"{mode} {run} {line.strip()}", flush=True)
    finally:
        after = hashlib.sha256(source.read_bytes()).hexdigest()
        print(f"DNG SHA-256 before {before} after {after}")
        assert before == after


if __name__ == "__main__":
    main()
