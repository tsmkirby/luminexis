"""Alternate in-memory one-worker CR3 sRGB timings and verify every dump."""

import argparse
import json
from pathlib import Path
from statistics import median
from tempfile import TemporaryDirectory

from compare_corpus import CORPUS, WORK, manifest_cases, run_dumper, sha256


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--native", type=Path, required=True)
    parser.add_argument("--before", type=Path)
    parser.add_argument("--archive-dir", type=Path, default=WORK)
    parser.add_argument("--repeats", type=int, default=3)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    if args.repeats < 1:
        parser.error("--repeats must be positive")
    programs = {"raw": args.archive_dir.resolve() / "raw-dump.exe", "native": args.native.resolve()}
    if args.before:
        programs["before"] = args.before.resolve()
    report = []
    with TemporaryDirectory(dir=WORK, prefix="bench-cr3-") as directory:
        dump = Path(directory) / "srgb.lxlibraw"
        for _, photo, expected in manifest_cases(CORPUS, ["libraw/cr3"]):
            if sha256(photo) != expected:
                raise ValueError(f"{photo}: input hash differs from manifest")
            samples = {label: [] for label in programs}
            output_hash = None
            try:
                order = list(programs)
                for repeat in range(args.repeats):
                    shift = repeat % len(order)
                    for label in order[shift:] + order[:shift]:
                        run = run_dumper(programs[label], "cr3-process-srgb", photo, dump, 1, 0)
                        if output_hash is None:
                            output_hash = run["sha256"]
                        if run["sha256"] != output_hash:
                            raise ValueError(f"{photo}: {label} output differs from libraw.a")
                        samples[label].append(run["stages_seconds"]["process"] * 1000)
            finally:
                if sha256(photo) != expected:
                    raise ValueError(f"{photo}: input hash changed after decode")
            times = {label: median(values) for label, values in samples.items()}
            print(photo.name, times, flush=True)
            report.append({"file": photo.name, "input_sha256": expected, "output_sha256": output_hash,
                           "samples_ms": samples, "median_ms": times})
    args.output.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print({label: median(row["median_ms"][label] for row in report) for label in programs})


if __name__ == "__main__":
    main()
