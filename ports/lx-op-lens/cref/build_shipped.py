"""Build a headless runner around the unchanged darktable lens/interpolation objects."""
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys

crate = Path(__file__).resolve().parents[1]
workspace = crate.parents[1]
reference = Path("C:/Dev/LUMINEXIS")
build = reference / "spikes/s4_dt_build/build"
source = reference / "spikes/s4_dt_build/src/src/iop/lens.cc"
msys = Path("C:/msys64/ucrt64")
out = crate / "target/cref"
temp = out / "tmp"
temp.mkdir(parents=True, exist_ok=True)
objects = [
    build / "lib/darktable/plugins/CMakeFiles/lens.dir/introspection_lens.cc.obj",
    build / "bin/CMakeFiles/lib_darktable.dir/common/interpolation.c.obj",
]
runtime = reference / "luminexis/runtime/darktable/bin"
dll = runtime / "liblensfun.dll"
dt_dll = build / "bin/libdarktable.dll"
hashes = {
    source: "E3CCD4D099109EBEFAA79E54AB3005841EC588A5D304D6F104D913C55DD44EB2",
    source.parents[1] / "common/interpolation.c": "BC6E37643182BACA13B38786FC672CB29601EFB97AED19D3D1DA117941370233",
    objects[0]: "EF341671A3557269FF539EA0F29BAB69E7B6E46A3D16FAE8F4250B81E5A9EF01",
    objects[1]: "E272F814C2810A225B3C5BE3E772909EC7A6A8D673F547D79FC182C82DFDA3DF",
    dt_dll: "CA14AA1FB650C9123F463485D9F0F7A482BAB2E81EFE39A68DCF13C2861EA456",
    source.parents[1] / "common/exif.cc": "0137E0BB1DAD7503C90F8BF4691BF086E4BBD33DC718D67D8034B9C57A8178CB",
    source.parents[1] / "common/image.h": "BAAE104588D281ED6A0342B13B6740F70A008152098CB26C8D73D92554C85030",
    dll: "B37CCC155B402647E7B4E2D30AC993F82EE482354321976A1B2C0E45939C4699",
}


def file_hash(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def verify():
    for path, expected in hashes.items():
        actual = file_hash(path).upper()
        if actual != expected:
            raise RuntimeError(f"{path}: expected {expected}, got {actual}")


env = dict(os.environ, PATH=str(msys / "bin") + os.pathsep + os.environ["PATH"])


def run(exe, *args, compile=False, capture=False):
    command_env = dict(env, TMP=str(temp), TEMP=str(temp), TMPDIR=str(temp)) if compile else env
    return subprocess.run(
        [str(exe), *map(str, args)], cwd=out, env=command_env, check=True,
        capture_output=capture, text=True, timeout=590,
    ).stdout


def data_manifest():
    db = workspace / "bench/work/lensfun-db/version_1"
    corpora = [workspace / "bench/work/corpus", Path("C:/Dev/LUMINEXIS_data/corpus")]
    extensions = set((crate / "cref/raw_extensions.txt").read_text().split())
    files = list(db.glob("*.xml"))
    for corpus in corpora:
        files.extend(file for file in corpus.rglob("*") if file.suffix.lower() in extensions)
    return {str(path): file_hash(path) for path in sorted(files) if path.is_file()}


verify()
inputs = data_manifest() if "--test" in sys.argv else None
if inputs is not None:
    (out / "input-sha256.json").write_text(json.dumps(inputs, indent=2) + "\n", encoding="utf-8")
    corpus_list = out / "corpus-files.txt"
    corpus_list.write_text("".join(f"{name}\n" for name in inputs if not name.endswith(".xml")), encoding="utf-8")
try:
    shutil.copyfile(dll, out / dll.name)
    entries = json.loads((build / "compile_commands.json").read_text())
    entry = next(e for e in entries if e["file"].endswith("/introspection_lens.cc"))
    command = entry["command"].split()
    flags = [flag for flag in command[1:command.index("-include")]
             if flag not in {"-Werror", "-Wfatal-errors", "-ffast-math"}]

    # Take the private struct declarations from the matching, hashed source.
    types = source.read_text(encoding="utf-8").split(
        "typedef enum dt_iop_lens_method_t", 1
    )[1].split("const char *name()", 1)[0]
    (out / "lens_types.h").write_text(
        "#define MAXKNOTS 16\n#define VIGSPLINES 512\n"
        "typedef enum dt_iop_lens_method_t" + types, encoding="utf-8",
    )

    supplied = {
        "dt_alloc_aligned", "dt_free_align", "dt_conf_get_string_const", "dt_print_ext",
        "dt_image_is_monochrome", "dt_iop_image_copy", "dt_iop_copy_image_roi", "dt_strlcpy_to_fixed",
    }
    unresolved = set()
    for obj in objects:
        unresolved.update(re.findall(r"^\s+U (\S+)$",
                          run(msys / "bin/nm.exe", "-u", obj, capture=True), re.MULTILINE))
    supplied |= {"dt_interpolation_compute_sample", "dt_interpolation_new"}
    stubs = sorted(name for name in unresolved - supplied
                   if name.startswith(("dt_", "dtgtk_", "cl_errstr", "getrusage")))
    (out / "stubs.cc").write_text(
        '#include <cstdio>\n#include <cstdlib>\n' + "".join(
            f'extern "C" void {name}() {{ std::fputs("unexpected {name}\\n", stderr); std::abort(); }}\n'
            for name in stubs
        ), encoding="utf-8",
    )
    run(msys / "bin/g++.exe", "-c", out / "stubs.cc", "-o", out / "stubs.o", compile=True)
    run(msys / "bin/g++.exe", *flags, "-I", out, "-include", "common/module_api.h",
        "-include", "iop/iop_api.h", crate / "cref/driver.cc", out / "stubs.o",
        *objects, "-o", out / "shipped.exe", "-llensfun", "-lgtk-3", "-lgobject-2.0",
        "-lgio-2.0", "-lglib-2.0", "-lintl", "-lwinpthread", "-lpsapi", "-lm",
        compile=True)
    run(msys / "bin/g++.exe", *flags, crate / "cref/metadata_driver.cc",
        "-o", out / "metadata.exe", "-lglib-2.0", "-lintl", "-lwinpthread", compile=True)
    if "--test" in sys.argv:
        run(sys.executable, crate / "cref/corpus_crops.py")
        env["CARGO_BUILD_JOBS"] = "8"
        env["LX_THREADS"] = "8"
        env["PATH"] = str(runtime) + os.pathsep + env["PATH"]
        env["LENS_METADATA_ORACLE"] = str(out / "metadata.exe")
        env["LENS_DARKTABLE_DLL"] = str(dt_dll)
        env["LENS_CORPUS_LIST"] = str(corpus_list)
        env["LENS_CORPUS"] = str(workspace / "bench/work/corpus")
        env["LENS_EXTENDED_CORPUS"] = "C:/Dev/LUMINEXIS_data/corpus"
        env["LENS_ORACLE"] = str(out / "shipped.exe")
        env["LENS_DATABASE"] = str(workspace / "bench/work/lensfun-db/version_1")
        run("cargo", "test", "--offline", "--release", "--manifest-path",
            crate / "Cargo.toml", "--", "--include-ignored", "--nocapture")
    print(out / "shipped.exe")
finally:
    verify()
    if inputs is not None:
        for name, expected in inputs.items():
            if file_hash(Path(name)) != expected:
                raise RuntimeError(f"An original changed during the gate: {name}")



