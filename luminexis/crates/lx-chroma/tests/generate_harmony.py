"""Regenerate with ChromaScope's venv, using -B to keep its tree read-only."""
from dataclasses import asdict
import json
import math
from pathlib import Path
import sys
from types import SimpleNamespace

sys.path.insert(0, r"C:\Dev\ChromaScope")
import numpy as np
from chromascope.advisor.harmony_rules import harmony_recommendations
from chromascope.analysis import skin
from chromascope.color import xyz_to_display_srgb
from chromascope.harmony import ORDER, OFFSETS, analyze_harmony, fit_at, normalized_wheel

FIXTURES = Path(__file__).resolve().parent / "fixtures"


def clean(value):
    if isinstance(value, dict):
        return {k: clean(v) for k, v in value.items()}
    if isinstance(value, (list, tuple)):
        return [clean(v) for v in value]
    if isinstance(value, (float, np.floating)) and not math.isfinite(value):
        return None
    if isinstance(value, np.generic):
        return value.item()
    return value


def case(name, raw, count, fraction, skin_metrics):
    metrics = {"chromatic_fraction": fraction, **skin_metrics}
    analysis = SimpleNamespace(
        scopes={"wheel_hist": raw, "wheel_hist_count": count}, metrics=metrics
    )
    report = analyze_harmony(analysis)
    weights = normalized_wheel(analysis)
    report_data = asdict(report)
    for cluster in report_data["clusters"]:
        cluster["start"], cluster["end"] = int(cluster["start"]), int(cluster["end"])
    advice = [[asdict(r) for r in harmony_recommendations(analysis, report, fit)]
              for fit in report.fits]
    for recommendations in advice:
        for rec in recommendations:
            evidence = rec["evidence"]
            if "start" in evidence:
                evidence["start"], evidence["end"] = int(evidence["start"]), int(evidence["end"])
    rotations = [-12.25, 359.9999997, 360.0, 88.5]
    return {
        "name": name,
        "raw": raw.tolist(),
        "count": None if count is None else count.tolist(),
        "skin_metrics": skin_metrics,
        "report": report_data,
        "best": None if report.best is None else report.best.harmony,
        "pinned": [asdict(fit_at(weights, h, angle)) for h, angle in zip(ORDER, rotations)],
        "advice": advice,
    }


def main():
    inputs = json.loads((FIXTURES / "manifest.json").read_text())["images"]
    cases = []
    for filename in inputs:
        image = json.loads((FIXTURES / filename).read_text())
        analysis = image["analysis"]
        xyz = np.asarray(image["xyz"], dtype=np.float32).reshape(image["height"], image["width"], 3)
        measures = skin.compute(xyz_to_display_srgb(xyz))
        cases.append(case(filename, np.asarray(analysis["wheel_hist"]),
                          np.asarray(analysis["wheel_hist_count"]), analysis["chromatic_fraction"], measures))

    for index, h in enumerate(ORDER):
        raw = np.zeros(360)
        for i, delta in enumerate(OFFSETS[h]):
            anchor = int((24 + delta) % 360)
            raw[anchor] = 17 + 5 * i
            raw[(anchor + 1) % 360] = 2
        cases.append(case(h.value, raw, None, 0.45, {}))

    distributions = [
        ("skin_overlap", {0:20, 25:16, 54:5, 191:27, 224:1, 301:2},
         dict(skin_share=0.08, skin_angle_median=121, skin_angle_iqr=28, skin_sat_median=0.71,
              skin_hue_start=356, skin_hue_end=38)),
        ("people_small", {0:20, 25:16, 54:5, 191:27}, dict(
            skin_share=0.001, skin_angle_median=149, skin_sat_median=0.12, skin_source="people",
            skin_count=65, skin_faces=2)),
        ("brush", {85:80, 270:2}, dict(skin_share=0.43, skin_angle_median=114,
             skin_angle_iqr=31, skin_sat_median=0.33, skin_source="brush", skin_count=5029)),
        ("warm_surface", {3:37, 92:31, 185:27, 262:24}, dict(
             skin_share=0.46, skin_angle_median=138, skin_angle_iqr=26, skin_sat_median=0.44)),
        ("near_empty", {359:8, 0:6, 1:6, 45:2}, dict(skin_share=0.008, skin_angle_median=132)),
        ("wrap_and_ties", {359:8, 0:6, 1:3, 127:3, 128:5, 193:17}, {}),
        ("accent", {66:96, 251:4}, {}),
        ("empty", {}, {}),
    ]
    for name, bins, measures in distributions:
        raw = np.zeros(360)
        for bin_index, weight in bins.items():
            raw[bin_index] = weight
        cases.append(case(name, raw, None, 0.03 if name == "near_empty" else 0.7, measures))

    patches = [([0.64, 0.45, 0.30], 180), ([0.60, 0.35, 0.33], 100),
               ([0.45, 0.30, 0.33], 35), ([0.43, 0.44, 0.15], 100)]
    rgb = np.repeat([patch for patch, _ in patches], [count for _, count in patches], axis=0)
    raw = np.zeros(360)
    raw[32] = 32
    measured = case("encoded_skin_patches", raw, None, 0.76, skin.compute(rgb))
    measured["skin_patches"] = patches
    cases.append(measured)

    destination = FIXTURES / "harmony.json"
    destination.write_text(json.dumps(clean(cases), ensure_ascii=False, allow_nan=False,
                                      separators=(",", ":")) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
