"""Prepare darktable-cli runs, or time the full-frame Rust and shipped-object CPU kernels."""
import argparse
import hashlib
import os
from pathlib import Path
import re
import struct
import subprocess
import sys

crate = Path(__file__).resolve().parents[1]
root = crate.parents[1]
out = crate / "target/bench"
out.mkdir(parents=True, exist_ok=True)
extended = Path("C:/Dev/LUMINEXIS_data/corpus")
reference = Path("C:/Dev/LUMINEXIS")
dt_dll = reference / "spikes/s4_dt_build/build/bin/libdarktable.dll"
runtime = reference / "luminexis/runtime/darktable/bin"
msys = Path("C:/msys64/ucrt64/bin")
db = root / "bench/work/lensfun-db/version_1"

sys.dont_write_bytecode = True
sys.path.insert(0, str(root / "bench"))
from make_xmp import make_xmp

raw_extensions = set((crate / "cref/raw_extensions.txt").read_text().split())
benchmarks = {
    "nikon-z62": ("nikon", "*Z_6_2*.NEF", 1, "Nikon Z 6_2", "Nikkor Z 24-200mm f/4-6.3 VR", 70.0, 6.0),
    "fuji-xt5": ("fujifilm", "*X-T5*.RAF", 0, "X-T5", "XF18mmF2 R", 18.0, 4.0),
    "sony-a7r5": ("sony", "*7RM5*.ARW", 0, "ILCE-7RM5", "FE 50mm f/1.2 GM", 50.0, 1.2),
    "nikon-vignette": ("nikon", "*Z_6_2*.NEF", 2, "Nikon Z 6_2", "Nikkor Z 24-200mm f/4-6.3 VR", 70.0, 6.0),
}


def lens_params(method, *, camera="", lens="", focal=0.0, aperture=0.0, explicit=False, vignette=0.0):
    camera, lens = camera.encode(), lens.encode()
    assert len(camera) < 128 and len(lens) < 128
    body = struct.pack("<3i5fi128s128si7fi fi5f".replace(" ", ""),
                       method, 7, 0, 1.0, 0.0, focal, aperture, 1000.0, 1,
                       camera, lens, 0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0,
                       1, 1.0, int(explicit), vignette, 0.5, 0.5, 0.0, 0.0)
    assert len(body) == 356
    return body


def ps_literal(value):
    return "'" + str(value).replace("'", "''") + "'"


