"""Compare full dcraw_process results without writing frame data to disk."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import statistics
import struct
import subprocess
import sys
from tempfile import TemporaryDirectory
from threading import Thread, Timer

from compare_corpus import CORPUS, CORPUS_PROCESS, UCRT, manifest_cases, sha256


def projection(stream):
    if stream.readline() != b"LibRaw process 1\n":
        raise ValueError("invalid process dump header")
    records = {}
    while line := stream.readline():
        name, length = line.decode("ascii").strip().split(" ")
        length = int(length)
        if name in records or length < 0:
            raise ValueError(f"invalid record {name}")
        if name.startswith("status.") and length == 4:
            records[name] = struct.unpack("<i", stream.read(length))[0]
        elif name == "result.shape" and length == 16:
            records[name] = struct.unpack("<4I", stream.read(length))
        elif name in ("result.pixels", "result.histogram"):
            digest = hashlib.sha256()
            remaining = length
            while remaining:
                chunk = stream.read(min(remaining, 1 << 20))
                if not chunk:
                    raise ValueError(f"truncated {name}")
                digest.update(chunk)
                remaining -= len(chunk)
            records[name] = {"bytes": length, "sha256": digest.hexdigest()}
        else:
            raise ValueError(f"invalid record {name} with length {length}")
        if stream.read(1) != b"\n":
            raise ValueError(f"missing delimiter after {name}")
    if records.get("status.process") == 0:
        width, height, colors, _ = records["result.shape"]
        if width * height * 8 != records["result.pixels"]["bytes"] or not 1 <= colors <= 4:
            raise ValueError("inconsistent result shape")
        if records["result.histogram"]["bytes"] != 4 * 8192 * 4:
            raise ValueError("invalid histogram length")
    return records


def run(executable, mode, photo, workers, dump_directory=None):
    env = os.environ | {"PATH": str(UCRT) + os.pathsep + os.environ["PATH"]}
    if dump_directory is not None:
        with TemporaryDirectory(dir=dump_directory) as temp:
            output = Path(temp) / "process.bin"
            try:
                child = subprocess.run(
                    [str(executable.resolve()), mode, str(photo), str(output), str(workers), "0"],
                    capture_output=True, env=env, timeout=600,
                )
                if child.returncode:
                    return {"exit": child.returncode, "stderr": child.stderr.decode(errors="replace")}
                with output.open("rb") as source:
                    records = projection(source)
            except subprocess.TimeoutExpired:
                return {"error": "killed after 600 seconds"}
            except (OSError, KeyError, ValueError, struct.error) as error:
                return {"error": str(error)}
            timings = (child.stderr or child.stdout).split()
            return {"projection": records, "seconds": list(map(float, timings))}

    with subprocess.Popen(
        [str(executable.resolve()), mode, str(photo), "-", str(workers), "0"],
        stdout=subprocess.PIPE, stderr=subprocess.PIPE, env=env,
    ) as child:
        stderr = bytearray()
        reader = Thread(target=lambda: stderr.extend(child.stderr.read()))
        reader.start()
        timed_out = []

        def kill_on_timeout():
            timed_out.append(True)
            child.kill()

        timer = Timer(600, kill_on_timeout)
        timer.start()
        try:
            records = projection(child.stdout)
            child.wait()
        except (KeyError, ValueError, struct.error) as error:
            child.kill()
            child.wait()
            records = {"error": str(error)}
        finally:
            timer.cancel()
            reader.join()
        if timed_out:
            return {"error": "killed after 600 seconds"}
        if child.returncode or "error" in records:
            return records | {"exit": child.returncode, "stderr": stderr.decode(errors="replace")}
        timings = stderr.decode().split()
        return {"projection": records, "seconds": list(map(float, timings)) if timings else []}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("families", nargs="+")
    parser.add_argument("--corpus", type=Path, default=CORPUS)
    parser.add_argument("--archive", required=True, type=Path)
    parser.add_argument("--archive-threadsafe", type=Path, help="probe linked with the shipped libraw_r.a")
    parser.add_argument("--native", required=True, type=Path)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--dump-directory", type=Path, help="write and hash one temporary raster at a time")
    parser.add_argument("--mode", action="append", choices=CORPUS_PROCESS)
    parser.add_argument("--file", action="append", help="exact manifest filename")
    args = parser.parse_args()
    if args.dump_directory:
        args.dump_directory.mkdir(parents=True, exist_ok=True)
    programs = {"archive": args.archive, "native": args.native}
    if args.archive_threadsafe:
        programs["archive-r"] = args.archive_threadsafe
    archive_labels = [label for label in programs if label != "native"]

    cases = list(manifest_cases(args.corpus, args.families))
    if args.file:
        selected = set(args.file)
        if not selected <= {photo.name for _, photo, _ in cases}:
            parser.error("--file must name a selected manifest input")
        cases = [case for case in cases if case[1].name in selected]
    results = []
    for family, photo, expected in cases:
        if sha256(photo) != expected:
            raise ValueError(f"{photo}: SHA-256 differs from manifest before qualification")
        try:
            for mode in args.mode or CORPUS_PROCESS:
                runs = {
                    f"{label}-{workers}": run(executable, mode, photo, workers, args.dump_directory)
                    for label, executable in programs.items()
                    for workers in (1, 8)
                }
                reference = runs["archive-1"].get("projection", {})
                success = all(runs[label].get("projection", {}).get(f"status.{stage}") == 0
                              for label in (f"{archive}-{workers}" for archive in archive_labels for workers in (1, 8))
                              for stage in ("open", "unpack", "process"))
                differences = {}
                for label, result in runs.items():
                    comparison = result.get("projection", {})
                    mismatches = sorted(key for key in reference.keys() | comparison.keys()
                                        if reference.get(key) != comparison.get(key))
                    if mismatches or not comparison:
                        differences[label] = mismatches or ["no projection"]
                passed = success and not (differences.keys() & {"archive-r-1", "native-1", "native-8"})
                results.append({"family": family, "file": photo.name, "input_sha256": expected,
                                "mode": mode, "passed": passed, "differences": differences, "runs": runs})
                print(f"{family} {photo.name} {mode} {'PASS' if passed else 'FAIL'} {differences}", flush=True)
        finally:
            if sha256(photo) != expected:
                raise ValueError(f"{photo}: SHA-256 differs from manifest after qualification")

    if not results:
        parser.error("no corpus inputs selected")
    args.output.write_text(json.dumps(results, indent=2) + "\n", encoding="utf-8")
    for mode in args.mode or CORPUS_PROCESS:
        cases = [case for case in results if case["mode"] == mode]
        print(f"{mode} {sum(case['passed'] for case in cases)}/{len(cases)}")
        for label in cases[0]["runs"]:
            times = [case["runs"][label]["seconds"][2] for case in cases if case["passed"]
                     if len(case["runs"][label].get("seconds", [])) == 3]
            if times:
                print(f"  {label} median process {statistics.median(times) * 1000:.2f} ms")
    return 0 if all(result["passed"] for result in results) else 1


if __name__ == "__main__":
    sys.exit(main())
