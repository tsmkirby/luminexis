"""Build a separate runner and capture ashift from the shipped darktable plugin."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shlex
import struct
import subprocess
import sys


FILTERS = ("bilinear", "bicubic", "lanczos2", "lanczos3")
PLUGIN_SHA256 = "473e9cbad99ff03626f1429525561d16f65a42bfcca51fc33a548ca328b5cc5b"
FIT_AXES = {
    33: "rotation_horizontal_lines",
    19: "vertical",
    37: "horizontal",
    55: "both",
    63: "both_with_shear",
}
FIT_CASES = {
    "horizon": (1, [33, 37]),
    "architecture": (1, list(FIT_AXES)),
    "ambiguous": (1, list(FIT_AXES)),
    "blank": (0, []),
    "guided": (1, list(FIT_AXES)),
    "insufficient": (1, []),
    "crop": None,
}
FULL = (0, 0, 0, 0, 1.0)
TILE = (7, 5, 23, 19, 0.625)
CASES = {
    "neutral": ({}, FULL),
    "rotation": ({0: 13.25}, FULL),
    "vertical": ({1: -0.75}, FULL),
    "horizontal": ({2: 0.44}, FULL),
    "shear": ({3: -0.18}, FULL),
    "specific": ({0: -9.5, 1: 0.73, 2: -0.39, 3: 0.14, 4: 37.0,
                  5: 1.5, 6: 62.0, 7: 1.28, 8: 1}, FULL),
    "cropped_tile": ({0: 6.0, 1: -0.35, 9: 1,
                      10: 0.15, 11: 0.9, 12: 0.18, 13: 0.86}, TILE),
    "invalid_crop": ({10: 0.5, 11: 0.5, 12: 0.6, 13: 0.6}, FULL),
}


def private_symbol_rvas(plugin, names, env):
    if hashlib.sha256(plugin.read_bytes()).hexdigest() != PLUGIN_SHA256:
        raise RuntimeError("private ashift calls require the pinned Windows plugin digest")
    toolchain = Path(sys.executable).parent
    symbols = subprocess.check_output(
        [str(toolchain / "nm.exe"), "--defined-only", str(plugin)], env=env, text=True, timeout=10,
    )
    addresses = {fields[2]: int(fields[0], 16) for fields in map(str.split, symbols.splitlines())
                 if len(fields) == 3 and fields[1] == "t"}
    headers = subprocess.check_output(
        [str(toolchain / "objdump.exe"), "-p", str(plugin)], env=env, text=True, timeout=10,
    )
    image_base = next(int(fields[1], 16) for fields in map(str.split, headers.splitlines())
                      if len(fields) == 2 and fields[0] == "ImageBase")
    return [f"{addresses[name] - image_base:x}" for name in names]


def capture_simplex(executable, plugin, output, env):
    rva, = private_symbol_rvas(plugin, ("simplex",), env)
    traces = []
    for workers in (1, 8):
        result = output / f"simplex.{workers}.out"
        subprocess.run(
            [str(executable), str(plugin), "simplex", rva,
             str(result), str(workers)], env=env, check=True, timeout=10,
        )
        traces.append(result.read_bytes())
    if traces[0] != traces[1]:
        raise RuntimeError("shipped simplex trace differs by worker count")

    trace = traces[0]
    count, = struct.unpack_from("<I", trace)
    offset = 4
    manifest = {"plugin_sha256": PLUGIN_SHA256, "trace_sha256": hashlib.sha256(trace).hexdigest(),
                "cases": []}
    for _ in range(count):
        dimension, evaluations = struct.unpack_from("<iI", trace, offset)
        offset += 8 + evaluations * (dimension + 1) * 8
        iterations, = struct.unpack_from("<i", trace, offset)
        offset += 4 + dimension * 8
        manifest["cases"].append({"dimension": dimension, "evaluations": evaluations,
                                  "iterations": iterations})
    if offset != len(trace):
        raise RuntimeError("unexpected bytes in simplex trace")
    (output / "simplex.json").write_text(json.dumps(manifest, indent=2) + "\n")
    print(f"{count} shipped simplex traces match bit-for-bit at one and eight workers")


def write_fit_declarations(source, output):
    # Use the reference declarations for Win64 structure layout without compiling
    # any part of the plugin into the runner.
    first = source.index("typedef enum dt_iop_ashift_method_t")
    last = source.index("typedef struct dt_iop_ashift_data_t", first)
    constants = re.findall(r"^#define (?:MAX_SAVED_LINES|\w+_RANGE_SOFT)\b[^\n]+", source, re.M)
    (output / "ashift-fit-declarations.h").write_text("\n".join(constants) + "\n" + source[first:last])


def summarize_fit(case, trace):
    if case == "crop":
        modes = list(struct.iter_unpack("<i4f", trace))
        if [mode for mode, *_ in modes] != [0, 1, 2] or modes[0][1:] != (0.0, 1.0, 0.0, 1.0):
            raise RuntimeError("unexpected shipped crop modes or uncropped bounds")
        if any(not (0 <= left < right <= 1 and 0 <= top < bottom <= 1)
               for _, left, right, top, bottom in modes[1:]):
            raise RuntimeError("invalid fitted crop bounds")
        return {"crop_modes": [{"mode": mode, "bounds": bounds} for mode, *bounds in modes]}

    header = struct.Struct("<4i2f")
    line = struct.Struct("<9fi3f")
    detected, count, vertical, horizontal, vertical_weight, horizontal_weight = header.unpack_from(trace)
    fit_start = header.size + count * line.size
    lines = list(line.iter_unpack(trace[header.size:fit_start]))
    fits = list(struct.iter_unpack("<2i4f", trace[fit_start:]))
    accepted = [axis for axis, success, *_ in fits if success]
    if ([axis for axis, *_ in fits] != list(FIT_AXES)
            or (detected, accepted) != FIT_CASES[case]
            or sum(fields[9] == 7 for fields in lines) != vertical
            or sum(fields[9] == 5 for fields in lines) != horizontal):
        raise RuntimeError(f"{case}: unexpected shipped fit coverage")
    return {
        "detected": bool(detected), "lines": count,
        "selected_vertical": vertical, "selected_horizontal": horizontal,
        "vertical_weight": vertical_weight, "horizontal_weight": horizontal_weight,
        "fits": {FIT_AXES[axis]: {"accepted": bool(success), "corrections": corrections}
                 for axis, success, *corrections in fits},
    }


def capture_fit(executable, plugin, output, env):
    rvas = private_symbol_rvas(plugin, ("_do_get_structure_auto.isra.0", "_draw_basic_line",
                                        "do_fit", "do_crop.isra.0"), env)
    manifest = {"plugin_sha256": PLUGIN_SHA256, "ransac_seed": 0x623, "fixtures": {}}
    for case in FIT_CASES:
        traces = []
        for workers in (1, 8):
            result = output / f"fit-{case}.{workers}.out"
            subprocess.run(
                [str(executable), str(plugin), "fit", *rvas, case, str(result), str(workers)],
                env=env, check=True, timeout=10,
            )
            traces.append(result.read_bytes())
        if traces[0] != traces[1]:
            raise RuntimeError(f"{case}: shipped fit differs by worker count")
        fixture = summarize_fit(case, traces[0])
        fixture["sha256"] = hashlib.sha256(traces[0]).hexdigest()
        manifest["fixtures"][case] = fixture
    (output / "fit.json").write_text(json.dumps(manifest, indent=2) + "\n")
    print(f"{len(FIT_CASES)} shipped fit traces match bit-for-bit at one and eight workers")


def capture(darktable, output, simplex_only=False, fit_only=False, corners=False):
    output.mkdir(parents=True, exist_ok=True)
    gcc_tmp = output / "gcc-tmp"
    gcc_tmp.mkdir(exist_ok=True)
    env = os.environ.copy()
    env["PATH"] = os.pathsep.join(
        (str(darktable / "install/bin"), str(Path(sys.executable).parent), env["PATH"])
    )
    commands = json.loads((darktable / "build/compile_commands.json").read_text())
    entry = next(row for row in commands if row["file"].endswith("/introspection_ashift.c"))
    flags = shlex.split(entry["command"].replace(chr(92), "/").split(" -o ", 1)[0])
    executable = output / "ashift-oracle.exe"
    write_fit_declarations((darktable / "src/src/iop/ashift.c").read_text(encoding="utf-8"), output)
    subprocess.run(
        [*flags[:flags.index("-include")], "-I", str(output), str(Path(__file__).with_suffix(".c")),
         str(darktable / "install/bin/libdarktable.dll"), "-lintl", "-lglib-2.0", "-o", str(executable)],
        env=env | {key: str(gcc_tmp) for key in ("TMP", "TEMP", "TMPDIR")},
        check=True,
        timeout=600,
    )

    plugin = darktable / "build/lib/darktable/plugins/libashift.dll"
    if simplex_only:
        capture_simplex(executable, plugin, output, env)
        return
    if fit_only:
        capture_fit(executable, plugin, output, env)
        return
    manifest = {"plugin_sha256": hashlib.sha256(plugin.read_bytes()).hexdigest(), "fixtures": {}}
    cases = CASES.copy()
    if corners:
        for bits in range(16):
            cases[f"corner{bits:02}"] = (
                {i: value if bits & (1 << i) else -value
                 for i, value in enumerate((45., .32, .32, .15))}, FULL)
    for name, (overrides, roi) in cases.items():
        params = [0.0, 0.0, 0.0, 0.0, 28.0, 1.0, 100.0, 1.0, 0, 0, 0.0, 1.0, 0.0, 1.0]
        for word, value in overrides.items():
            params[word] = value
        request = output / f"{name}.in"
        request.write_bytes(struct.pack("<8f2i4f", *params) + bytes(836) + struct.pack("<4if", *roi)
                            + (b"\x01" if name.startswith("corner") else b""))
        for kernel in FILTERS:
            hashes = []
            for workers in (1, 8):
                result = output / f"{name}-{kernel}.{workers}.out"
                subprocess.run(
                    [str(executable), str(plugin), str(output / "oracle.conf"),
                     str(request), str(result), kernel, str(workers)],
                    env=env, check=True, timeout=10,
                )
                hashes.append(hashlib.sha256(result.read_bytes()).hexdigest())
            if hashes[0] != hashes[1]:
                raise RuntimeError(f"{name}, {kernel}: shipped output differs by worker count")
            manifest["fixtures"][f"{name}-{kernel}"] = hashes[0]
    (output / "hashes.json").write_text(json.dumps(manifest, indent=2) + "\n")
    print(f"{len(manifest['fixtures'])} cases match bit-for-bit at one and eight workers")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("darktable", type=Path)
    parser.add_argument("output", type=Path)
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument("--simplex-only", action="store_true",
                       help="trace the optimizer in the digest-pinned DLL")
    modes.add_argument("--fit-only", action="store_true",
                       help="trace line selection, fitting and auto-crop in the digest-pinned DLL")
    modes.add_argument("--corners", action="store_true", help="also capture portrait warp extremes")
    args = parser.parse_args()
    capture(args.darktable.resolve(), args.output.resolve(), args.simplex_only, args.fit_only, args.corners)
