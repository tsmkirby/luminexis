# SPDX-License-Identifier: GPL-2.0-or-later
"""Translate the two pinned IIM dataset descriptor arrays to Rust."""

import ast
import json
from pathlib import Path
import re


ROOT = Path(__file__).resolve().parents[3]
SOURCE = ROOT / "spikes/exiv2/exiv2-0.28.9"
LITERAL = r'"(?:[^"\\]|\\.)*"'
TEXT = rf'(?:N_\(\s*)?((?:{LITERAL}\s*)+)\)?'
ENTRY = re.compile(
    rf'\{{IptcDataSets::(\w+),\s*{TEXT},\s*{TEXT},\s*{TEXT},\s*'
    rf'(true|false),\s*(true|false),\s*(\d+),\s*(\d+),\s*Exiv2::(\w+),\s*'
    rf'IptcDataSets::(\w+),\s*{TEXT}\s*\}}'
)
KINDS = {"date": "Date", "time": "Time", "string": "String", "unsignedShort": "Short",
         "undefined": "Undefined"}


def string(literals):
    return json.dumps("".join(ast.literal_eval(item) for item in re.findall(LITERAL, literals)),
                      ensure_ascii=False)


def main():
    header = (SOURCE / "include/exiv2/datasets.hpp").read_text(encoding="utf-8")
    code = (SOURCE / "src/datasets.cpp").read_text(encoding="utf-8")
    constants = dict(re.findall(r"uint16_t (\w+) = (\d+);", header))
    entries = list(ENTRY.findall(code))
    if len(entries) != code.count("{IptcDataSets::") - 3:
        raise RuntimeError(f"Unmatched dataset descriptors: {len(entries)}")
    lines = ["// SPDX-License-Identifier: GPL-2.0-or-later",
             "// Derived from Exiv2 0.28.9 datasets.cpp by Brad Schick and Gilles Caulier.",
             "// Regenerate with oracle/iptc_datasets.py.", "",
             "use super::{Dataset, IptcType};", "", "pub(super) static DATASETS: &[Dataset] = &["]
    for tag, name, title, description, mandatory, repeatable, minimum, maximum, kind, record, ps in entries:
        fields = [f"record: {constants[record]}", f"tag: {constants[tag]}", f"name: {string(name)}",
                  f"title: {string(title)}", f"description: {string(description)}",
                  f"mandatory: {mandatory}", f"repeatable: {repeatable}",
                  f"minimum: {minimum}", f"maximum: {maximum}", f"kind: IptcType::{KINDS[kind]}",
                  f"photoshop_name: {string(ps)}"]
        lines.extend(["    Dataset {", *(f"        {field}," for field in fields), "    },"])
    lines.extend(["];"])
    destination = ROOT / "ports/lx-exiv2/src/iptc/datasets.rs"
    destination.parent.mkdir(exist_ok=True)
    destination.write_text("\n".join(lines) + "\n", encoding="utf-8")
    print(f"Translated {len(entries)} dataset descriptors")


if __name__ == "__main__":
    main()
