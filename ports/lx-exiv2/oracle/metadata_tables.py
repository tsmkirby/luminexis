# SPDX-License-Identifier: GPL-2.0-or-later
"""Translate the pinned standard EXIF and XMP descriptor tables to Rust."""

import re

from iptc_datasets import LITERAL, ROOT, SOURCE, string


DESTINATION = ROOT / "ports/lx-exiv2/src/metadata"
TYPES = dict(zip(
    "unsignedByte asciiString unsignedShort unsignedLong unsignedRational signedByte undefined "
    "signedShort signedLong signedRational tiffFloat tiffDouble tiffIfd unsignedLongLong "
    "signedLongLong tiffIfd8 string date time comment directory xmpText xmpAlt xmpBag xmpSeq "
    "langAlt invalidTypeId".split(),
    "BYTE ASCII SHORT LONG RATIONAL SBYTE UNDEFINED SSHORT SLONG SRATIONAL FLOAT DOUBLE IFD "
    "LONG8 SLONG8 IFD8 STRING DATE TIME COMMENT DIRECTORY XMP_TEXT XMP_ALT XMP_BAG XMP_SEQ "
    "LANG_ALT INVALID".split(),
    strict=True,
))


def uncomment(code):
    return re.sub(rf"{LITERAL}|//[^\n]*|/\*[\s\S]*?\*/",
                  lambda match: match[0] if match[0].startswith('"') else " ", code)


def entries(code, array):
    start = re.search(rf"\b{array}\[\]\s*(?:=\s*)?\{{", code).end()
    tokens = re.compile(rf"{LITERAL}|[{{}},()]|[^\s{{}},()\"]+")
    fields, parts = [], []
    depth = 0
    for match in tokens.finditer(code, start):
        token = match[0]
        if token == "{":
            assert depth == 0, (array, token)
            depth = 1
        elif token == "}":
            if depth == 0:
                return
            assert depth == 1, (array, token)
            yield fields + (["".join(parts)] if parts else [])
            depth = 0
            fields, parts = [], []
        elif token == "," and depth == 1:
            fields.append("".join(parts))
            parts = []
        elif depth:
            parts.append(token)
            depth += (token == "(") - (token == ")")
    raise ValueError(f"Unterminated array {array}")


def enum_members(header, name):
    body = re.search(rf"enum class {name}[^{{]*\{{([^}}]+)\}};", header)[1]
    members = [member.strip() for member in body.split(",") if member.strip() and "=" not in member]
    assert all(member.isidentifier() for member in members), members
    return {member: index for index, member in enumerate(members)}


def write(name, upstream, lines):
    header = [
        "// SPDX-License-Identifier: GPL-2.0-or-later",
        f"// Derived from Exiv2 0.28.9 {upstream}.",
        "// Copyright (C) 2004-2022 Exiv2 authors.",
        "// Regenerate with oracle/metadata_tables.py.",
        "",
    ]
    (DESTINATION / name).write_text("\n".join(header + lines) + "\n", encoding="utf-8")


def descriptor(lines, name, fields):
    lines.extend([f"    {name} {{", *(f"        {key}: {val}," for key, val in fields),
                  "    },"])


def vendor_tables():
    vendors = ("canon", "nikon", "olympus", "panasonic", "pentax", "sony",
               "minolta", "fuji", "samsung", "sigma", "casio")
    sources = {
        vendor: uncomment((SOURCE / f"src/{vendor}mn_int.cpp").read_text(encoding="utf-8"))
        for vendor in vendors
    }
    tables = {}
    for code in sources.values():
        for method, array in re.findall(
            r"const TagInfo\*\s+(\w+::tagList\w*)\(\)\s*\{\s*return\s+(\w+);\s*\}", code
        ):
            tables[method] = (code, f"{method.split('::')[0]}::{array}")
    return sources, tables


