"""Run the offscreen P7-01 oracle and verify photo integrity around every run."""

import argparse
import base64
import hashlib
import json
import os
from pathlib import Path
import shutil
import struct
import subprocess
import zlib


ROOT = Path(__file__).resolve().parents[4]
WORK = ROOT / "target/p701"
RUNTIME = ROOT / "luminexis/runtime/darktable"
MSYS = Path("C:/msys64/ucrt64/bin")
RAW_EXTENSIONS = set(".raf .3fr .cr3 .x3f .nef .crw .cr2 .dng .nrw .orf .erf .dcr .kdc .sti .rwl .rw2 .pef .mos .iiq .srw .arw .mrw".split())


def fingerprints(paths):
    result = {}
    for path in paths:
        with path.open("rb") as stream:
            result[str(path)] = hashlib.file_digest(stream, "sha256").hexdigest()
    return result


def prepare_fixtures(env):
    jpeg = WORK / "color.jpg"
    if not jpeg.exists():
        subprocess.run([MSYS / "gm.exe", "convert", "-size", "64x64", "xc:red", "-depth", "8", jpeg],
                       env=env, check=True, timeout=60)
    for filename, pixel in [("color.tif", b"\x24\x50\xa0"), ("gray.tif", b"\x80")]:
        # A single uncompressed, contiguous strip. Explicit photometric tags
        # avoid GraphicsMagick's palette optimization for solid colors.
        entries = 10
        data_offset = 8 + 2 + entries * 12 + 4
        rgb = len(pixel) == 3
        bits = data_offset if rgb else 8
        strip = data_offset + (6 if rgb else 0)
        tags = [(256, 4, 1, 64), (257, 4, 1, 64), (258, 3, len(pixel), bits), (259, 3, 1, 1),
                (262, 3, 1, 2 if rgb else 1), (273, 4, 1, strip), (277, 3, 1, len(pixel)),
                (278, 4, 1, 64), (279, 4, 1, 64 * 64 * len(pixel)), (284, 3, 1, 1)]
        header = struct.pack("<2sHIH", b"II", 42, 8, entries)
        table = b"".join(struct.pack("<HHII", *tag) for tag in tags) + b"\x00" * 4
        storage = struct.pack("<3H", 8, 8, 8) if rgb else b""
        (WORK / filename).write_bytes(header + table + storage + pixel * (64 * 64))
    paths = [WORK / f"edit-{name}.jpg" for name in ("current", "legacy", "multi")]
    blend = bytearray(420)
    blend[0] = 1
    compressed = "gz99" + base64.b64encode(zlib.compress(blend)).decode("ascii")
    current = ('darktable:num="0" darktable:operation="exposure" darktable:enabled="1" '
               'darktable:modversion="7" darktable:params="00000000000000000000803f00004842000080c00000000001000000" '
               f'darktable:blendop_version="14" darktable:blendop_params="{compressed}"')
    legacy = ('darktable:num="0" darktable:operation="exposure" darktable:enabled="1" '
              'darktable:modversion="2" darktable:params="000080b90000803f0000803f"')
    second = current.replace('num="0"', 'num="1"').replace('enabled="1"', 'enabled="0"')
    second += ' darktable:multi_priority="1" darktable:multi_name="Second" darktable:multi_name_hand_edited="1"'
    order = (ROOT / "luminexis/crates/lx-history/data/orders.txt").read_text().splitlines()[4].split(",")
    move = order.index("sharpen")
    order[move], order[move + 1] = order[move + 1], order[move]
    order = ",".join(f"{name},0" if name != "exposure" else "exposure,1,exposure,0" for name in order)
    for path, rows, ordering in zip(paths, [(current,), (legacy,), (current, second)],
                                   ['darktable:iop_order_version="5"'] * 2 + [f'darktable:iop_order_version="0" darktable:iop_order_list="{order}"']):
        if not path.exists():
            shutil.copyfile(WORK / "color.jpg", path)
        sidecar = path.with_suffix(".jpg.xmp")
        sidecar.write_text(f'''<x:xmpmeta xmlns:x="adobe:ns:meta/">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about="" xmlns:darktable="http://darktable.sf.net/"
    darktable:xmp_version="5" darktable:auto_presets_applied="1" darktable:history_end="1" {ordering}>
   <darktable:history><rdf:Seq>{''.join(f'<rdf:li {row}/>' for row in rows)}</rdf:Seq></darktable:history>
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>''', encoding="utf-8")
    return paths


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--corpus", type=Path, default=Path("C:/Dev/LUMINEXIS_data/corpus"))
    parser.add_argument("--raster-only", action="store_true")
    parser.add_argument("--workflow-only", choices=["display", "none"], help="capture workflow preset rows without opening photos")
    parser.add_argument("--legacy", action="store_true", help="capture legacy callback fixtures without opening photos")
    parser.add_argument("--workers", type=int, choices=[1, 8], required=True)
    args = parser.parse_args()
    env = dict(os.environ)
    env["PATH"] = os.pathsep.join([str(RUNTIME / "bin"), str(MSYS), env["PATH"]])
    env["P701_CAPTURE_EDITS"] = "1"
    if args.legacy:
        label = f"legacy-{args.workers}"
        config = WORK / f"config-{label}"
        config.mkdir(parents=True, exist_ok=True)
        cases = Path(__file__).with_name("legacy-layouts.txt").read_text(encoding="utf-8")
        layouts = WORK / "legacy-layouts.txt"
        layouts.write_text("\n".join(line for line in cases.splitlines() if line and not line.startswith("#")),
                           encoding="ascii")
        with (WORK / f"{label}.tsv").open("wb") as output:
            subprocess.run([WORK / "history-oracle.exe", RUNTIME / "share/darktable", RUNTIME / "lib/darktable",
                            config, str(args.workers), "--legacy", layouts], cwd=ROOT, env=env,
                           stdout=output, check=True, timeout=600)
        return
    if args.workflow_only:
        env["P701_WORKFLOW"] = "display-referred (legacy)" if args.workflow_only == "display" else "none"
        label = f"presets-{args.workflow_only}"
        config = WORK / f"config-{label}"
        config.mkdir(parents=True, exist_ok=True)
        with (WORK / f"{label}.tsv").open("wb") as output:
            subprocess.run([WORK / "history-oracle.exe", RUNTIME / "share/darktable", RUNTIME / "lib/darktable",
                            config, str(args.workers)], cwd=ROOT, env=env, stdout=output, check=True, timeout=600)
        return
    paths = [WORK / name for name in ("color.jpg", "color.tif", "gray.tif")]
    paths.extend(prepare_fixtures(env))
    if not args.raster_only:
        for root in [ROOT / "bench/work/corpus", args.corpus]:
            if not root.is_dir():
                raise FileNotFoundError(root)
            paths.extend(sorted(p for p in root.rglob("*") if p.suffix.lower() in RAW_EXTENSIONS))

    label = f"{'raster' if args.raster_only else 'matrix'}-{args.workers}"
    config = WORK / f"config-{label}"
    config.mkdir(parents=True, exist_ok=True)
    before = fingerprints(paths)
    (WORK / f"{label}-before.json").write_text(json.dumps(before, indent=2), encoding="utf-8")
    try:
        with (WORK / f"{label}.tsv").open("wb") as output, (WORK / f"{label}.log").open("wb") as log:
            subprocess.run([WORK / "history-oracle.exe", RUNTIME / "share/darktable",
                            RUNTIME / "lib/darktable", config, str(args.workers),
                            *paths], cwd=ROOT, env=env, stdout=output, stderr=log,
                           check=True, timeout=600)
    finally:
        after = fingerprints(paths)
        (WORK / f"{label}-after.json").write_text(json.dumps(after, indent=2), encoding="utf-8")
        if before != after:
            raise RuntimeError("photo integrity check failed")
        print(f"{label}: verified {len(paths)} unchanged photo hashes", flush=True)


if __name__ == "__main__":
    main()
