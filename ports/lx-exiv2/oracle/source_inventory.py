# SPDX-License-Identifier: GPL-2.0-or-later
"""Index source locations for the pinned Exiv2 port checklist."""

from pathlib import Path
import re


ROOT = Path(__file__).resolve().parents[3]
SOURCE = ROOT / "spikes/exiv2/exiv2-0.28.9"
OUTPUT = ROOT / "docs/ports/exiv2-source-inventory.md"
TYPE = re.compile(r"\b(?:enum\s+(?:class\s+)?|(?<!enum )\b(?:class|struct)\s+)"
                  r"(?:EXIV2API\s+)?([A-Za-z_]\w*(?:::\w+)*)"
                  r"\s*(?:final\s*)?(?:[{;]|:(?!:))")
FUNCTION = re.compile(
    r"(?m)^[ \t]*(?:\[\[[^\]\n]+\]\]\s*)*"
    r"(?P<prefix>(?:[\w:~*&<>,.]+[ \t]+)*[\w:~*&<>]*[ \t]*)"
    r"(?P<name>\boperator\s*(?:\(\)|\[\]|[+\-*/%=<>!&|^~,]+|[A-Za-z_]\w*)|~?[A-Za-z_]\w*)"
    r"\s*\((?P<args>[^;{}]*?)\)\s*(?:const\b\s*|noexcept\b\s*|override\b\s*|final\b\s*|&\s*)*"
    r"(?:=\s*(?:0|delete|default)\s*)?(?=[;{:])"
)
MASK = re.compile(r"//[^\n]*|/\*[\s\S]*?\*/|\"(?:\\.|[^\"\\\n])*\"|'(?:\\.|[^'\\\n])*'")
STATEMENTS = {"if", "for", "while", "switch", "return", "throw", "assert", "static_assert", "catch"}


def mask(match):
    return re.sub(r"[^\n]", " ", match.group())


def index(path):
    source = path.read_text(encoding="utf-8-sig", errors="replace")
    clean = MASK.sub(mask, source)

    def location(match, group=0):
        return source.count("\n", 0, match.start(group)) + 1

    types = [(match[1], location(match)) for match in TYPE.finditer(clean)]
    functions = []
    if path.suffix in {".h", ".hpp", ".incl_cpp"}:
        for match in FUNCTION.finditer(clean):
            name = "".join(match["name"].split())
            prefix = match["prefix"].strip()
            if prefix.split()[:1] in (["return"], ["throw"], ["else"]):
                continue
            # The prefix can include a scope qualifier, even on inline definitions.
            scope = re.search(r"([\w:]+::)$", prefix)
            if scope:
                name = scope[1] + name
            elif prefix and not prefix[-1].isspace() and match["prefix"][-1] not in " \t*&":
                name = prefix.split()[-1] + name
            if name not in STATEMENTS:
                functions.append((name, location(match, "name")))
    return len(source.splitlines()), types, functions


def format_index(symbols):
    by_name = {}
    for name, line in symbols:
        by_name.setdefault(name, []).append(str(line))
    return ", ".join(f"`{name}` ({'/'.join(lines)})" for name, lines in by_name.items())


def main():
    lines = ["# Exiv2 0.28.9 source inventory", "",
             "Locations are relative to `spikes/exiv2/exiv2-0.28.9`.",
             "Each box covers its whole file and all declarations in the indicated range.",
             "The lexical index lists named types and searchable header declaration anchors,",
             "including both sides of conditional compilation and some nonpublic declarations.",
             "Use the actual headers to reconcile overloads, templates, aliases, macros and public data fields.",
             "Keep a file open until its behavior and public declarations are covered in the phase tests.", ""]
    counts = [0, 0, 0]
    for directory in ("include", "src", "xmpsdk", "app"):
        lines.extend([f"## `{directory}/`", ""])
        for path in sorted((SOURCE / directory).rglob("*")):
            if not path.is_file():
                continue
            size, types, functions = index(path)
            counts[0] += 1
            counts[1] += len(types)
            counts[2] += len(functions)
            lines.append(f"- [ ] `{path.relative_to(SOURCE).as_posix()}` (1–{size})")
            if types:
                lines.append(f"  - Types {format_index(types)}")
            if functions:
                lines.append(f"  - Header declarations {format_index(functions)}")
        lines.append("")
    lines.extend(["## Generated headers", "",
                  "- [ ] `exv_conf.h` and `exiv2lib_export.h` from `cmake/` and `src/CMakeLists.txt`.",
                  "  Baseline values are from the installed MSYS2 UCRT64 headers.", ""])
    OUTPUT.write_text("\n".join(lines), encoding="utf-8")
    print(f"Indexed {counts[0]} files, {counts[1]} named type locations, {counts[2]} header anchors")


if __name__ == "__main__":
    main()