def prepare_cli():
    make_xmp(out / "baseline.xmp", [])
    make_xmp(out / "lensfun.xmp", [("lens", 10, lens_params(1).hex())])
    make_xmp(out / "embedded.xmp", [("lens", 10, lens_params(0).hex())])
    make_xmp(out / "vignette.xmp", [("lens", 10, lens_params(2, explicit=True, vignette=0.65).hex())])
    for name, (_, _, method, camera, lens, focal, aperture) in benchmarks.items():
        params = lens_params(method, camera=camera, lens=lens, focal=focal, aperture=aperture,
                             explicit=True, vignette=0.65 if method == 2 else 0.0)
        make_xmp(out / f"{name}-native.xmp", [("lens", 10, params.hex())])
    images = sorted({
        file for directory in [root / "bench/work/corpus", extended]
        for file in directory.rglob("*") if file.is_file() and file.suffix.lower() in raw_extensions
    })
    cli_path = reference / "spikes/s4_dt_build/install/bin/darktable-cli.exe"
    lines = [
        "param([string] $Filter = '*', [int] $Threads = 8, [string[]] $Modes = @('baseline','lensfun','embedded','vignette'),",
        "      [ValidateSet('off','on','both')][string] $OpenCL = 'both')",
        "$ErrorActionPreference = 'Stop'",
        "$cli = " + ps_literal(cli_path),
        "$env:PATH = " + ps_literal(str(runtime) + ";" + str(msys) + ";") + " + $env:PATH",
        "$images = @(",
    ]
    for index, image in enumerate(images):
        stem = f"{index:03d}-" + re.sub(r"[^A-Za-z0-9_-]", "_", image.stem)
        lines.append("    @{ Key = " + ps_literal(stem) + "; Raw = " + ps_literal(image) + " }")
    lines += [
        ")",
        "$devices = if ($OpenCL -eq 'both') { 'off', 'on' } else { $OpenCL }",
        "$selected = @($images | Where-Object { $_.Raw -like $Filter })",
        "if ($selected.Count -eq 0) { throw ('No RAWs match ' + $Filter) }",
        "$before = Get-FileHash -LiteralPath @($selected.Raw)",
        "try {",
        "foreach ($device in $devices) {",
        "    $run = Join-Path $PSScriptRoot ('darktable-' + $device + '-' + $Threads)",
        "    $cfg = (New-Item -ItemType Directory -Force (Join-Path $run 'config')).FullName",
        "    $cache = (New-Item -ItemType Directory -Force (Join-Path $run 'cache')).FullName",
        "    $tmp = (New-Item -ItemType Directory -Force (Join-Path $run 'tmp')).FullName",
        "    $env:TMP = $tmp",
        "    $env:TEMP = $tmp",
        "    $env:TMPDIR = $tmp",
        "    $argsCore = @('--configdir', $cfg, '--cachedir', $cache, '--tmpdir', $tmp,",
        "        '--library', ':memory:', '-t', $Threads, '-d', 'perf', '-d', 'opencl',",
        "        '--conf', 'write_sidecar_files=never', '--conf', 'plugins/lighttable/export/pixel_interpolator_warp=bicubic')",
        "    if ($device -eq 'off') { $argsCore += '--disable-opencl' }",
        "    else { $argsCore += @('--conf', 'opencl=TRUE') }",
        "    foreach ($image in $selected) {",
        "        foreach ($mode in $Modes) {",
        "            $file = Join-Path $run ($image.Key + '-' + $mode + '.tif')",
        "            $log = Join-Path $run ($image.Key + '-' + $mode + '.log')",
        "            $xmp = Join-Path $PSScriptRoot ($mode + '.xmp')",
        "            & $cli $image.Raw $xmp $file --width 0 --height 0 --core @argsCore *> $log",
        "            if ($LASTEXITCODE -ne 0) { throw ('darktable-cli failed with status ' + $LASTEXITCODE + ' see ' + $log) }",
        "        }",
        "    }",
        "}",
        "} finally {",
        "    $after = Get-FileHash -LiteralPath @($selected.Raw)",
        "    if (Compare-Object $before $after -Property Path,Hash) { throw 'A RAW original changed' }",
        "}",
    ]
    (out / "run-darktable.ps1").write_text("\n".join(lines) + "\n", encoding="utf-8-sig")
    print(f"Prepared {len(images)} RAW paths and benchmark XMPs under {out}")


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def native(name, threads, runs):
    directory, glob, method, camera, lens, focal, aperture = benchmarks[name]
    raw, = (extended / directory).glob(glob)
    before = digest(raw)
    env = dict(os.environ, PATH=os.pathsep.join([str(runtime), str(msys), os.environ["PATH"]]))
    reference_exe = crate / "target/cref/shipped.exe"
    target = Path(os.environ.get("CARGO_TARGET_DIR", root / "target")).resolve()
    rust_exe = target / "release/examples/full_frame.exe"
    ppm = out / f"{name}.ppm"
    params = out / f"{name}-params.bin"
    data = lens_params(method, camera=camera, lens=lens, focal=focal, aperture=aperture,
                       explicit=True, vignette=0.65 if method == 2 else 0.0)
    try:
        with ppm.open("wb") as stream:
            subprocess.run([str(msys / "dcraw_emu.exe"), "-4", "-q", "0", "-o", "0", "-t", "0",
                            "-Z", "-", str(raw)], cwd=out, env=env, stdout=stream, check=True, timeout=590)
        if method == 0:
            capture = out / f"{name}-metadata.bin"
            subprocess.run([str(crate / "target/cref/metadata.exe"), str(dt_dll), str(capture), str(raw)],
                           cwd=out, env=env, check=True, timeout=590)
            data += capture.read_bytes()
        params.write_bytes(data)
        for width in threads:
            env["LX_THREADS"] = str(width)
            answers = []
            for command in [
                [rust_exe, db, params, ppm, raw, runs],
                [reference_exe, db, params, ppm, "--bench", width, runs],
            ]:
                report = subprocess.run([str(arg) for arg in command], cwd=out, env=env,
                                        capture_output=True, text=True, check=True, timeout=590)
                print(report.stdout, end="", flush=True)
                answers.append(report.stdout.splitlines()[-1])
            if answers[0] != answers[1]:
                raise RuntimeError(f"full-frame word sum differs: {answers}")
    finally:
        if digest(raw) != before:
            raise RuntimeError(f"original RAW changed: {raw}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--native", choices=benchmarks)
    parser.add_argument("--threads", nargs="+", type=int, default=[1, 8])
    parser.add_argument("--runs", type=int, default=3)
    args = parser.parse_args()
    if args.native:
        native(args.native, args.threads, args.runs)
    else:
        prepare_cli()
