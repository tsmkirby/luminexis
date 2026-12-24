"""P8-34: compare darktable and native export containers tag by tag."""

import argparse
import json
from pathlib import Path

# Tags whose bytes are a clock, an absolute path or a private camera blob.
VOLATILE_TAGS = {269, 306, 0x0132, 0x00fe, 0x0112, 700, 0x02bc, 33723, 34675, 0x83bb, 0x927c,
                 0xc634, 0xc65a, 0xc65b, 0xc68b, 0xc68c, 0xc68d, 0xc68e, 0xc68f, 0xc690, 0xc691,
                 0xc692, 0xc693, 0xc6f3, 0xc6f4, 0xc6f5, 0xc6f6, 0xc6f7, 0xc6f8, 0xc6f9, 0xc6fa,
                 0xc6fb, 0xc6fc, 0xc740, 0xc741, 0xc74e, 0xc761}
CONTAINER_KEYS = ("container", "markers", "chunks", "header", "frame", "jfif", "icc_bytes",
                  "icc_header", "icc_name", "icc_method", "cicp", "text", "text_zlib",
                  "iptc_bytes", "order")


def tag_key(key):
    group, number = key.split(":")
    return group, int(number)


def compare(reference, candidate, ignore_maker_notes=True):
    diffs = []
    for key in CONTAINER_KEYS:
        left, right = reference.get(key), candidate.get(key)
        if key in ("markers", "chunks") and left and right:
            # Lengths differ with the metadata payload; compare the order of names only.
            left = [item.split(":")[0] for item in left]
            right = [item.split(":")[0] for item in right]
        if key == "bytes":
            continue
        if left != right:
            diffs.append(f"{key}: dt={left} lx={right}")
    left_tags, right_tags = reference.get("tags", {}), candidate.get("tags", {})
    for key in sorted(set(left_tags) | set(right_tags), key=tag_key):
        number = tag_key(key)[1]
        if number in VOLATILE_TAGS and ignore_maker_notes:
            continue
        left, right = left_tags.get(key), right_tags.get(key)
        if left == right:
            continue
        if left is None:
            diffs.append(f"{key}: only in native {right}")
        elif right is None:
            diffs.append(f"{key}: only in darktable {left}")
        elif left[0] != right[0] or left[1] != right[1]:
            diffs.append(f"{key}: dt={left[:2]} lx={right[:2]}")
        else:
            diffs.append(f"{key}: dt={left[2]} lx={right[2]}")
    left_xmp = reference.get("xmp", "")
    right_xmp = candidate.get("xmp", "")
    if bool(left_xmp) != bool(right_xmp):
        diffs.append(f"xmp present: dt={bool(left_xmp)} lx={bool(right_xmp)}")
    return diffs


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("tags", type=Path)
    parser.add_argument("--json", type=Path)
    args = parser.parse_args()
    rows = json.loads(args.tags.read_text(encoding="utf-8"))
    summary = []
    for row in rows:
        label = f"{row['source']} {row['format']} {row['mode']}"
        if "reference" not in row or "candidate" not in row:
            summary.append({"case": label, "status": "missing",
                            "dt": row.get("dt_error"), "lx": row.get("lx_error")})
            print(f"--- {label}: MISSING dt={row.get('dt_error')} lx={row.get('lx_error')}")
            continue
        diffs = compare(row["reference"], row["candidate"])
        summary.append({"case": label, "status": "same" if not diffs else "diff",
                        "differences": diffs})
        print(f"--- {label}: {'MATCH' if not diffs else f'{len(diffs)} differences'}")
        for diff in diffs:
            print(f"      {diff}")
    if args.json:
        args.json.write_text(json.dumps(summary, indent=1), encoding="utf-8")


if __name__ == "__main__":
    main()
