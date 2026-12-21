"""Capture native and bridge history replay without opening app windows."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
from time import perf_counter


PHOTO_SUFFIXES = set(
    "3fr arw cr2 cr3 crw dcr dng erf iiq kdc mos mrw nef nrw orf pef raf raw "
    "rw2 rwl srw sti x3f".split()
)


def hashes(paths):
    result = {}
    for path in paths:
        digest = hashlib.sha256()
        with path.open("rb") as source:
            for chunk in iter(lambda: source.read(1024 * 1024), b""):
                digest.update(chunk)
        result[str(path)] = digest.hexdigest()
    return result


def snapshot(paths, destination):
    result = hashes(paths)
    destination.write_text(json.dumps(result, indent=2), encoding="utf-8")
    return result


def capture(app, output, runtime, paths, backend, workers, frames):
    folder = output / f"{backend}-{workers}"
    folder.mkdir(parents=True, exist_ok=True)
    environment = dict(
        os.environ, LX_PIPELINE=backend, LX_RUNTIME=str(runtime),
        LX_DATA=str(folder), LX_THREADS=str(workers), OMP_NUM_THREADS=str(workers),
        OMP_THREAD_LIMIT=str(workers),
    )
    environment.pop("LX_PIPELINE_PROBE_FRAMES", None)
    if frames:
        environment["LX_PIPELINE_PROBE_FRAMES"] = frames
    before = snapshot(paths, folder / "before.json")
    try:
        started = perf_counter()
        with (folder / "capture.tsv").open("wb") as stdout, (folder / "stderr.txt").open("wb") as stderr:
            with subprocess.Popen(
                [app, "--pipeline-probe", *paths], env=environment, stdout=stdout, stderr=stderr
            ) as process:
                try:
                    exit_code = process.wait(timeout=590)
                except subprocess.TimeoutExpired:
                    subprocess.run(
                        ["taskkill", "/PID", str(process.pid), "/T", "/F"],
                        check=False, capture_output=True,
                    )
                    process.kill()
                    process.wait()
                    raise RuntimeError(f"{backend} at {workers} workers exceeded 590 seconds")
        elapsed = perf_counter() - started
    finally:
        after = snapshot(paths, folder / "after.json")
        if before != after:
            raise RuntimeError(f"corpus files changed in {folder}")
    if exit_code:
        raise RuntimeError(f"{backend} exited {exit_code}. See {folder / 'stderr.txt'}")
    print(f"{backend} at {workers} workers: {elapsed:.3f} s, {len(before)} unchanged originals", flush=True)
    return read_capture(folder / "capture.tsv")


def read_capture(path):
    history, errors, frames = {}, {}, {}
    for line in path.read_text(encoding="utf-8", errors="replace").splitlines():
        match line.split("\t"):
            case ["history", photo, edit, sequence, values]:
                history[photo, edit] = [sequence, values]
            case ["error", photo, error]:
                errors[photo] = error
            case ["frame", photo, size, width, height, digest, micros]:
                frames[photo, size] = [width, height, digest, int(micros)]
            case ["frame-error", photo, size, error]:
                frames[photo, size] = [error]
    print(f"{path.parent.name}: {len(history)} history snapshots, {len(errors)} errors, {len(frames)} frames or frame errors", flush=True)
    return history, errors, frames


def compare(left, right):
    return [
        list(key)
        for key in sorted(left.keys() | right.keys())
        if left.get(key) != right.get(key)
    ]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("app", type=Path)
    parser.add_argument("runtime", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("corpora", nargs="+", type=Path)
    frame_modes = parser.add_mutually_exclusive_group()
    frame_modes.add_argument("--frames", action="store_const", const="stock", dest="frames",
                             help="also hash stock bridge Fit and full frames")
    frame_modes.add_argument("--edited-frames", action="store_const", const="all", dest="frames",
                             help="also hash stock and edited bridge Fit and full frames")
    args = parser.parse_args()
    paths = set()
    for corpus in args.corpora:
        entries = [corpus] if corpus.is_file() else corpus.rglob("*")
        inputs = {path.resolve() for path in entries
                  if path.is_file() and path.suffix.lower()[1:] in PHOTO_SUFFIXES}
        if not inputs:
            parser.error(f"no corpus photos found in {corpus}")
        paths.update(inputs)
    output = args.output.resolve()
    runs = {
        (backend, workers): capture(args.app.resolve(), output, args.runtime.resolve(),
                                    sorted(paths), backend, workers,
                                    args.frames if backend == "bridge" else None)
        for workers in (1, 8) for backend in ("bridge", "native")
    }
    checks = {
        f"history-native-vs-bridge-{workers}": compare(runs["native", workers][0], runs["bridge", workers][0])
        for workers in (1, 8)
    }
    for backend in ("bridge", "native"):
        checks[f"history-{backend}-invariance"] = compare(runs[backend, 1][0], runs[backend, 8][0])
        checks[f"errors-{backend}-invariance"] = compare(runs[backend, 1][1], runs[backend, 8][1])
    if args.frames:
        frames = lambda workers: {key: value[:3] for key, value in runs["bridge", workers][2].items()}
        checks["frames-bridge-invariance"] = compare(frames(1), frames(8))
    (output / "differences.json").write_text(json.dumps(checks, indent=2), encoding="utf-8")
    print(json.dumps({key: len(differences) for key, differences in checks.items()}))
    return int(any(checks.values()) or any(errors for _, errors, _ in runs.values()))


if __name__ == "__main__":
    raise SystemExit(main())
