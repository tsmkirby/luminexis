"""Compare drawn-mask duplicates at Fit and full with the pinned S4 CPU pipe."""

import argparse
import json
import os
import struct
import tempfile
from pathlib import Path
from types import SimpleNamespace
from xml.sax.saxutils import quoteattr

import p705_oracle as oracle
from p705_probe import capture, snapshot


ROOT = Path(__file__).resolve().parents[1]
REGISTRY = ROOT / "luminexis/crates/lx-history/data"
CASES = {
    "exposure": [(8, "f", 1.25)],
    "toneequal": [(16, "f", 0.5), (20, "f", 0.4)],
    "colorequal": [(28, "f", 1.2), (40, "f", 0.85)],
    "channelmixerrgb": [(0, "f", 1.10), (4, "f", -0.10), (132, "i", 4)],
    "channelmixerrgb-wb": [(120, "i", 7), (132, "i", 1), (136, "f", 0.34), (140, "f", 0.35)],
    "rgbcurve": [(12, "f", 0.8)],
    "colorbalancergb": [(9 * 4, "f", 0.06)],
    "denoiseprofile": [(8, "f", 1.25)],
    "bilat": [(12, "f", 0.5)],
    "bilat-grid": [(0, "i", 0), (4, "f", 25.0), (8, "f", 24.0), (12, "f", 0.5)],
}


def sparse(value):
    return bytearray(b"".join(
        bytes.fromhex(segment) if index % 2 == 0 else bytes(int(segment))
        for index, segment in enumerate(value.split("+"))
    ))


def masked_history(case, destination):
    operation = case.split("-", 1)[0]
    registry = [line.split("\t") for line in (REGISTRY / "registry.tsv").read_text().splitlines()]
    record = next(row for row in registry if row[:2] == ["M", operation])
    params = sparse(record[-2])
    defaults = [row[1] for row in registry if row[0] == "B"]
    blend = sparse(defaults[int(record[-1])])
    struct.pack_into("<I", blend, 0, 3)
    struct.pack_into("<f", blend, 16, 70.0)
    struct.pack_into("<i", blend, 24, 40)
    for offset, kind, value in CASES[case]:
        struct.pack_into("<" + kind, params, offset, value)
    order = [[name, "0"] for name in (REGISTRY / "orders.txt").read_text().splitlines()[3].split(",")]
    index = order.index([operation, "0"])
    order.insert(index + 1, [operation, "1"])
    out = (ROOT / "tools/p705_circle_mask.xmp").read_text()
    begin = out.index('      <rdf:li darktable:num')
    end = out.index("/>", begin) + 2
    attributes = {
        "num": "0", "operation": operation, "multi_priority": "1",
        "modversion": record[2], "enabled": "1", "params": params.hex(),
        "blendop_version": "14", "blendop_params": blend.hex(),
        "multi_name": "Local edit", "multi_name_hand_edited": "1",
    }
    item = "<rdf:li " + " ".join(f"darktable:{key}={quoteattr(value)}" for key, value in attributes.items()) + "/>"
    order_list = ",".join(value for entry in order for value in entry)
    out = out[:begin] + item + out[end:]
    out = out.replace('darktable:iop_order_version="4"',
                      f'darktable:iop_order_version="4" darktable:iop_order_list="{order_list}"')
    destination.write_text(out, encoding="utf-8")


def frames(capture_rows):
    return {case: row[:3] for (_, case), row in capture_rows.items()}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("app", type=Path)
    parser.add_argument("runtime", type=Path, help="private S4 test shim with --threads diagnostics")
    parser.add_argument("photo", type=Path)
    parser.add_argument("--case", action="append", choices=CASES)
    parser.add_argument("--trace", action="store_true", help="retain stage hashes")
    options = parser.parse_args()
    oracle.APP = options.app.resolve()
    photo = options.photo.resolve()
    runtime = options.runtime.resolve()
    output = ROOT / "target/p705/mask-instance-oracle"
    output.mkdir(parents=True, exist_ok=True)
    destination = Path(tempfile.mkdtemp(prefix="run-", dir=output))
    print(f"Evidence directory: {destination}", flush=True)
    os.environ["QT_QPA_PLATFORM"] = "offscreen"
    inputs = [photo, ROOT / "tools/p705_circle_mask.xmp"]
    if options.trace:
        os.environ["LX_PIPELINE_PROBE_STAGES"] = "1"
    if (sidecar := photo.with_name(photo.name + ".xmp")).is_file():
        inputs.append(sidecar)
    before = snapshot(inputs, destination / "before.json")
    expected_names = {"masked-fit", "masked-full"}
    total = exact = invariant = 0
    try:
        for case in options.case or CASES:
            folder = destination / case
            folder.mkdir(exist_ok=True)
            history = folder / "mask.xmp"
            masked_history(case, history)
            args = SimpleNamespace(
                runtime=runtime, xmp=history, workers=1, warm=False, stock=False, full_first=False,
                trace=options.trace, save=False, detail=False, opencl=False, seed_demosaic=False,
                split_demosaic=False, serial_module=None,
            )
            reference_folder = folder / "reference"
            oracle.capture(photo, reference_folder, args)
            manifest = json.loads((reference_folder / "frames.json").read_text(encoding="utf-8"))
            reference = {
                row["case"]: [str(row["width"]), str(row["height"]), row["blake3"]]
                for row in manifest["frames"] if "blake3" in row
            }
            assert reference.keys() == expected_names, manifest
            native = {}
            os.environ["LX_PIPELINE_PROBE_XMP"] = str(history)
            for workers in (1, 8):
                _, errors, rows = capture(oracle.APP, folder, runtime, [photo], "native", workers, None)
                native[workers] = frames(rows)
                for frame in sorted(expected_names):
                    actual = native[workers].get(frame)
                    passed = not errors and actual == reference[frame]
                    exact += passed
                    total += 1
                    print(case, frame, workers, "exact" if passed else f"expected {reference[frame]}, got {actual or errors}", flush=True)
            invariant += sum(
                len(native[1].get(frame, [])) == 3 and native[1][frame] == native[8].get(frame)
                for frame in expected_names
            )
    finally:
        assert before == snapshot(inputs, destination / "after.json")
    print(f"{exact}/{total} exact; {invariant}/{total // 2} worker invariant")
    return int(exact != total or invariant * 2 != total)


if __name__ == "__main__":
    raise SystemExit(main())
