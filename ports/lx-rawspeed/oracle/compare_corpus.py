"""Compare archive and shipped DLL through darktable's RawSpeed loader."""
# SPDX-License-Identifier: LGPL-2.1-or-later

import argparse
import hashlib
from array import array
import os
from pathlib import Path
import struct
import subprocess
import tempfile


SUFFIXES = {
    ".3fr", ".arw", ".cr2", ".cr3", ".crw", ".dcr", ".dcs", ".dng", ".erf",
    ".iiq", ".kdc", ".mef", ".mos", ".mrw", ".nef", ".nrw", ".orf", ".pef",
    ".raf", ".raw", ".rw2", ".srw", ".sti",
}
F32 = struct.Struct("<f")
RGBA = struct.Struct("<ffff")


def sha256(path):
    with path.open("rb") as stream:
        digest = hashlib.sha256()
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def run(args, env, workspace):
    subprocess.run([str(arg) for arg in args], env=env, cwd=workspace,
                   check=True, timeout=600, capture_output=True)


def header(stream, magic):
    if stream.readline().rstrip(b"\n") != magic:
        raise ValueError("wrong dump format")
    fields = {}
    while (line := stream.readline()) != b"\n":
        if not line:
            raise ValueError("truncated dump header")
        key, value = line.rstrip(b"\n").split(b"=", 1)
        fields[key.decode()] = value.decode()
    return fields


def check(condition, message):
    if not condition:
        raise ValueError(message)


def equal_streams(first, second):
    while True:
        head = first.read(1024 * 1024)
        tail = second.read(1024 * 1024)
        if head != tail:
            return False
        if not head:
            return True


def compare_rgba(expected, actual, width, height, cpp, floating):
    pack = RGBA.pack
    if floating:
        # The DLL only copies float payloads in this path. Preserve NaNs and -0.
        zero = bytes(4)
        for y in range(height):
            row = expected.read(width * cpp * 4)
            result = bytearray()
            for offset in range(0, len(row), cpp * 4):
                pixel = row[offset:offset + 4] * 3 if cpp == 1 else row[offset:offset + 12]
                result.extend(pixel + zero)
            check(result == actual.read(width * 16), f"RGBA row {y} differs")
    else:
        # The shipped loader uses -ffast-math and a rounded f32 reciprocal.
        reciprocal = F32.unpack(F32.pack(1.0 / 65535.0))[0]
        normalized = [i * reciprocal for i in range(65536)]
        for y in range(height):
            samples = array("H")
            samples.frombytes(expected.read(width * cpp * 2))
            if cpp == 1:
                row = b"".join(pack(v, v, v, 0.0) for v in (normalized[p] for p in samples))
            else:
                row = b"".join(pack(normalized[samples[i]], normalized[samples[i + 1]],
                                    normalized[samples[i + 2]], 0.0)
                               for i in range(0, len(samples), cpp))
            check(row == actual.read(width * 16), f"RGBA row {y} differs")
    check(not expected.read(1) and not actual.read(1), "trailing pixel bytes")


