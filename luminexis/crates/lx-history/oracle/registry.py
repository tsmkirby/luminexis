"""Extract platform-specific ABI constants as text from the pinned oracle."""

import argparse
import json
from pathlib import Path
import re


def sparse(blob):
    chunks = re.split(rb"(\x00{12,})", bytes.fromhex(blob))
    return "".join(f"+{len(chunk)}+" if i % 2 else chunk.hex() for i, chunk in enumerate(chunks))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("capture", type=Path, help="capture with unprofiled color JPEG first")
    parser.add_argument("orders", type=Path, help="pinned src/common/iop_order.c")
    parser.add_argument("wb", type=Path, help="pinned data/wb_presets.json")
    parser.add_argument("--alternate-presets", type=Path, help="directory with the display and none preset captures")
    args = parser.parse_args()
    data = Path(__file__).resolve().parents[1] / "data"
    data.mkdir(exist_ok=True)
    records = ["# darktable 5.6.2 Windows x64 ABI, unprofiled color JPEG baseline"]
    blends = []
    presets = ["# darktable 5.6.2 default-workflow autoapply rows from data.presets"]
    curves = ["# darktable 5.6.2 built-in basecurve reload_defaults patterns and serialized params"]
    curve_blobs = {}
    images = 0
    with args.capture.open(encoding="utf-8") as capture:
        for line in capture:
            cells = line.rstrip("\n").split("\t")
            if cells[0] == "P":
                presets.append("\t".join(cells[1:]))
            if cells[0] == "K":
                curve_blobs[bytes.fromhex(cells[1]).decode()] = sparse(cells[4])
            if cells[0] == "S":
                images += 1
            if (images and cells[0] in ("A", "E")) or images > 1:
                break
            if cells[0] == "M":
                blend = sparse(cells.pop())
                if blend not in blends:
                    blends.append(blend)
                cells[-1] = sparse(cells[-1])
                records.append("\t".join([*cells, str(blends.index(blend))]))
            if cells[0] == "F":
                records.append(line.rstrip("\n"))

    records.extend(f"B\t{blob}" for blob in blends)
    orders = []
    source = args.orders.read_text(encoding="utf-8")
    for name in ("legacy", "v30", "v30_jpg", "v50", "v50_jpg"):
        body = source.split(f"{name}_order[] = {{", 1)[1].split("\n};", 1)[0]
        entries = re.findall(r'\},\s*"([a-z0-9_]+)"\s*,\s*0\s*\}', body)
        assert entries[0] == "rawprepare" and entries[-1] == "gamma", (name, entries)
        orders.append(",".join(entries))

    source = (args.orders.parent.parent / "iop/basecurve.c").read_text(encoding="utf-8")
    for group, prefix in (("basecurve_presets", "_builtin_"), ("basecurve_camera_presets", "")):
        body = source.split(f"{group}[] = {{", 1)[1].split("\n};", 1)[0]
        patterns = re.findall(r'\{\s*(?:N_\()?"([^"\n]+)"\)?\s*,\s*"([^"\n]*)"\s*,\s*"([^"\n]*)"\s*,', body)
        assert patterns
        for i, (name, maker, model) in enumerate(patterns):
            curves.append("\t".join([group, str(i), name, maker, model, curve_blobs[prefix + name]]))
    wb = ["# First preset per make/model in darktable 5.6.2 data/wb_presets.json order"]
    for maker in json.loads(args.wb.read_text(encoding="utf-8"))["wb_presets"]:
        for model in maker["models"]:
            coefficients = model["presets"][0]["channels"][:3]
            wb.append("\t".join([maker["maker"], model["model"], *map(str, coefficients)]))
    assert len(curves) > 1 and records[-1].startswith("B\t")
    for filename, lines in [("registry.tsv", records), ("presets.tsv", presets), ("orders.txt", orders),
                            ("basecurves.tsv", curves), ("wb-fallback.tsv", wb)]:
        (data / filename).write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")
    if args.alternate_presets:
        for workflow in ("display", "none"):
            filename = f"presets-{workflow}.tsv"
            captured = (args.alternate_presets / filename).read_text(encoding="utf-8").splitlines()
            lines = [line.removeprefix("P\t") for line in captured if line.startswith("P\t")]
            assert lines
            header = f"# darktable 5.6.2 {workflow} workflow autoapply rows from data.presets"
            (data / filename).write_text("\n".join([header, *lines]) + "\n", encoding="utf-8", newline="\n")


if __name__ == "__main__":
    main()
