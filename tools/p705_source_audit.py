"""Flag unaudited write and process launch sites in the photo load and export paths."""

import re
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
CRATES = ROOT / "luminexis/crates"
SITES = {
    CRATES / "lx-dtbridge/src/engine.rs": (
        "fs::File::create_new(&dst)",  # private Bridge import
    ),
    CRATES / "lx-app/src/camera.rs": (),
    CRATES / "lx-app/src/worker.rs": (
        "std::fs::copy(original, &copy)",  # worker test fixture
    ),
    CRATES / "lx-app/src/worker/native.rs": (),
    CRATES / "lx-app/src/export/mod.rs": (
        "tempfile::Builder::new()",  # private file in the export destination
        "temporary.persist_noclobber(&path)",
    ),
    CRATES / "lx-app/src/export/render.rs": (),
    CRATES / "lx-app/src/export/exif.rs": (),
    CRATES / "lx-app/src/export/iptc.rs": (),
    CRATES / "lx-library/src/metadata.rs": (
        "Command::new(&self.executable)",  # Exiv2 read commands and extraction on a copy
        'self.run(&["-pp"], path)',
        'self.run(&[&format!("-ep{number}"), "-l", destination], path)',  # extract into scratch
        'self.run(&[&format!("-ep{n}"), "-f"], &copy)',
        'self.run(&["-pX"], path)',
        'self.run(&["-PEkv"], path)',
        "fs::File::create_new(&copy)",
    ),
    CRATES / "lx-library/src/thumbnails.rs": (
        "tempfile::NamedTempFile::new_in(&dir)",  # thumbnail cache
        "temp.persist_noclobber(&path)",
    ),
    CRATES / "lx-pipe/src/raw_input/source.rs": (),
    ROOT / "ports/lx-rawspeed/src/io.rs": (
        "std::fs::OpenOptions::new()",  # read_file explicitly requests read access
        "std::fs::write(path, data.bytes())",  # separate output API, outside decoding
    ),
}
WATCH = re.compile(
    r"\b(?:OpenOptions|File|Command)::(?:new|create(?:_new)?)\s*\("
    r"|\bfs::(?:write|copy|rename|hard_link|remove_\w+|set_permissions)\s*\("
    r"|\b(?:NamedTempFile::|tempfile::Builder::new)|\.persist(?:_noclobber)?\s*\(|\.access_mode\s*\("
    r"|\.(?:write|append|truncate|create|create_new)\s*\(\s*true\s*\)"
    r"|\b(?:CreateFile[AW]|GENERIC_WRITE|FILE_WRITE_DATA|FILE_APPEND_DATA)\b"
    r"|\bself\.run\s*\("
)


def main():
    unreviewed = []
    for path, reviewed in SITES.items():
        source = path.read_text(encoding="utf-8")
        allowed = [
            (match.start(), match.end())
            for site in reviewed for match in re.finditer(re.escape(site), source)
        ]
        for match in WATCH.finditer(source):
            if any(first <= match.start() < last for first, last in allowed):
                continue
            line = source.count("\n", 0, match.start()) + 1
            unreviewed.append(f"{path.relative_to(ROOT)}:{line}: {match.group()}")
    if unreviewed:
        raise SystemExit("\n".join(unreviewed))
    print(f"Audited {len(SITES)} source-path files")


if __name__ == "__main__":
    main()
