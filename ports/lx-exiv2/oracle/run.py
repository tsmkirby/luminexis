# SPDX-License-Identifier: GPL-2.0-or-later
"""Build the pinned DLL oracle and run the initial I/O and capture gates."""

import argparse
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
import hashlib
import itertools
import json
import os
from pathlib import Path
import random
import shutil
import statistics
import subprocess
import tempfile


ROOT = Path(__file__).resolve().parents[3]
CRATE = ROOT / "ports/lx-exiv2"
TARGET = Path("D:/Dev-temp/luminexis/P4-97/target")
UCRT = Path("C:/msys64/ucrt64")
DLL = UCRT / "bin/libexiv2-28.dll"
DLL_HASH = "b967ed5786276b24816a41370f817a49e503131148ddc28a6c7a5c1cfc7bdb94"


def sha_file(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def run(command, *, env, input=None, statuses=(0,), timeout=120):
    result = subprocess.run(command, input=input, capture_output=True, env=env,
                            cwd=ROOT, timeout=timeout)
    if result.returncode not in statuses:
        raise RuntimeError(f"{command} exited {result.returncode}\n"
                           f"{result.stdout[-1500:]!r}\n{result.stderr[-3000:]!r}")
    return result


def build(work):
    env = dict(os.environ, PATH=f"{UCRT / 'bin'};{os.environ['PATH']}", LC_ALL="C")
    shipped = ROOT / "luminexis/runtime/darktable/bin/libexiv2-28.dll"
    if sha_file(DLL) != DLL_HASH or sha_file(shipped) != DLL_HASH:
        raise RuntimeError("Exiv2 DLL hash differs from the pinned reference")
    oracle = work / "exiv2-oracle.exe"
    with tempfile.TemporaryDirectory(dir=work, prefix="gcc-") as tmp:
        gcc_env = dict(env, TMP=tmp, TEMP=tmp, TMPDIR=tmp)
        run([UCRT / "bin/g++.exe", "-std=c++20", "-O2", "-Wall", "-Wextra", "-Werror",
             f"-I{UCRT / 'include'}", CRATE / "oracle/exiv2_oracle.cpp",
             f"-L{UCRT / 'lib'}", "-lexiv2", "-o", oracle], env=gcc_env)
    identity = run([oracle, "identity"], env=env).stdout.decode().splitlines()
    if len(identity) != 2 or Path(identity[0]).resolve() != DLL.resolve() or identity[1] != "0.28.9":
        raise RuntimeError(f"Unexpected DLL identity: {identity}")
    print(f"DLL {identity[1]} {identity[0]} {DLL_HASH}", flush=True)

    cargo_env = dict(os.environ, CARGO_BUILD_JOBS="4", CARGO_TARGET_DIR=str(TARGET))
    log = run(["cargo", "build", "--offline", "--release", "--example", "exiv2_probe",
               "--manifest-path", CRATE / "Cargo.toml", "--message-format=json"], env=cargo_env)
    artifacts = [json.loads(line) for line in log.stdout.splitlines()]
    probe, = [record["executable"] for record in artifacts
              if record["reason"] == "compiler-artifact" and record.get("executable")]
    return oracle, probe, env


def operations(seed):
    edge = ["get", "buffer 0", "read 0", "seek c -1", "seek e 1", "put 255",
            "seek s 0", "read 1", "get", "write 0 0", "seek e 0", "buffer 2",
            "open", "write 33000 17", "seek e -5", "read 5", "get", "put 33"]
    rng = random.Random(seed)
    random_ops = []
    for _ in range(500):
        random_ops.append(rng.choice([
            f"seek {rng.choice('sce')} {rng.randint(-100, 100)}", f"read {rng.randrange(75)}",
            f"buffer {rng.randrange(75)}", f"write {rng.randrange(75)} {rng.randrange(256)}",
            f"put {rng.randrange(256)}", "get", "open",
        ]))
    return edge + random_ops


def traces(oracle, probe, work, env):
    cases = list(itertools.product(("mem", "file"), range(8)))

    def check(case):
        kind, seed = case
        ops = operations(seed)
        script = ("\n".join(ops) + "\n").encode()
        with tempfile.TemporaryDirectory(dir=work, prefix="trace-") as scratch:
            oracle_path = Path(scratch) / "oracle.bin"
            rust_path = Path(scratch) / "rust.bin"
            expected = run([oracle, "trace", "mem" if kind == "mem" else oracle_path],
                           env=env, input=script).stdout.splitlines()
            actual = run([probe, "trace", "mem" if kind == "mem" else rust_path],
                         env=env, input=script).stdout.splitlines()
            if len(expected) != len(ops) or len(actual) != len(ops):
                raise AssertionError((case, len(expected), len(actual), len(ops)))
            for index, (a, b) in enumerate(zip(expected, actual)):
                if a != b:
                    raise AssertionError((case, index, ops[max(0, index - 5):index + 1], a[:128], b[:128]))
            if kind == "file" and oracle_path.read_bytes() != rust_path.read_bytes():
                raise AssertionError(f"Different final file bytes for {case}")
        return hashlib.sha256(b"\n".join(actual)).hexdigest(), len(ops)

    baseline = [check(case) for case in cases]
    with ThreadPoolExecutor(8) as pool:
        if baseline != list(pool.map(check, cases)):
            raise AssertionError("I/O traces differ at eight workers")
    print(f"I/O {len(cases)} traces, {sum(count for _, count in baseline)} steps per worker setting, "
          "8 final files matched per setting", flush=True)


def transfers(oracle, probe, work, env):
    def check(pair):
        results = []
        with tempfile.TemporaryDirectory(dir=work, prefix="transfer-") as scratch:
            for label, executable in [("dll", oracle), ("rust", probe)]:
                destination = Path(scratch) / f"{label}-dst.bin"
                source = Path(scratch) / f"{label}-src.bin"
                trace = run([executable, "transfer", pair, destination, source], env=env).stdout.splitlines()
                results.append((trace, destination.read_bytes() if destination.exists() else None,
                                source.read_bytes() if source.exists() else None))
        if results[0] != results[1]:
            raise AssertionError(f"Transfer mismatch for {pair}: "
                                 f"{[result[0][0][:20] for result in results]}")
        return hashlib.sha256(results[0][0][0]).hexdigest()

    pairs = ("mm", "mf", "fm", "ff") * 2
    baseline = [check(pair) for pair in pairs]
    with ThreadPoolExecutor(8) as pool:
        if baseline != list(pool.map(check, pairs)):
            raise AssertionError("Transfers differ at eight workers")
    print(f"I/O {len(pairs)} transfers per worker setting across all four stream pairs", flush=True)


def mappings(oracle, probe, work, env):
    def check(_):
        with tempfile.TemporaryDirectory(dir=work, prefix="mapping-") as scratch:
            paths = [Path(scratch) / name for name in ("expected.bin", "actual.bin")]
            expected = run([oracle, "map", paths[0]], env=env).stdout.splitlines()
            actual = run([probe, "map", paths[1]], env=env).stdout.splitlines()
            if expected != actual or paths[0].read_bytes() != paths[1].read_bytes():
                raise AssertionError((expected, actual))
            return actual

    serial = list(map(check, range(8)))
    with ThreadPoolExecutor(8) as pool:
        if serial != list(pool.map(check, range(8))):
            raise AssertionError("Mappings differ at eight workers")
    print("I/O 8 read/write mapping cases and final files matched per worker setting", flush=True)


def iptc_fixtures(oracle, probe, work, env):
    expected = run([oracle, "datasets"], env=env).stdout.splitlines()
    actual = run([probe, "datasets"], env=env).stdout.splitlines()
    if not expected or expected != actual:
        raise AssertionError("IPTC dataset descriptors differ")
    print(f"IIM {len(expected)} dataset descriptors matched", flush=True)

    def entry(record, tag, value, width=None):
        if width is None:
            length = len(value).to_bytes(2, "big")
        else:
            length = (0x8000 | width).to_bytes(2, "big") + len(value).to_bytes(width, "big")
        return bytes((0x1c, record, tag)) + length + value

    prefix = entry(2, 120, b"one")
    cases = [b"", b"junk", prefix, prefix + entry(2, 120, b"duplicate"),
             b"junk" + entry(2, 25, b"a") + entry(1, 90, b"\x1b%G") + entry(2, 25, b"b\0\xff"),
             bytes((0x1c, 2, 25, 0, 0)), prefix + bytes((0x1c, 2, 25, 0x80, 0, 0)),
             prefix + bytes((0x1c, 2, 25, 0x80, 5, 0)),
             prefix + bytes((0x1c, 2, 25, 0x80, 4, 1)),
             prefix + bytes((0x1c, 2, 25, 0, 5, 1)),
             prefix + bytes((0x1c, 2, 25, 0x80, 4, 0xff, 0xff, 0xff, 0xff)),
             b"".join(entry(record, tag, b"A\0b") for record in (1, 2, 3) for tag in range(256))]
    cases.extend(entry(2, 120, b"a" * size, width) for size, width in [
        (63, 1), (256, 2), (512, 3), (32767, 4), (32768, 4), (65536, 4),
    ])
    cases.extend(entry(2, 55, value) for value in [b"20261221", b"2026-12-21tail", b"00000000",
                                                  b"20261321", b"20261232", b"2026-1x-21", b"202612"])
    cases.extend(entry(2, 60, value) for value in [b"123456-0030", b"12:34:56-00:30", b"12",
                                                   b"023459Z", b"23:59:60+09:30", b"010203+13",
                                                   b"010203+0125", b"1234", b"22Z", b"246000",
                                                   b"12:60:00", b"054211+1259", b"054211-24",
                                                   b"001122+20-4", b"236161Z", b"123:563020",
                                                   b"2:34:56+00:00", b"12:2Z:01Z"])
    cases.extend(entry(255, 255, value) for value in [b"\xc3\xa9", b"\xfc\x81\x81\x81\x81\x81",
                                                      b"\xc0\x80", b"\xfe", b"\xc3", b"\xc3A"])

    def check(case):
        with tempfile.TemporaryDirectory(dir=work, prefix="iim-") as scratch:
            path = Path(scratch) / "fixture.iim"
            path.write_bytes(case)
            expected = run([oracle, "iim", path], env=env).stdout.splitlines()
            actual = run([probe, "iim", path], env=env).stdout.splitlines()
            if expected != actual:
                first = next((pair for pair in zip(expected, actual) if pair[0] != pair[1]), None)
                raise AssertionError((case[:32].hex(), len(expected), len(actual),
                                      [line[:180] for line in first] if first else None))
            return (expected[0].split(b"\t")[1].decode(),
                    sum(line.startswith(b"I\t") for line in actual),
                    hashlib.sha256(b"\n".join(actual)).hexdigest())

    serial = [check(case) for case in cases]
    with ThreadPoolExecutor(8) as pool:
        if serial != list(pool.map(check, cases)):
            raise AssertionError("IIM output differs at eight workers")
    counts = Counter(status for status, _, _ in serial)
    records = sum(records for _, records, _ in serial)
    print(f"IIM {len(cases)} fixtures, {records} records and exact re-encoding per worker setting, "
          f"statuses {dict(counts)}", flush=True)


def image_fixtures(oracle, work, env):
    matrix = []
    with tempfile.TemporaryDirectory(dir=work, prefix="image-") as scratch:
        for format_name in ("jpeg", "exv", "png", "jp2"):
            for repeat in range(2):
                original = Path(scratch) / f"{format_name}-{repeat}.{format_name}"
                edited = Path(scratch) / f"{format_name}-{repeat}-edited.{format_name}"
                run([oracle, "fixture", format_name, original], env=env)
                original_hash = sha_file(original)
                shutil.copyfile(original, edited)
                run([oracle, "fixture", "modify", edited], env=env)
                if original_hash != sha_file(original):
                    raise AssertionError(f"Fixture source changed: {original}")
                hashes = (original_hash, sha_file(edited))
                states = []
                for path in (original, edited):
                    dump = run([oracle, "dump", path], env=env).stdout.splitlines()
                    if any(not any(line.startswith(family) for line in dump)
                           for family in (b"E\t", b"I\t", b"X\t")):
                        raise AssertionError(f"Missing metadata family in {path}")
                    packet = [line for line in dump if line.startswith(b"PACKET\t")]
                    if len(packet) != 1 or not packet[0][len(b"PACKET\t"):]:
                        raise AssertionError(f"Missing XMP packet in {path}")
                    states.append(hashlib.sha256(b"\n".join(dump)).hexdigest())
                if repeat == 0:
                    matrix.append({"format": format_name, "files": hashes, "metadata": states})
                elif hashes != matrix[-1]["files"] or states != matrix[-1]["metadata"]:
                    raise AssertionError(f"Unstable oracle fixture for {format_name}")
                if hashes[0] == hashes[1] or states[0] == states[1]:
                    raise AssertionError(f"Modification did not change {format_name}")
                if original_hash != sha_file(original):
                    raise AssertionError(f"Fixture source changed after capture: {original}")
    (work / "fixtures.json").write_text(json.dumps(matrix, indent=2), encoding="utf-8")
    print("Image oracle 4 formats, 8 create and 8 modify writes, exact repeats per stage", flush=True)


def corpus(oracle, work, env):
    roots = [ROOT / "bench/work/corpus", Path("C:/Dev/LUMINEXIS_data/corpus")]
    paths = []
    for root in roots:
        if not root.is_dir():
            raise RuntimeError(f"Corpus root missing: {root}")
        files = sorted(path for path in root.rglob("*") if path.is_file())
        print(f"Corpus {root}: {len(files)} files", flush=True)
        paths.extend(files)

    def capture(path):
        result = run([oracle, "dump", path], env=env, statuses=(0, 2), timeout=60)
        lines = result.stdout.splitlines()
        if not lines or (result.returncode == 0 and not lines[-1].startswith(b"PACKET\t")):
            raise RuntimeError(f"Incomplete capture for {path}")
        counts = Counter(line[:1].decode() for line in lines if line[:2] in (b"E\t", b"I\t", b"X\t"))
        errors = [line.decode() for line in lines if line.startswith(b"ERROR\t")]
        return {"path": str(path), "status": result.returncode, "counts": counts, "errors": errors,
                "digest": hashlib.sha256(result.stdout).hexdigest()}

    with ThreadPoolExecutor(8) as pool:
        before = list(pool.map(sha_file, paths))
        print(f"Hashed {len(paths)} corpus inputs before capture", flush=True)
        try:
            baseline = [capture(path) for path in paths]
            print("Completed corpus capture at one oracle worker", flush=True)
            parallel = list(pool.map(capture, paths))
            if baseline != parallel:
                different = [a["path"] for a, b in zip(baseline, parallel) if a != b]
                raise AssertionError(f"Oracle capture differs at eight workers: {different}")
        finally:
            if before != list(pool.map(sha_file, paths)):
                raise AssertionError("Corpus source bytes changed")
    for record, digest in zip(baseline, before):
        record["source_sha256"] = digest
    (work / "corpus.json").write_text(json.dumps(baseline, indent=2), encoding="utf-8")
    status = Counter(record["status"] for record in baseline)
    counts = sum((record["counts"] for record in baseline), Counter())
    print(f"Oracle capture {dict(status)}, records {dict(counts)}, "
          f"all {len(paths)} source hashes unchanged", flush=True)


def timings(oracle, probe, env):
    engines = [("DLL", oracle), ("Rust", probe)]
    iim = b"".join(b"\x1c\x02\x19\x00\x20" + bytes([65 + index]) * 32 for index in range(48))
    iim_checksum = len(iim) * 10000 + sum(iim[index % len(iim)] for index in range(10000))
    cases = [("time", "4096-byte MemIo seek + read", 500000, 500000 * 173),
             ("time-iptc", "48-dataset IIM decode + encode", 10000, iim_checksum)]
    for command, label, calls, expected in cases:
        samples = {name: [] for name, _ in engines}
        for index in range(7):
            for name, executable in engines[::1 if index % 2 == 0 else -1]:
                time, count, checksum = map(int, run([executable, command], env=env).stdout.split())
                if count != calls or checksum != expected:
                    raise AssertionError((name, count, checksum))
                samples[name].append(time / count)
        for name, values in samples.items():
            print(f"{name} {label} median {statistics.median(values):.2f} ns/call; "
                  f"range {min(values):.2f}–{max(values):.2f}", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--corpus", action="store_true")
    parser.add_argument("--timings", action="store_true")
    args = parser.parse_args()
    work = TARGET / "exiv2-oracle"
    work.mkdir(parents=True, exist_ok=True)
    oracle, probe, env = build(work)
    traces(oracle, probe, work, env)
    transfers(oracle, probe, work, env)
    mappings(oracle, probe, work, env)
    iptc_fixtures(oracle, probe, work, env)
    image_fixtures(oracle, work, env)
    if args.corpus:
        corpus(oracle, work, env)
    if args.timings:
        timings(oracle, probe, env)


if __name__ == "__main__":
    main()
