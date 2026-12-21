"""Generate named C field writers from the bundled libraw_types.h."""

import argparse
import re
from pathlib import Path


STRUCT = re.compile(
    r"(?:typedef\s+struct\s*\{([^{}]*)\}\s*(\w+)\s*;|struct\s+(ph1_t)\s*\{([^{}]*)\};)"
)
FIELD = re.compile(r"(\**)(\w+)\s*((?:\[[^\[\]]+\])*)")
TYPE = re.compile(r"((?:(?:enum|struct|unsigned|signed)\s+)?\w+)\s+(.+)", re.S)
POINTERS = {
    "xmpdata": "xmplen",
    "profile": "profile_length",
    "data": "len",
    "AFInfoData": "AFInfoData_length",
    "BurstTable_0x0056": "BurstTable_0x0056_len",
    "thumb": "tlength",
    "ph1_cblack": "sizes.raw_height * sizeof value->ph1_cblack[0]",
    "ph1_rblack": "sizes.raw_width * sizeof value->ph1_rblack[0]",
}
ALIASES = {
    "raw_alloc", "parent_class", "image", "raw_image", "color4_image",
    "color3_image", "float_image", "float3_image", "float4_image",
}
OPTION_STRINGS = {"output_profile", "camera_profile", "bad_pixels", "dark_frame"}


def generate(header):
    source = re.sub(r"/\*.*?\*/|//[^\n]*", "", header, flags=re.S)
    types = {
        name or named: body if name else named_body
        for body, name, named, named_body in STRUCT.findall(source)
    }
    writers = {}

    def writer(name):
        if name in writers:
            return
        c_type = "struct ph1_t" if name == "ph1_t" else name
        lines = [
            f"static void write_{name}(FILE *out, const char *path, const {c_type} *value)",
            "{",
        ]
        for declaration in types[name].split(";"):
            if not declaration.strip():
                continue
            match = TYPE.fullmatch(declaration.strip())
            if not match:
                raise ValueError(f"{name}: {declaration}")
            field_type, fields = match.groups()
            for field in fields.split(","):
                field = field.strip()
                ptr_array = re.fullmatch(r"\(\*(\w+)\)\[\d+\]", field)
                match = FIELD.fullmatch(field)
                if ptr_array:
                    pointer, member, suffix = "*", ptr_array[1], ""
                elif match:
                    pointer, member, suffix = match.groups()
                else:
                    raise ValueError(f"{name}: {field}")
                expr = f"value->{member}"
                if member in ALIASES:
                    continue
                if pointer:
                    if member in POINTERS:
                        length = f"value->{POINTERS[member]}"
                    elif member in OPTION_STRINGS:
                        length = f"strlen({expr}) + 1"
                    elif member == "custom_camera_strings":
                        lines.append(f'    write_string_list(out, path, "{member}", {expr});')
                        continue
                    else:
                        raise ValueError(f"{name}: unhandled pointer {member}")
                    lines.append(f'    field(out, path, "{member}", {expr}, {expr} ? {length} : 0);')
                    continue
                target = field_type.removeprefix("struct ")
                if target in types:
                    writer(target)
                    if suffix:
                        if suffix.count("[") != 1:
                            raise ValueError(f"{name}: nested array {member}")
                        lines.extend([
                            f"    for (size_t i = 0; i < sizeof {expr} / sizeof {expr}[0]; ++i) {{",
                            f'        char indexed[strlen(path) + sizeof ".{member}[]" + 24];',
                            f'        snprintf(indexed, sizeof indexed, "%s.{member}[%zu]", path, i);',
                            f"        write_{target}(out, indexed, &{expr}[i]);",
                            "    }",
                        ])
                    else:
                        lines.extend([
                            "    {",
                            f'        char child[strlen(path) + sizeof ".{member}"];',
                            f'        snprintf(child, sizeof child, "%s.{member}", path);',
                            f"        write_{target}(out, child, &{expr});",
                            "    }",
                        ])
                    continue
                lines.append(f'    field(out, path, "{member}", &{expr}, sizeof {expr});')
        writers[name] = "\n".join([*lines, "}"])

    writer("libraw_data_t")
    return "\n\n".join(writers.values()) + "\n"


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("header", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    args.output.write_text(generate(args.header.read_text(encoding="utf-8")), encoding="utf-8")
