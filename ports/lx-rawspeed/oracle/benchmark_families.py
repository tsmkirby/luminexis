"""Measure per-folder wall time for release Rust and the shipped RawSpeed archive."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import statistics
import subprocess
import time


def sha256(path):
    with path.open("rb") as source:
        return hashlib.file_digest(source, "sha256").hexdigest()


def timed(commands, env):
    start = time.perf_counter()
    previous = start
    files = []
    for command in commands:
        subprocess.run(command, env=env, check=True, timeout=600)
        now = time.perf_counter()
        files.append(now - previous)
        previous = now
    return previous - start, files


def main():
    crate = Path(__file__).resolve().parents[1]
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("corpus", type=Path)
    parser.add_argument("--rust", type=Path,
                        default=crate / "target/release/examples/compare_image.exe")
    parser.add_argument("--baseline", type=Path)
    parser.add_argument("--workers", type=int, default=8)
    parser.add_argument("--family", action="append", help="limit timing to a corpus folder name")
    args = parser.parse_args()
    if args.workers < 1:
        parser.error("--workers must be positive")

    env = dict(os.environ, LX_THREADS=str(args.workers), OMP_NUM_THREADS=str(args.workers))
    env["PATH"] = os.pathsep.join(("C:/msys64/ucrt64/bin", env["PATH"]))
    archive = crate / "target/p485/archive_dump.exe"
    xml = crate / "data/cameras.xml"
    families = {path.name: path for path in args.corpus.iterdir() if path.is_dir()}
    if args.family and (unknown := set(args.family).difference(families)):
        parser.error(f"unknown corpus folder(s): {', '.join(sorted(unknown))}")
    for family_name in sorted(set(args.family) if args.family else families):
        family = families[family_name]
        files = sorted(path.resolve() for path in family.iterdir()
                       if path.is_file() and path.name != "manifest.json")
        if not files:
            raise ValueError(f"Empty family folder: {family}")
        # Hashing also gives each engine a warm filesystem cache on the first round.
        before = {path: sha256(path) for path in files}
        commands = {
            "archive": [[archive, xml, path, os.devnull] for path in files],
            "rust": [[args.rust.resolve(), "--dump", path, os.devnull] for path in files],
        }
        if args.baseline:
            commands["baseline"] = [[args.baseline.resolve(), "--dump", path, os.devnull]
                                    for path in files]
        samples = {name: [] for name in commands}
        file_samples = {name: [] for name in commands}
        try:
            for trial in range(5):
                names = list(commands)
                for name in names[trial % len(names):] + names[:trial % len(names)]:
                    elapsed, per_file = timed(commands[name], env)
                    samples[name].append(elapsed)
                    file_samples[name].append(per_file)
        finally:
            for path in files:
                if sha256(path) != before[path]:
                    raise RuntimeError(f"Corpus file changed: {path}")

        print(json.dumps({
            "family": family.name, "files": len(files), "workers": args.workers,
            "median_seconds": {name: statistics.median(values) for name, values in samples.items()},
            "samples_seconds": samples,
            "file_median_seconds": {
                path.name: {
                    name: statistics.median(values[index] for values in trials)
                    for name, trials in file_samples.items()
                }
                for index, path in enumerate(files)
            },
        }), flush=True)


if __name__ == "__main__":
    main()