def compare(archive, dll, source):
    with archive.open("rb") as expected, dll.open("rb") as actual:
        raw = header(expected, b"LXRAWSPEED 1")
        dt = header(actual, b"LXRAWSPEED-DLL 1")
        if source.suffix.lower() == ".cr3":
            check(raw["status"] == "error" and dt["result"] == "3",
                  "CR3 was expected to be excluded by darktable's RawSpeed loader")
            return f"CR3 excluded by DLL, archive {raw['stage']}/{raw['kind']}"
        check((raw["status"] == "ok") == (dt["result"] == "0"),
              f"different outcomes: archive {raw.get('kind', 'ok')}, DLL {dt['result']}")
        if raw["status"] != "ok":
            message = bytes.fromhex(raw["message"])
            kind = raw["kind"]
            if kind == "RawDecoder":
                if b"Camera not supported" in message or b"not supported, and not allowed to guess" in message:
                    code = "4"
                else:
                    code = "5" if b"supported" in message else "3"
            elif kind in {"Io", "FileIo"}:
                code = "7"
            elif kind in {"CiffParser", "FiffParser", "TiffParser", "RawParser"}:
                code = "3"
            else:
                code = "5" if kind == "CameraMetadata" else "6"
            check(dt["result"] == code, f"DLL error mapping differs: expected {code}, got {dt['result']}")
            return f"both reject ({raw['stage']}/{kind}, DLL result {code})"
        for key in ("uncropped_dimensions", "dimensions", "crop_offset",
                    "fuji_rotation_pos", "canonical_make", "canonical_model", "canonical_alias"):
            check(raw[key] == dt[key], f"{key} differs")
        aspect = struct.unpack("<d", struct.pack("<Q", int(raw["pixel_aspect_ratio_bits"])))[0]
        check(F32.pack(aspect) == struct.pack("<I", int(dt["pixel_aspect_ratio_bits"])),
              "pixel aspect ratio differs")
        wb = raw["white_balance_bits"] if raw["white_balance_bits"] != "-" else "0,0,0,0,"
        check(wb == dt["white_balance_bits"], "white balance bits differ")
        if dt["channels"] == "1":
            check(raw["bpp"] == dt["bpp"], "scalar mosaic sample width differs")
            check(equal_streams(expected, actual), "uncropped mosaic differs")
            return "mosaic bytes and bridge metadata match"
        check(dt["channels"] == "4", "unexpected number of DLL channels")
        width, height = map(int, raw["uncropped_dimensions"].split(","))
        compare_rgba(expected, actual, width, height, int(raw["cpp"]), raw["type"] == "f32")
        return "RGBA bytes after DLL conversion and bridge metadata match"


def main():
    crate = Path(__file__).resolve().parents[1]
    workspace = crate.parents[1]
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("inputs", type=Path, nargs="+")
    parser.add_argument("--runtime", type=Path, default=workspace / "luminexis/runtime/darktable")
    parser.add_argument("--threads", type=int, default=8)
    args = parser.parse_args()
    inputs = []
    for path in args.inputs:
        if path.is_dir():
            inputs.extend(p for p in sorted(path.rglob("*")) if p.is_file()
                          and p.suffix.lower() in SUFFIXES)
        else:
            inputs.append(path)
    inputs = list(dict.fromkeys(path.resolve() for path in inputs))
    check(inputs, "no corpus inputs")
    work = crate / "target/p485"
    runtime = args.runtime.resolve()
    env = os.environ.copy()
    env["PATH"] = str(runtime / "bin") + os.pathsep + env["PATH"]
    env["OMP_NUM_THREADS"] = "1"
    failures = 0
    with tempfile.TemporaryDirectory(prefix="corpus-", dir=work) as temp:
        temp = Path(temp)
        for name in ("config", "cache", "tmp"):
            (temp / name).mkdir()
        archive = temp / "archive.lxrs"
        thread_dump = temp / "archive-threaded.lxrs"
        dll = temp / "dll.lxd"
        for source in inputs:
            original = sha256(source)
            try:
                archive_args = [work / "archive_dump.exe", crate / "data/cameras.xml", source]
                run([*archive_args, archive], env, workspace)
                threaded = dict(env, OMP_NUM_THREADS=str(args.threads))
                run([*archive_args, thread_dump], threaded, workspace)
                with archive.open("rb") as first, thread_dump.open("rb") as second:
                    check(equal_streams(first, second), f"archive differs at 1/{args.threads} threads")
                run([work / "dll_dump.exe", runtime / "share/darktable", runtime / "lib/darktable",
                     temp / "config", temp / "cache", temp / "tmp", source, dll], env, workspace)
                result = compare(archive, dll, source)
                check(sha256(source) == original, "input hash changed during decode")
                print(f"PASS {source.name} | {result}", flush=True)
            except (ValueError, OSError, subprocess.SubprocessError) as error:
                check(sha256(source) == original, "input hash changed during decode")
                failures += 1
                print(f"FAIL {source.name} | {error}", flush=True)
                if isinstance(error, subprocess.CalledProcessError):
                    print(error.stderr.decode(errors="replace"), flush=True)
    print(f"{len(inputs) - failures}/{len(inputs)} input comparisons passed", flush=True)
    return int(failures != 0)


if __name__ == "__main__":
    raise SystemExit(main())