def exif_tables():
    code = uncomment((SOURCE / "src/tags_int.cpp").read_text(encoding="utf-8"))
    vendors, vendor_methods = vendor_tables()
    header = uncomment((SOURCE / "include/exiv2/tags.hpp").read_text(encoding="utf-8"))
    ifds, sections = (enum_members(header, enum) for enum in ("IfdId", "SectionId"))
    tables = {method: (name, code, array) for method, name, array in [
        ("ifdTagList", "IMAGE", "ifdTagInfo"), ("exifTagList", "PHOTO", "exifTagInfo"),
        ("gpsTagList", "GPS", "gpsTagInfo"), ("iopTagList", "IOP", "iopTagInfo"),
        ("mpfTagList", "MPF", "mpfTagInfo"), ("mnTagList", "MAKER_NOTE", "mnTagInfo"),
    ]}
    group_entries = [row for row in entries(code, "groupInfo") if row[-1] != "nullptr"]
    for _, _, group, method in group_entries:
        if method in tables:
            continue
        source, array = vendor_methods[method]
        tables[method] = (string(group).strip('"').upper(), source, array)
    lines = ["use super::{ExifGroup, TagInfo, TypeId};", ""]
    count = 0
    lookup_tables = {}
    string_tables = {}
    aliases = dict(re.findall(
        r"std::ostream& ([\w:]+)\([^{}]+\)\s*\{\s*return EXV_PRINT_TAG\((\w+)\)\(os, value, metadata\);\s*\}",
        "\n".join([code, *vendors.values()]),
    ))
    for table, source, array in tables.values():
        lines.append(f"static {table}: &[TagInfo] = &[")
        for tag, name, title, desc, ifd, section, kind, count_field, printer in entries(
            source, array
        ):
            if "::" in array and printer.isidentifier():
                member = array.split("::")[0] + "::" + printer
                if re.search(rf"\b{member}\s*\(", source):
                    printer = member
            descriptor(lines, "TagInfo", [
                ("tag", tag), ("name", string(name)), ("title", string(title)),
                ("description", string(desc)), ("preferred_ifd", str(ifds[ifd.split("::")[1]])),
                ("section", str(sections[section.split("::")[1]])),
                ("kind", f"TypeId::{TYPES[kind.split('::')[-1]]}"), ("count", count_field),
                ("printer", f'"{printer}"'),
            ])
            macro = re.fullmatch(
                r"(EXV_PRINT_TAG(?:_NO_ERROR|_BITMASK|_BITLIST_ALL_LE)?|EXV_PRINT_STRING_TAG_[124]|"
                r"EXV_PRINT_COMBITAG(?:_MULTI)?)\((\w+)(?:,\d+)*\)", printer
            )
            lookup = macro[2] if macro else aliases.get(printer)
            if lookup:
                origin = next(
                    (s for s in [source, code, *vendors.values()]
                     if re.search(rf"\b{lookup}\[\]\s*[={{]", s)), None
                )
                if origin is None:
                    raise ValueError(f"Missing lookup {lookup} in {array}")
                collection = (string_tables if macro and macro[1].startswith("EXV_PRINT_STRING")
                              else lookup_tables)
                assert collection.setdefault(lookup, origin) == origin, lookup
            count += 1
        lines.extend(["];", ""])
    lines.append("pub(super) static GROUPS: &[ExifGroup] = &[")
    groups = 0
    for ifd, name, group, table in group_entries:
        descriptor(lines, "ExifGroup", [
            ("id", str(ifds[ifd.split("::")[1]])), ("ifd_name", string(name)),
            ("name", string(group)), ("tags", tables[table][0]),
        ])
        groups += 1
    lines.append("];")
    lines.extend(["", "pub(super) fn enum_labels(table: &str) -> Option<&'static [(i64, &'static str)]> {",
                  "    match table {"])
    for table in sorted(lookup_tables):
        lines.append(f'        "{table}" => Some(&[')
        for number, label in entries(lookup_tables[table], table):
            if re.fullmatch(r"'.'", number):
                number = ord(number[1])
            lines.append(f"            ({number}, {string(label)}),")
        lines.append("        ]),")
    lines.extend(["        _ => None,", "    }", "}"])
    lines.extend(["", "pub(super) fn string_labels(table: &str) -> Option<&'static [(&'static str, &'static str)]> {",
                  "    match table {"])
    for table, source in sorted(string_tables.items()):
        lines.append(f'        "{table}" => Some(&[')
        for key, label in entries(source, table):
            lines.append(f"            ({string(key)}, {string(label)}),")
        lines.append("        ]),")
    lines.extend(["        _ => None,", "    }", "}"])
    lines.extend(["", "pub(super) fn enum_alias(printer: &str) -> Option<&'static str> {", "    match printer {"])
    for printer, table in sorted(aliases.items()):
        if table in lookup_tables:
            lines.append(f'        "{printer}" => Some("{table}"),')
    lines.extend(["        _ => None,", "    }", "}"])
    write("exif_tables.rs", "tags_int.cpp, tags.hpp and the maker-note descriptor sources", lines)
    print(f"Translated {count} EXIF descriptors including sentinels across {groups} groups")


