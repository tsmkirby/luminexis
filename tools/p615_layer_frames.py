"""Compare packed Fit and full frames for layered native edits against S4 darktable."""

import argparse
import json
import os
from pathlib import Path
from types import SimpleNamespace
from xml.etree import ElementTree as ET

import p705_mask_instances as mask
import p705_oracle as oracle
from p705_probe import capture, snapshot

DT = "{http://darktable.sf.net/}"
RDF = "{http://www.w3.org/1999/02/22-rdf-syntax-ns#}"
ET.register_namespace("x", "adobe:ns:meta/")
ET.register_namespace("rdf", RDF[1:-1])
ET.register_namespace("darktable", DT[1:-1])


def layered_history(case, directory):
    histories = {}
    for operation in ("exposure", "toneequal", case):
        xmp = directory / f"{operation}.xmp"
        mask.masked_history(operation, xmp)
        histories[operation] = ET.parse(xmp)

    tree = histories["exposure"]
    description = tree.find(f".//{RDF}Description")
    rows = description.find(f"{DT}history/{RDF}Seq")
    forms = description.find(f"{DT}masks_history/{RDF}Seq")
    rows[0].set(DT + "multi_name", "Foreground")
    order = description.get(DT + "iop_order_list").split(",")
    for index, operation in enumerate(("toneequal", case), 1):
        row = histories[operation].find(f".//{DT}history/{RDF}Seq/{RDF}li")
        row.set(DT + "num", str(index))
        row.set(DT + "multi_name", "Background")
        # The second layer uses a separate group and shares it across its two instances.
        blend = bytearray.fromhex(row.get(DT + "blendop_params"))
        blend[24:28] = (42).to_bytes(4, "little")
        row.set(DT + "blendop_params", blend.hex())
        rows.append(row)
        base = next(n for n in range(0, len(order), 2) if order[n] == operation)
        order[base + 2:base + 2] = [operation, "1"]
    for form, ident in zip(list(forms), [42, 43]):
        clone = ET.SubElement(forms, form.tag, form.attrib.copy())
        clone.set(DT + "mask_id", str(ident))
        points = bytearray.fromhex(form.get(DT + "mask_points"))
        if ident == 42:
            points[0:4] = (43).to_bytes(4, "little")
            points[4:8] = (42).to_bytes(4, "little")
        else:
            points[0:4] = bytes.fromhex("9a99193f")  # horizontal center 0.6
        clone.set(DT + "mask_points", points.hex())
    description.set(DT + "history_end", str(len(rows)))
    description.set(DT + "iop_order_list", ",".join(order))
    xmp = directory / "layers.xmp"
    tree.write(xmp, encoding="utf-8", xml_declaration=True)
    return xmp


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("app", type=Path)
    parser.add_argument("runtime", type=Path, help="S4 diagnostic runtime with thread reporting")
    parser.add_argument("photos", type=Path, nargs="+")
    args = parser.parse_args()
    oracle.APP = args.app.resolve()
    runtime = args.runtime.resolve()
    root = mask.ROOT / "target/p615/part3-layer-frames"
    root.mkdir(parents=True, exist_ok=True)
    import tempfile
    output = Path(tempfile.mkdtemp(prefix="run-", dir=root))
    print(f"Evidence directory {output}", flush=True)
    photos = [photo.resolve() for photo in args.photos]
    inputs = photos + [photo.with_name(photo.name + ".xmp") for photo in photos
                      if photo.with_name(photo.name + ".xmp").is_file()]
    before = snapshot(inputs, output / "before.json")
    exact = total = invariant = 0
    try:
        for photo in photos:
            for case in ("colorequal", "rgbcurve", "colorbalancergb"):
                directory = output / photo.name / case
                directory.mkdir(parents=True)
                xmp = layered_history(case, directory)
                os.environ["QT_QPA_PLATFORM"] = "offscreen"
                options = SimpleNamespace(runtime=runtime, xmp=xmp, workers=1, warm=False,
                                          stock=False, trace=False, save=False, detail=False,
                                          opencl=False, seed_demosaic=False,
                                          split_demosaic=False, serial_module=None)
                reference_dir = directory / "reference"
                oracle.capture(photo, reference_dir, options)
                records = json.loads((reference_dir / "frames.json").read_text(encoding="utf-8"))
                reference = {row["case"]: row for row in records["frames"] if "blake3" in row}
                assert reference.keys() == {"masked-fit", "masked-full"}, records
                previous = {}
                for workers in (1, 8):
                    os.environ["LX_PIPELINE_PROBE_XMP"] = str(xmp)
                    _, errors, rows = capture(oracle.APP, directory, runtime, [photo],
                                              "native", workers, None)
                    frames = {name: row for (_, name), row in rows.items()}
                    for name, row in reference.items():
                        actual = frames.get(name, [])
                        expected = [str(row["width"]), str(row["height"]), row["blake3"]]
                        match = not errors and actual[:3] == expected
                        total += 1
                        exact += match
                        if workers == 8:
                            invariant += len(actual) == 4 and previous[name][:3] == actual[:3]
                        previous[name] = actual
                        detail = f"darktable {row['micros']} us, native {actual[3]} us" if match else (
                            f"expected {expected}, got {actual or errors}")
                        print(photo.name, case, name, workers, "exact" if match else "FAIL",
                              detail, flush=True)
    finally:
        assert before == snapshot(inputs, output / "after.json")
    print(f"{exact}/{total} exact; {invariant}/{total // 2} worker invariant")
    return int(exact != total or invariant * 2 != total)


if __name__ == "__main__":
    raise SystemExit(main())
