"""Check fully initialized processing stage inputs against both shipped archives."""

import json
import os
import subprocess
import sys

from compare_corpus import CRATE, UCRT, WORK, sha256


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
)


def main():
    out_dir = WORK / "process-stages"
    out_dir.mkdir(exist_ok=True)
    programs = {
        "raw": WORK / "raw-process-stages.exe",
        "raw_r": WORK / "raw_r-process-stages.exe",
        "native": CRATE / "target/release/examples/process_stages.exe",
    }
    report = {}
    for index, name in enumerate(CASES):
        runs = {}
        failed = []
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
                digest = sha256(output)
                runs[key] = {"sha256": digest, "seconds": float(result.stdout)}
                if digest != runs["raw-1"]["sha256"]:
                    left = (out_dir / f"{name}-raw-1.bin").read_bytes()
                    right = output.read_bytes()
                    offset = next((i for i, (a, b) in enumerate(zip(left, right)) if a != b),
                                  min(len(left), len(right)))
                    failed.append(f"{key} at byte {offset}")
        report[name] = {"runs": runs, "differences": failed}
        print(f"{name}: {'; '.join(failed) or 'match'}", flush=True)
    (out_dir / "report.json").write_text(json.dumps(report, indent=2), encoding="utf-8")
    count = sum(not case["differences"] for case in report.values())
    print(f"{count}/{len(CASES)} matched")
    return int(count != len(CASES))


if __name__ == "__main__":
    sys.exit(main())
