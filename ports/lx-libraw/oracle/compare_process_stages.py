"""Check fully initialized processing stage inputs against both shipped archives."""

import argparse
import hashlib
import json
import os
import subprocess
import struct
import sys
from pathlib import Path

from compare_corpus import CRATE, UCRT, WORK, first_dht_pixel, sha256


CASES = (
    "bilinear-three-color", "bilinear-four-color", "bilinear-expanded", "half-size",
    "median-one-pass", "median-two-passes", "stretch-vertical", "stretch-horizontal",
    "stretch-identity", "fuji-rotate", "fuji-rotate-shrunk", "fuji-rotate-four-color",
    "scale-samples", "scale-channel-black", "scale-pattern-black", "green-match-phase-one",
    "green-match-phase-two", "green-match-shrink", "pre-interpolate-bayer",
    "ppg-phase-one", "ppg-phase-two",
    "vng-phase-one", "vng-phase-two-four-color", "mix-green-half-size",
    "highlight-blend-rgb", "highlight-blend-four-color", "highlight-recover",
    "highlight-recover-shrunk", "highlight-recover-no-seed", "highlight-preserve",
    "convert-srgb", "convert-adobe-rgb", "convert-wide-gamut", "convert-prophoto",
    "convert-xyz", "convert-aces", "convert-p3-d65", "convert-rec2020",
    "convert-camera-space", "convert-monochrome", "convert-bypass", "convert-unknown",
    "wavelet-bayer", "wavelet-four-channel", "wavelet-shrunk", "wavelet-small-bypass",
    "ahd-bayer", "ahd-overlapping-tiles", "ahd-border-only",
    "convert-two-channel",
    "dcb-zero-iterations", "dcb-one-iteration", "dcb-two-iterations",
    "mem-image-flip-0", "mem-image-flip-1", "mem-image-flip-2", "mem-image-flip-3",
    "mem-image-flip-4", "mem-image-flip-5", "mem-image-flip-6", "mem-image-flip-7",
    "pgm-8-metadata", "pam-16-metadata", "tiff-8", "tiff-16",
    "thumb-bitmap", "thumb-jpeg-with-exif", "thumb-jpeg-add-exif", "thumb-h265", "thumb-jpegxl",
    "ppm-16", "tiff-8-icc-gps", "tiff-16-icc", "dcb-enhanced",
    "dht-phase-one", "dht-phase-two", "dht-hotspots-phase-one", "dht-hotspots-phase-two",
    "aahd-phase-one", "aahd-phase-two", "aahd-hotspots-phase-one", "aahd-hotspots-phase-two",
    "ahd-short-final-tile",
    "mem-copy-bgr-8-padded", "mem-copy-bgr-16-negative-stride", "mem-copy-rgb-four-channel-padded",
    "thumb-write-pgm", "thumb-write-ppm", "thumb-write-jpeg-with-exif",
    "thumb-write-jpeg-add-exif", "thumb-write-jpegxl",
    "open-bayer-8", "open-bayer-tight-10", "open-bayer-loose-10",
    "open-bayer-packed-10", "open-bayer-packed-12", "open-bayer-shifted-be-16",
)


def defined_gps_tiff(path, oracle):
    """Replace the two address-derived oracle values with the fixture inputs."""
    data = bytearray(path.read_bytes())
    if data[:4] != b"II\x2a\0":
        raise ValueError(f"expected a little-endian TIFF in {path}")

    def entries(offset):
        count, = struct.unpack_from("<H", data, offset)
        for entry in range(offset + 2, offset + 2 + 12 * count, 12):
            tag, kind, size = struct.unpack_from("<HHI", data, entry)
            yield tag, kind, size, entry + 8

    ifd, = struct.unpack_from("<I", data, 4)
    gps_pointer, = [value for tag, kind, count, value in entries(ifd)
                    if (tag, kind, count) == (34853, 4, 1)]
    gps_ifd, = struct.unpack_from("<I", data, gps_pointer)
    for tag, expected in ((1, b"N\0\0\0"), (3, b"W\0\0\0")):
        value, = [value for code, kind, count, value in entries(gps_ifd)
                  if (code, kind, count) == (tag, 2, 2)]
        if oracle:
            data[value:value + 4] = expected
        elif data[value:value + 4] != expected:
            raise ValueError(f"incorrect inline ASCII value for GPS tag {tag} in {path}")
    return data


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--archive-dir", type=Path, default=WORK)
    parser.add_argument("--native", type=Path, default=CRATE / "target/release/examples/process_stages.exe")
    parser.add_argument("--work-directory", type=Path, default=WORK)
    args = parser.parse_args()
    out_dir = args.work_directory / "process-stages"
    out_dir.mkdir(parents=True, exist_ok=True)
    programs = {
        "raw": args.archive_dir.resolve() / "raw-process-stages.exe",
        "raw_r": args.archive_dir.resolve() / "raw_r-process-stages.exe",
        "native": args.native.resolve(),
    }
    report = {}
    for index, name in enumerate(CASES):
        runs = {}
        failed = []
        archive_worker_differences = {}
        for label, program in programs.items():
            for workers in (1, 8):
                key = f"{label}-{workers}"
                output = out_dir / f"{name}-{key}.bin"
                output.unlink(missing_ok=True)
                env = {**os.environ, "PATH": str(UCRT) + os.pathsep + os.environ["PATH"],
                       "OMP_NUM_THREADS": str(workers), "OMP_DYNAMIC": "FALSE"}
                try:
                    result = subprocess.run([str(program), str(index), str(output), str(workers)],
                                            env=env, capture_output=True, text=True,
                                            check=True, timeout=600)
                except subprocess.TimeoutExpired as error:
                    raise RuntimeError(f"killed {program.name} after 600 s on {name}") from error
                if output.stat().st_size <= 20:
                    raise ValueError(f"missing raster in {output}")
                if name == "tiff-8-icc-gps":
                    raster = defined_gps_tiff(output, oracle=label != "native")
                    digest = hashlib.sha256(raster).hexdigest()
                else:
                    digest = sha256(output)
                runs[key] = {"sha256": digest, "seconds": float(result.stdout)}
                if name.startswith("dht-") and label != "native" and workers == 8:
                    if digest != runs[f"{label}-1"]["sha256"]:
                        archive_worker_differences[key] = first_dht_pixel(
                            out_dir / f"{name}-{label}-1.bin", output, stage=True,
                        )
                    continue
                if digest != runs["raw-1"]["sha256"]:
                    reference = out_dir / f"{name}-raw-1.bin"
                    if name == "tiff-8-icc-gps":
                        left = defined_gps_tiff(reference, oracle=True)
                        right = raster
                    else:
                        left = reference.read_bytes()
                        right = output.read_bytes()
                    offset = next((i for i, (a, b) in enumerate(zip(left, right)) if a != b),
                                  min(len(left), len(right)))
                    failed.append(f"{key} at byte {offset}")
        report[name] = {"runs": runs, "differences": failed,
                        "archive_worker_differences": archive_worker_differences}
        print(f"{name}: {'; '.join(failed) or 'match'}", flush=True)
    (out_dir / "report.json").write_text(json.dumps(report, indent=2), encoding="utf-8")
    count = sum(not case["differences"] for case in report.values())
    print(f"{count}/{len(CASES)} matched")
    changed = sum(bool(case["archive_worker_differences"]) for case in report.values())
    print(f"archive one-vs-eight differences on {changed} DHT stage inputs")
    return int(count != len(CASES))


if __name__ == "__main__":
    sys.exit(main())