def xmp_tables():
    code = uncomment((SOURCE / "src/properties.cpp").read_text(encoding="utf-8"))
    namespaces = [entry for entry in entries(code, "xmpNsInfo") if entry[0] != "nullptr"]
    properties = dict.fromkeys(table for _, _, table, _ in namespaces if table != "nullptr")
    lines = ["use super::{Namespace, PropertyInfo, TypeId, XmpPrinter};", ""]
    count = 0
    for index, table in enumerate(properties):
        name = f"PROPERTIES_{index}"
        properties[table] = name
        lines.append(f"static {name}: &[PropertyInfo] = &[")
        for prop, title, value_type, kind, category, desc in entries(code, table):
            if prop == "nullptr":
                continue
            descriptor(lines, "PropertyInfo", [
                ("name", string(prop)), ("title", string(title)), ("value_type", string(value_type)),
                ("kind", f"TypeId::{TYPES[kind]}"), ("external", str(category == "xmpExternal").lower()),
                ("description", string(desc)),
            ])
            count += 1
        lines.extend(["];", ""])
    lines.append("pub(super) static NAMESPACES: &[Namespace] = &[")
    for uri, prefix, table, desc in namespaces:
        descriptor(lines, "Namespace", [
            ("uri", string(uri)), ("prefix", string(prefix)), ("description", string(desc)),
            ("properties", properties.get(table, "&[]")),
        ])
    lines.append("];")
    lines.extend(["", "pub(super) fn printer(key: &str) -> Option<XmpPrinter> {", "    match key {"])
    for key, printer in entries(code, "xmpPrintInfo"):
        macro = re.fullmatch(r"(EXV_PRINT_TAG|EXV_PRINT_VOCABULARY(?:_MULTI)?)\((\w+)\)", printer)
        if not macro:
            lines.append(f'        {string(key)} => Some(XmpPrinter::Common("{printer}")),')
            continue
        operator, table = macro.groups()
        variant = {"EXV_PRINT_TAG": "Enum", "EXV_PRINT_VOCABULARY": "Vocabulary",
                   "EXV_PRINT_VOCABULARY_MULTI": "MultiVocabulary"}[operator]
        lines.append(f'        {string(key)} => Some(XmpPrinter::{variant}(&[')
        for code_value, label in entries(code, table):
            codestr = code_value if variant == "Enum" else string(code_value)
            lines.append(f"            ({codestr}, {string(label)}),")
        lines.append("        ])),")
    lines.extend(["        _ => None,", "    }", "}"])
    write("xmp_tables.rs", "properties.cpp", lines)
    print(f"Translated {count} XMP property descriptors across {len(namespaces)} prefixes")


def maker_arrays():
    code = uncomment((SOURCE / "src/tiffimage_int.cpp").read_text(encoding="utf-8"))
    header = uncomment((SOURCE / "include/exiv2/tags.hpp").read_text(encoding="utf-8"))
    ifds = enum_members(header, "IfdId")
    types = dict(zip(
        "ttUnsignedByte ttAsciiString ttUnsignedShort ttUnsignedLong ttUnsignedRational "
        "ttSignedByte ttUndefined ttSignedShort ttSignedLong ttSignedRational".split(),
        "BYTE ASCII SHORT LONG RATIONAL SBYTE UNDEFINED SSHORT SLONG SRATIONAL".split(),
        strict=True,
    ))
    orders = {"invalidByteOrder": "Invalid", "littleEndian": "Little", "bigEndian": "Big"}
    rows = re.findall(
        r"\{\{(0x[\da-fA-F]+),\s*IfdId::(\w+)\},\s*EXV_(?:SIMPLE_)?BINARY_ARRAY"
        r"\((\w+)(?:,\s*(\w+))?\)\}", code
    )
    lines = ["use super::{ArrayLayout, ByteOrder, TypeId};", "",
             "pub(in crate::tiff) fn array_layout(ifd: u32, tag: u16) -> Option<ArrayLayout> {",
             "    match (ifd, tag) {"]
    count = 0
    for tag, parent, cfg, definitions in rows:
        match = re.search(
            rf"\b{cfg}\s*=\s*\{{\s*IfdId::(\w+),\s*(\w+),\s*\w+,\s*(\w+),"
            r"\s*\w+,\s*\w+,\s*(\w+),\s*\{\s*0,\s*(\w+),\s*1\s*\}", code
        )
        group, order, transform, concat, default = match.groups()
        if transform != "notEncrypted":
            continue
        lines.extend([
            f"        ({ifds[parent]}, {tag}) => Some(ArrayLayout {{",
            f"            ifd: {ifds[group]},",
            f"            order: ByteOrder::{orders[order]},",
            f"            concat_gaps: {concat},",
            f"            default: TypeId::{types[default]},",
            "            fields: &[",
        ])
        if definitions:
            for offset, kind, size in entries(code, definitions):
                lines.append(f"                ({offset}, TypeId::{types[kind]}, {size}),")
        lines.extend(["            ],", "        }),"])
        count += 1
    lines.extend(["        _ => None,", "    }", "}"])
    path = DESTINATION.parent / "tiff/maker/arrays.rs"
    path.parent.mkdir(exist_ok=True)
    path.write_text(
        "// SPDX-License-Identifier: GPL-2.0-or-later\n"
        "// Derived from Exiv2 0.28.9 tiffimage_int.cpp by the Exiv2 authors.\n"
        "// Regenerate with oracle/metadata_tables.py.\n\n" + "\n".join(lines) + "\n",
        encoding="utf-8",
    )
    print(f"Translated {count} fixed maker-note binary array layouts")


if __name__ == "__main__":
    DESTINATION.mkdir(exist_ok=True)
    exif_tables()
    xmp_tables()
    maker_arrays()
