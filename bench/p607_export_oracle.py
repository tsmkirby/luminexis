"""Prepare full-corpus CLI commands and explicit XMP edit fixtures without running darktable."""
import argparse
import json
from pathlib import Path

from make_xmp import make_xmp, sharpen_params


def quote(value):
    return "'" + str(value).replace("'", "''") + "'"


def ps_command(*args):
    return "& " + " ".join(map(quote, args))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--darktable-cli", required=True)
    args = parser.parse_args()
    repo = Path(__file__).resolve().parent.parent
    root = repo / "luminexis/target/p607-oracle"
    corpus = repo / "bench/work/fullcorpus"
    formats = {
        "jpeg": ("jpg", ["jpeg/quality=95", "jpeg/subsample=1"]),
        "tiff8": ("tif", ["tiff/bpp=8", "tiff/compress=0", "tiff/shortfile=FALSE"]),
        "tiff16": ("tif", ["tiff/bpp=16", "tiff/compress=0", "tiff/pixelformat=FALSE", "tiff/shortfile=FALSE"]),
        "tiff32": ("tif", ["tiff/bpp=32", "tiff/compress=0", "tiff/shortfile=FALSE"]),
        "png8": ("png", ["png/bpp=8"]),
        "png16": ("png", ["png/bpp=16"]),
        "tiff32-2048": ("tif", ["tiff/bpp=32", "tiff/compress=0", "tiff/shortfile=FALSE"]),
    }
    extensions = {".3fr", ".arw", ".cr2", ".cr3", ".crw", ".dcr", ".dng", ".erf", ".iiq", ".kdc", ".mos", ".mrw", ".nef", ".nrw", ".orf", ".pef", ".raf", ".rw2", ".rwl", ".srw", ".sti"}
    sources = sorted(p for p in corpus.rglob("*") if p.is_file() and p.suffix.lower() in extensions)
    if not sources:
        raise SystemExit(f"No RAW files in {corpus}")
    (root / "xmp").mkdir(parents=True, exist_ok=True)
    for folder in [*(root / "dt" / fmt for fmt in formats), root / "dt-config", root / "dt-cache"]:
        folder.mkdir(parents=True, exist_ok=True)
    cli = ["param([switch]$UseOpenCL)", "$ErrorActionPreference = 'Stop'", "$env:OMP_NUM_THREADS = '8'",
           "$failures = 0", "$device = if ($UseOpenCL) { @('--conf', 'opencl=TRUE') } else { @('--disable-opencl') }"]
    lx = ["$ErrorActionPreference = 'Stop'", "$env:CARGO_BUILD_JOBS = '6'", "$env:LX_THREADS = '8'", "$env:LX_QUIET_CRASH = '1'", "$failures = 0"]
    compare = ["param([switch]$SkipMissingLuminexis)", *lx, "$skipped = 0"]
    manifest = []
    for index, source in enumerate(sources, 1):
        key = f"{index:03d}-{source.stem}"
        xmp = root / "xmp" / f"{key}.xmp"
        make_xmp(xmp, [("sharpen", 1, sharpen_params(radius=1.0, amount=0.35, threshold=0.5))])
        manifest.append({"source": str(source), "name": key, "xmp": str(xmp)})
        lx.append(ps_command("cargo", "run", "--offline", "--release", "--manifest-path", repo / "luminexis/Cargo.toml", "-p", "lx-app", "--example", "export_fixture", "--", source, xmp, key))
        lx.append("if ($LASTEXITCODE -ne 0) { $failures++ }")
        cli.append(f"$source = {quote(source.as_posix())}")
        cli.append("$before = (Get-FileHash -LiteralPath $source -Algorithm SHA256).Hash")
        cli.append("$sidecar = $source + '.xmp'")
        cli.append("$sidecarBefore = if (Test-Path -LiteralPath $sidecar) { (Get-FileHash -LiteralPath $sidecar).Hash }")
        for fmt, (ext, conf) in formats.items():
            oracle = root / "dt" / fmt / f"{key}.{ext}"
            ours = root / "lx" / fmt / f"{key}.{ext}"
            config = [arg for c in conf for arg in ("--conf", f"plugins/imageio/format/{c}")]
            size = ("--width", "2048", "--height", "2048") if fmt == "tiff32-2048" else ()
            cli.append(f"if (Test-Path -LiteralPath {quote(oracle)}) {{ throw 'Oracle output already exists' }}")
            command = ps_command(args.darktable_cli, source.as_posix(), xmp.as_posix(), oracle.as_posix(),
                                 "--hq", "true", "--icc-type", "LIN_REC2020", "--icc-intent", "RELATIVE_COLORIMETRIC",
                                 "--apply-custom-presets", "false", *size, "--core", "--configdir", (root / "dt-config").as_posix(),
                                 "--cachedir", (root / "dt-cache").as_posix(), "--library", ":memory:", "--conf", "write_sidecar_files=never", "-d", "perf", *config)
            cli.append("$timer = [Diagnostics.Stopwatch]::StartNew()")
            cli.append(command + " @device")
            cli.append("$result = $LASTEXITCODE")
            cli.append(f"Write-Host {quote(key + '/' + fmt)} $timer.Elapsed.TotalSeconds")
            cli.append("if ((Get-FileHash -LiteralPath $source -Algorithm SHA256).Hash -ne $before) { throw 'Original changed' }")
            cli.append("$sidecarAfter = if (Test-Path -LiteralPath $sidecar) { (Get-FileHash -LiteralPath $sidecar).Hash }")
            cli.append("if ($sidecarAfter -ne $sidecarBefore) { throw 'Original sidecar changed' }")
            cli.append("if ($result -ne 0) { $failures++; Write-Warning ('darktable-cli exited ' + $result) }")
            compare.append(f"if ($SkipMissingLuminexis -and !(Test-Path -LiteralPath {quote(ours)})) {{ $skipped++ }} else {{")
            compare.append(ps_command("cargo", "run", "--offline", "--release", "--manifest-path", repo / "luminexis/Cargo.toml", "-p", "lx-app", "--example", "export_compare", "--", ours, oracle))
            compare.append("if ($LASTEXITCODE -ne 0) { $failures++ } }")
    compare.append("Write-Host (\"$skipped comparisons skipped for missing LUMINEXIS files\")")
    for name, commands in (("darktable", cli), ("luminexis", lx), ("compare", compare)):
        commands.append("if ($failures -ne 0) { throw (\"$failures commands failed\") }")
        (root / f"{name}.ps1").write_text("\ufeff" + "\n".join(commands) + "\n", encoding="utf-8")
    (root / "manifest.json").write_text(json.dumps(manifest, indent=2), encoding="utf-8")
    print(f"Prepared {len(manifest)} XMPs and {len(manifest) * len(formats)} comparisons in {root}")


if __name__ == "__main__":
    main()
