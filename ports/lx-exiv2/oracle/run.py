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
import struct
import subprocess
import tempfile


ROOT = Path(__file__).resolve().parents[3]
CRATE = ROOT / "ports/lx-exiv2"
TARGET = Path(os.environ.get("CARGO_TARGET_DIR", "D:/Dev-temp/luminexis/P8-06/target"))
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


def image_fixtures(oracle, probe, work, env):
    matrix = []
    paths = []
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
                paths.extend([original, edited])
        def replay(path):
            before = sha_file(path)
            try:
                result = run([oracle, "dump-model", path], env=env)
                return replay_model(probe, env, result.stdout.splitlines(), path)
            finally:
                if before != sha_file(path):
                    raise AssertionError(f"Fixture source changed after value replay: {path}")

        for workers in (1, 8):
            with ThreadPoolExecutor(workers) as pool:
                model_counts = sum((Counter(counts) for counts in pool.map(replay, paths)), Counter())
            print(f"Native value replay over {len(paths)} generated images at {workers} workers "
                  f"{dict(model_counts)}", flush=True)
    (work / "fixtures.json").write_text(json.dumps(matrix, indent=2), encoding="utf-8")
    print("Image oracle 4 formats, 8 create and 8 modify writes, exact repeats per stage", flush=True)


def corpus(oracle, probe, work, env, *, native_audit=False, strict_replay=True):
    roots = [ROOT / "bench/work/corpus", Path("C:/Dev/LUMINEXIS_data/corpus")]
    paths = []
    for root in roots:
        if not root.is_dir():
            raise RuntimeError(f"Corpus root missing: {root}")
        files = sorted(path for path in root.rglob("*") if path.is_file())
        print(f"Corpus {root}: {len(files)} files", flush=True)
        paths.extend(files)

    def capture(path):
        result = run([oracle, "dump-model", path], env=env, statuses=(0, 2), timeout=180)
        rows = result.stdout.splitlines(keepends=True)
        lines = [row.rstrip(b"\r\n") for row in rows if not row.startswith(b"MODEL\t")]
        if not lines or (result.returncode == 0 and not lines[-1].startswith(b"PACKET\t")):
            raise RuntimeError(f"Incomplete capture for {path}")
        counts = Counter(line[:1].decode() for line in lines if line[:2] in (b"E\t", b"I\t", b"X\t"))
        errors = [line.decode() for line in lines if line.startswith(b"ERROR\t")]
        model = {}
        replay_error = ""
        if strict_replay:
            try:
                model = replay_model(probe, env, [row.rstrip(b"\r\n") for row in rows], path)
            except AssertionError as error:
                if not native_audit:
                    raise
                replay_error = str(error)
        if native_audit:
            tiff = compare_native_exif(probe, env, lines, path) if result.returncode == 0 else None
        else:
            tiff = compare_native_exif(probe, env, lines, path, command="tiff") if path.suffix.lower() == ".dng" else None
        digest = hashlib.sha256(b"".join(row for row in rows if not row.startswith(b"MODEL\t")))
        return {"path": str(path), "status": result.returncode, "counts": counts, "errors": errors,
                "digest": digest.hexdigest(), "model": model, "replay_error": replay_error,
                "native_tiff_exif": tiff}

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
    name = "native-exif-audit.json" if native_audit else "corpus.json"
    (work / name).write_text(json.dumps(baseline, indent=2), encoding="utf-8")
    status = Counter(record["status"] for record in baseline)
    counts = sum((record["counts"] for record in baseline), Counter())
    model = sum((Counter(record["model"]) for record in baseline), Counter())
    print(f"Oracle capture {dict(status)}, records {dict(counts)}, "
          f"all {len(paths)} source hashes unchanged", flush=True)
    if strict_replay:
        print(f"Native value replay per worker setting {dict(model)}", flush=True)
    tiff = [record["native_tiff_exif"] for record in baseline if record["native_tiff_exif"] is not None]
    label = "all corpus formats" if native_audit else "DNG"
    print(f"Native {label} EXIF at each worker setting: {sum(row['ordered_match'] for row in tiff)}/{len(tiff)} "
          f"whole ordered captures matched, {sum(row['exact_rows'] for row in tiff)} exact rows out of "
          f"{sum(row['dll_rows'] for row in tiff)} DLL and {sum(row['native_rows'] for row in tiff)} native rows",
          flush=True)
    if native_audit:
        print(f"Native container reads: {sum(row['parsed'] for row in tiff)}/{len(tiff)}, "
              f"{sum(row['exact_value_rows'] for row in tiff)} exact key/type/count/copied/raw rows, "
              f"{sum(row['pending_printers'] for row in tiff)} native rows with pending printers",
              flush=True)
    replay_errors = [record["replay_error"] for record in baseline if record["replay_error"]]
    if replay_errors:
        raise AssertionError(f"Strict replay failed on {len(replay_errors)} files. First mismatch: {replay_errors[0]}")


