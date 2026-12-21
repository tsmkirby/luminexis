"""Time RawSpeed stages and repeated in-memory decodes against the shipped archive."""

import argparse
import json
import os
from pathlib import Path
import statistics
import subprocess

from benchmark_families import sha256


STAGES = ("xml", "read", "parse_metadata", "decompress", "decode", "dump")


def run(command, env, iterations):
    result = subprocess.run(command, env=env, timeout=600,
                            capture_output=True, text=True)
    if result.returncode:
        raise RuntimeError(f"{command} exited {result.returncode}: {result.stderr.strip()}")
    load, *decodes = result.stdout.splitlines()
    rows = [row.split(",") for row in decodes]
    if len(rows) != iterations or len({row[0] for row in rows}) != 1:
        raise ValueError(f"Unexpected timing results for {command}: {result.stdout}")
    xml, read = map(int, load.split(","))
    # The first decode primes codec threads, working memory and process caches.
    warm = [tuple(map(int, row[1:])) for row in rows[1:]]
    return rows[0][0], [xml, read, *(statistics.median(column) for column in zip(*warm))]


def main():
    crate = Path(__file__).resolve().parents[1]
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("corpus", type=Path)
    parser.add_argument("--rust", type=Path,
                        default=crate / "target/release/examples/compare_image.exe")
    parser.add_argument("--baseline", type=Path)
    parser.add_argument("--workers", type=int, default=8)
    parser.add_argument("--rounds", type=int, default=3)
    parser.add_argument("--iterations", type=int, default=3)
    parser.add_argument("--family", action="append")
    args = parser.parse_args()
    if args.workers < 1 or args.rounds < 1 or args.iterations < 2:
        parser.error("need positive workers and rounds and at least two iterations")
    families = {path.name: path for path in args.corpus.iterdir() if path.is_dir()}
    selected = sorted(set(args.family or families))
    if not selected or set(selected).difference(families):
        parser.error("select existing corpus families")

    env = dict(os.environ, LX_THREADS=str(args.workers), OMP_NUM_THREADS=str(args.workers))
    env["PATH"] = os.pathsep.join(("C:/msys64/ucrt64/bin", env["PATH"]))
    archive = crate / "target/p485/archive_dump.exe"
    xml = crate / "data/cameras.xml"
    for family_name in selected:
        files = sorted(path.resolve() for path in families[family_name].iterdir()
                       if path.is_file() and path.name != "manifest.json")
        if not files:
            raise ValueError(f"Empty family folder: {family_name}")
        report = {"family": family_name, "workers": args.workers, "files": {}}
        for index, path in enumerate(files):
            before = sha256(path)
            commands = {
                "archive": [archive, "--stages", xml, path, os.devnull, str(args.iterations)],
                "rust": [args.rust.resolve(), "--stages", path, os.devnull, str(args.iterations)],
            }
            if args.baseline:
                commands["baseline"] = [args.baseline.resolve(), *commands["rust"][1:]]
            samples = {name: [] for name in commands}
            statuses = set()
            try:
                for trial in range(args.rounds):
                    names = list(commands)
                    offset = (index + trial) % len(names)
                    for name in names[offset:] + names[:offset]:
                        status, stages = run(commands[name], env, args.iterations)
                        statuses.add(status)
                        samples[name].append(dict(zip(STAGES, stages, strict=True)))
                if len(statuses) != 1 or not statuses <= {"error", "ok"}:
                    raise ValueError(f"Timing drivers disagree on {path}: {statuses}")
            finally:
                if sha256(path) != before:
                    raise RuntimeError(f"Corpus file changed: {path}")
            report["files"][path.name] = {"status": statuses.pop(), "samples_ns": samples}

        # Sum per-photo medians so large files retain their share of family time.
        report["sum_file_medians_ms"] = {
            name: {
                stage: sum(statistics.median(row[stage] for row in entry["samples_ns"][name])
                           for entry in report["files"].values()) / 1_000_000
                for stage in STAGES
            }
            for name in commands
        }
        print(json.dumps(report), flush=True)


if __name__ == "__main__":
    main()