def compare_native_exif(probe, env, lines, path, command="image-exif"):
    expected = [row for row in lines if row.startswith(b"E\t")]
    output = run([probe, command, path], env=env, statuses=(0, 1), timeout=180)
    actual = [row for row in output.stdout.splitlines() if row.startswith(b"E\t")]
    missing = Counter(expected) - Counter(actual)
    groups = Counter()
    for row, count in missing.items():
        key = bytes.fromhex(row.split(b"\t", 2)[1].decode()).decode()
        groups[key.split(".")[1]] += count
    def without_print(rows):
        return Counter(row.rsplit(b"\t", 1)[0] for row in rows)
    parsed = output.returncode == 0 and output.stdout.startswith(b"TIFF\t")
    return {"ordered_match": parsed and actual == expected, "parsed": parsed,
            "dll_rows": len(expected), "native_rows": len(actual),
            "exact_rows": len(expected) - sum(missing.values()),
            "exact_value_rows": sum((without_print(expected) & without_print(actual)).values()),
            "pending_printers": sum(row.endswith(b"\t-") for row in actual),
            "missing_or_different_by_group": dict(groups),
            "error": output.stderr.decode(errors="replace").strip()}


def replay_model(probe, env, rows, label):
    expected = []
    commands = []
    byte_order = b"2"
    for i, row in enumerate(rows):
        if row.startswith(b"IMAGE\t"):
            byte_order = row.rsplit(b"\t", 1)[1]
        if row[:2] not in (b"E\t", b"I\t", b"X\t"):
            continue
        family, key, kind, count, copied, printed_raw, printed = row.split(b"\t")
        extra = rows[i + 1].split(b"\t")[1:] if i + 1 < len(rows) and rows[i + 1].startswith(b"MODEL\t") else []
        if family == b"X":
            inputs = extra[2:] if kind != b"65541" else [copied]
            uri = extra[1]
        else:
            inputs = [copied]
            uri = b""
        commands.append(b"\t".join([family, key, extra[0] if extra else kind,
                                    byte_order if family == b"E" else b"2", uri, *inputs]))
        expected.append((family, kind, count, copied, printed_raw, key, printed))
    if not expected:
        return {}
    result = run([probe, "replay-values"], env=env, input=b"\n".join(commands) + b"\n")
    actual = result.stdout.splitlines()
    if len(actual) != len(expected):
        raise AssertionError(f"Incomplete model replay for {label}")
    counts = Counter()
    for want, found in zip(expected, actual):
        parts = tuple(found.split(b"\t"))
        if want[:5] != parts[:5] or any(b != b"-" and a != b for a, b in zip(want[5:], parts[5:])):
            key = bytes.fromhex(want[5].decode()).decode()
            raise AssertionError(f"{label} {key}: expected {[field[:160] for field in want]}, "
                                 f"got {[field[:160] for field in parts]}")
        family = want[0].decode()
        counts[f"{family}-values"] += 1
        counts[f"{family}-keys" if parts[5] != b"-" else f"{family}-keys-pending"] += 1
        counts[f"{family}-prints" if parts[6] != b"-" else f"{family}-prints-pending"] += 1
    return dict(counts)


def timings(oracle, probe, env):
    engines = [("DLL", oracle), ("Rust", probe)]
    iim = b"".join(b"\x1c\x02\x19\x00\x20" + bytes([65 + index]) * 32 for index in range(48))
    iim_checksum = len(iim) * 10000 + sum(iim[index % len(iim)] for index in range(10000))
    value_checksum = 100000 * (14 + len(b"32/3 36/2")) + (100000 // 16) * (32 + 3 + 36 + 2)
    cases = [("time", "4096-byte MemIo seek + read", 500000, 500000 * 173),
             ("time-iptc", "48-dataset IIM decode + encode", 10000, iim_checksum),
             ("time-value", "two Rational components read + copy + convert + print", 100000, value_checksum)]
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


def value_fixtures(oracle, probe, env):
    cases = []

    def case(kind, *operations):
        cases.append(str(kind) + "".join(f" {action}{data.hex()}" for action, data in operations))

    known = list(range(1, 14)) + [16, 17, 18, *range(0x10000, 0x1000a), 0x1fffe, 0x1ffff, 0, 14]
    for kind in known:
        case(kind)
        if kind not in range(0x10001, 0x1000a):
            for order in ("b", "l"):
                case(kind, (order, bytes.fromhex("00fdff000081a8fefefdfcfb0000010001")),
                     ("a", b"separate area"))
    for kind in [1, 3, 4, 6, 7, 8, 9, 13, 16]:
        for payload in [b"", b"-1 +2 3", b"00 255 32767", b"99999999999999", b" 4 ", b"1+2", b"5 nope"]:
            case(kind, ("t", b"5"), ("t", payload))
    for kind in [5, 10]:
        for payload in [b"1/3 -2/-5", b"7 / -2", b"4/0", b"F2.8", b"1/2 F4", b"4294967295/1", b"1.2", b"1/2 "]:
            case(kind, ("t", b"6/7"), ("t", payload))
        case(kind, ("b", bytes.fromhex("ffffffff000000fe00000003fffffffd")))
        for order, prefix in [("b", ">"), ("l", "<")]:
            case(kind, (order, struct.pack(prefix + "IIII",
                                          0x80000000, 0, 0xffffffff, 0x7fffffff)))
    rng = random.Random(497)
    for kind, code in [(11, "f"), (12, "d")]:
        for number in [0.0, -0.0, 1.25, -2.5, 1.234567890123456, 1.234e-5, 1.234e-4,
                       0.99999999e-4, 999999.9, 1e15, -1e-20, 1e20, 2147483648.0,
                       -2147483649.0, float("nan"), -float("nan"), float("inf"), -float("inf")]:
            for action, order in [("b", ">"), ("l", "<")]:
                case(kind, (action, struct.pack(order + code, number)))
        for payload in [b"1.2e-4 -3e2", b"1e999", b"nan", b"3.25 ", b"-0.0", b"1e-999"]:
            case(kind, ("t", payload))
        width = struct.calcsize(code)
        for _ in range(128):
            case(kind, ("b", rng.getrandbits(8 * width).to_bytes(width, "big")))
    for kind in [2, 0x10000]:
        for payload in [b"", b"a\x00b", b"\xffa\x00", b"25 1"]:
            case(kind, ("t", payload))
            case(kind, ("b", payload))
    for payload in [b"20260621", b"2024-02-29 end", b"2038-01-20", b"19700101", b"19010101",
                    b"19700100", b"20231330", b"202401xx", b"date"]:
        case(0x10001, ("t", payload))
    for payload in [b"23", b"10:01:60+01:30", b"120311-0030", b"235959-2359", b"25Z", b"11:21", b"??"]:
        case(0x10002, ("b", payload))
    for payload in [b"", b"hello", b"charset=Ascii space\x00end", b"charset=Jis data\x00",
                    "charset=Unicode Ångström".encode(), b"charset=Unknown test"]:
        case(0x10003, ("t", payload))
    for prefix, content in [(b"ASCII\0\0\0", b"copy\0end"), (b"JIS\0\0\0\0\0", b"test\0"),
                            (b"UNKNOWNS", b"test\0"), (bytes(8), b"test\0"),
                            (b"UNICODE\0", b"\xfe\xff\0A"), (b"UNICODE\0", b"\xff\xfeA\0")]:
        for order in ["b", "l"]:
            case(0x10003, (order, prefix + content))
    for kind in [0x10005, 0x10006, 0x10007, 0x10008]:
        for payload in [b"", b"true", b"f", b"tRuE", b" -2.5 ", b"-4/2", b"4/-2", b"4/0", b"1/2x",
                        b"2.5more", b"25no", b"type=Struct x", b'type="Seq" 3.14', b"3e99", b"3e",
                        b"9223372036854775808", b"F2.8"]:
            case(kind, ("t", payload))
        case(kind, ("t", b"type=Struct"), ("t", b'type="Bag" 42'), ("t", b"16"))
    case(0x10009, ("t", b"lang=en World"), ("t", b'lang="en-US" America'),
         ("t", b"world"), ("t", b"lang=EN updated"), ("t", b"lang=de-DE Deutschland"))
    case(0x10009, ("t", b"lang=X-DEFAULT upper"), ("t", b"lang=zz Z"))
    case(0x10009, ("t", b"lang=FR seulement"))

    def compare(batch):
        fixture = ("\n".join(batch) + "\n").encode()
        expected = run([oracle, "values"], env=env, input=fixture).stdout.splitlines()
        actual = run([probe, "values"], env=env, input=fixture).stdout.splitlines()
        differences = [(source, left.decode(), right.decode())
                       for source, left, right in zip(batch, expected, actual) if left != right]
        if len(expected) != len(batch) or len(actual) != len(batch):
            raise AssertionError("Incomplete value fixture output")
        return differences

    for workers in (1, 8):
        with ThreadPoolExecutor(workers) as pool:
            batches = [cases[i:i + 24] for i in range(0, len(cases), 24)]
            differences = list(itertools.chain.from_iterable(pool.map(compare, batches)))
            if differences:
                raise AssertionError(f"{len(differences)} value discrepancies: {differences[:16]}")
        print(f"{len(cases)} shared value fixtures matched at {workers} workers", flush=True)


def metadata_tables(oracle, probe, env):
    groups = run([probe, "metadata-groups"], env=env).stdout.splitlines()

    def compare(group):
        fixture = group + b"\n"
        expected = run([oracle, "metadata-tables"], env=env, input=fixture).stdout.splitlines()
        actual = run([probe, "metadata-tables"], env=env, input=fixture).stdout.splitlines()
        if actual != expected:
            for index, (left, right) in enumerate(itertools.zip_longest(expected, actual)):
                if left != right:
                    raise AssertionError(f"{group!r} table row {index}: DLL {left!r}, Rust {right!r}")
        return group[:1], len(expected) - 1

    for workers in (1, 8):
        with ThreadPoolExecutor(workers) as pool:
            counts = Counter()
            for family, count in pool.map(compare, groups):
                counts[family.decode()] += count
        print(f"{len(groups)} EXIF groups and XMP prefixes, {dict(counts)} descriptor rows "
              f"matched at {workers} workers", flush=True)


def tiff_fixtures(oracle, probe, work, env):
    def graph(order):
        pack = lambda fmt, *args: struct.pack(order + fmt, *args)
        mark = b"II" if order == "<" else b"MM"
        image = bytearray(1400)
        image[:8] = mark + pack("HI", 42, 16)

        def directory(offset, entries, next_ifd=0):
            data = bytearray(pack("H", len(entries)))
            for tag, kind, count, payload in entries:
                data.extend(pack("HHI", tag, kind, count))
                data.extend(pack("I", payload) if isinstance(payload, int) else payload.ljust(4, b"\0"))
            data.extend(pack("I", next_ifd))
            image[offset:offset + len(data)] = data

        directory(16, [
            (0x0100, 4, 1, 144), (0x0112, 3, 1, pack("H", 6)),
            (0x0112, 3, 1, pack("H", 1)), (0x010f, 2, 9, 1250),
            (0x8769, 4, 1, 180), (0x8825, 13, 1, 260),
            (0x014a, 4, 9, 1130), (0xfffd, 8, 2, pack("hh", 3, -1)),
            (0xfffe, 14, 3, bytes([25, 39, 253])),
        ], 320)
        image[1250:1259] = b"Test TIFF"
        directory(180, [(0x9000, 7, 4, b"0232"), (0xa005, 9, 1, 235), (0x829a, 5, 1, 1220),
                        (0x9286, 7, 12, 1230)])
        image[1220:1228] = pack("II", 1, 200)
        image[1230:1242] = b"ASCII\0\0\0ok\0x"
        directory(235, [(0x0001, 2, 4, b"R98\0")])
        directory(260, [(0x0000, 1, 4, bytes([2, 2, 0, 0])), (0x0001, 2, 2, b"N\0"),
                        (0x0002, 5, 3, 1180)])
        image[1180:1204] = pack("IIIIII", 40, 1, 12, 1, 34, 2)
        directory(320, [(0x014a, 4, 1, 380)], 440)
        directory(380, [(0x0100, 3, 1, pack("H", 36))])
        directory(440, [(0x0101, 3, 1, pack("H", 72))], 500)
        directory(500, [(0x0101, 3, 1, pack("H", 19))], 16)
        for index in range(9):
            offset = 560 + 60 * index
            directory(offset, [(0x0100, 4, 1, 24 * (index + 1))])
            image[1130 + index * 4:1134 + index * 4] = pack("I", offset)
        return image

    def simple(order, count, tail):
        mark = b"II" if order == "<" else b"MM"
        return mark + struct.pack(order + "HIH", 42, 8, count) + tail

    def maker_graph(order, make, parent_tag, note):
        pack = lambda fmt, *args: struct.pack(order + fmt, *args)
        make_offset = 38
        payload = make + b"\0"
        payload += b"\0" * (len(payload) % 2)
        note_offset = make_offset + len(payload)
        if parent_tag == 0x927c:
            photo = pack("HHHIII", 1, parent_tag, 7, len(note), note_offset + 18, 0)
            pointer = pack("HHII", 0x8769, 4, 1, note_offset)
        else:
            photo = b""
            pointer = pack("HHII", parent_tag, 7, len(note), note_offset)
        return simple(order, 2, pack("HHII", 0x010f, 2, len(make) + 1, make_offset)
                      + pointer + pack("I", 0) + payload + photo + note)

    with tempfile.TemporaryDirectory(dir=work, prefix="tiff-") as scratch:
        fixtures = []
        for order in "<>":
            pack = lambda fmt, *args: struct.pack(order + fmt, *args)
            cases = [
                graph(order), simple(order, 257, bytes(4)),
                simple(order, 2, pack("HHII", 0x100, 4, 1, 900)),
                simple(order, 3, pack("HHII", 0x100, 4, 0x10000000, 0)
                       + pack("HHII", 0xff00, 1, 32, 0xffffffff)
                       + pack("HHII", 0xff01, 1, 32, 52) + pack("I", 0) + b"012345678"),
            ]
            for data in cases:
                path = Path(scratch) / f"{len(fixtures):02d}.tif"
                path.write_bytes(data)
                fixtures.append(path)

        def compare(path):
            before = sha_file(path)
            try:
                expected = run([oracle, "tiff", path], env=env).stdout.splitlines()
                actual = run([probe, "tiff", path], env=env).stdout.splitlines()
                if expected != actual:
                    for index, (left, right) in enumerate(itertools.zip_longest(expected, actual)):
                        if left != right:
                            raise AssertionError(f"TIFF {path.name} row {index}: DLL {left!r}, Rust {right!r}")
                return len(expected) - 1
            finally:
                if before != sha_file(path):
                    raise AssertionError(f"TIFF fixture bytes changed: {path}")

        replacements = [(fixtures[i], key, text) for i in (0, 4) for key, text in
                        [("Exif.Image.Orientation", "3"), ("Exif.Image.Make", "LX"),
                         ("Exif.Image.Make", "Lumi 1"), ("Exif.Photo.ExposureTime", "1/250")]]
        makers = []
        for order in "<>":
            pack = lambda fmt, *args: struct.pack(order + fmt, *args)
            order_mark = b"II" if order == "<" else b"MM"
            # The Pentax external date is relative to the maker note, even in a big-endian TIFF.
            pentax = (b"PENTAX \0" + order_mark + pack("HHHII", 1, 0x0006, 7, 6, 28)
                      + pack("I", 0) + b"YYYYYY")
            # Four camera-settings components are stored at an absolute offset.
            canon = (pack("HHHII", 1, 1, 3, 4, 80) + pack("I", 0)
                     + pack("HHHH", 8, 1, 0, 3))
            for name, data in (
                ("pentax", maker_graph(order, b"PENTAX", 0xc634, pentax)),
                ("canon", maker_graph(order, b"Canon", 0x927c, canon)),
            ):
                path = Path(scratch) / f"{name}-{ord(order)}.tif"
                path.write_bytes(data)
                makers.append(path)
        rebuilds = []
        for order in "<>":
            pack = lambda fmt, *args: struct.pack(order + fmt, *args)
            source = Path(scratch) / f"rebuild-source-{ord(order)}.tif"
            # IFD0 has Make and a Photo pointer. Photo contains one external rational.
            source.write_bytes(simple(order, 2, pack("HHI", 0x010f, 2, 3) + b"LX\0\0"
                                      + pack("HHII", 0x8769, 4, 1, 38) + pack("I", 0)
                                      + pack("HHHIII", 1, 0x829a, 5, 1, 56, 0)
                                      + pack("II", 1, 200)))
            rebuilds.append((source, "Exif.Image.Make", "Luminexis", "rebuild-tiff"))
        writes = [(*case, "replace-tiff") for case in replacements] + rebuilds

        def compare_write(case):
            index, (source, key, text, operation) = case
            before = sha_file(source)
            expected = source.with_name(f"write-{index}-dll.tif")
            actual = source.with_name(f"write-{index}-rust.tif")
            try:
                shutil.copyfile(source, expected)
                shutil.copyfile(source, actual)
                run([oracle, operation, expected, key, text], env=env)
                run([probe, operation, actual, key, text], env=env)
                if expected.read_bytes() != actual.read_bytes() or sha_file(actual) == before:
                    raise AssertionError(f"{operation} output differs for {source.name} {key} = {text}")
                return compare(actual)
            finally:
                if before != sha_file(source):
                    raise AssertionError(f"TIFF fixture bytes changed: {source}")

        for workers in (1, 8):
            with ThreadPoolExecutor(workers) as pool:
                count = sum(pool.map(compare, fixtures))
                maker_count = sum(pool.map(compare, makers))
                rewritten = list(pool.map(compare_write, enumerate(writes)))
            print(f"{len(fixtures)} classic TIFF fixtures, {count} exact EXIF rows at {workers} workers", flush=True)
            print(f"{len(makers)} maker-note fixtures, {maker_count} exact EXIF rows at {workers} workers", flush=True)
            print(f"{len(replacements)} non-intrusive TIFF writes matched whole-file bytes and "
                  f"{sum(rewritten[:len(replacements)])} EXIF rows "
                  f"at {workers} workers", flush=True)
            print(f"{len(rebuilds)} intrusive TIFF writes matched whole-file bytes and "
                  f"{sum(rewritten[len(replacements):])} EXIF rows at {workers} workers", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--corpus", action="store_true")
    parser.add_argument("--native-audit", action="store_true")
    parser.add_argument("--timings", action="store_true")
    args = parser.parse_args()
    work = TARGET / "exiv2-oracle"
    work.mkdir(parents=True, exist_ok=True)
    oracle, probe, env = build(work)
    traces(oracle, probe, work, env)
    transfers(oracle, probe, work, env)
    mappings(oracle, probe, work, env)
    value_fixtures(oracle, probe, env)
    metadata_tables(oracle, probe, env)
    tiff_fixtures(oracle, probe, work, env)
    iptc_fixtures(oracle, probe, work, env)
    image_fixtures(oracle, probe, work, env)
    if args.timings:
        timings(oracle, probe, env)
    if args.native_audit or args.corpus:
        corpus(oracle, probe, work, env, native_audit=args.native_audit, strict_replay=args.corpus)


if __name__ == "__main__":
    main()
