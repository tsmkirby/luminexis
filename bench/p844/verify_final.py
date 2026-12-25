"""Resumable independent verification of P8-45 on Windows."""
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
from contextlib import nullcontext
import statistics
import subprocess
import sys
import tempfile
import time
import tomllib

sys.dont_write_bytecode = True
import round6 as r

api = r.api
r.REPORT = api.ROOT / "docs/tasks/P8-45-verify.md"
r.LOGS = api.WORK / "final"
r.LOGS.mkdir(exist_ok=True)
WORKSPACE = api.ROOT / "luminexis"
PORTS = api.ROOT / "ports"
STATE = r.LOGS / "checkpoint.json"
FAULT = re.compile(r"0x80000003|0x[cC]0000(?:005|01[dD]|409|374)|STATUS_(?:ACCESS_VIOLATION|ILLEGAL_INSTRUCTION|STACK_BUFFER_OVERRUN|HEAP_CORRUPTION)")
DONE = json.loads(STATE.read_text()) if STATE.exists() else {}
PHOTOS = dict(api.PHOTOS)

def save(key, value):
    DONE[key] = value
    temporary = STATE.with_suffix(".tmp")
    temporary.write_text(json.dumps(DONE, indent=2), encoding="utf-8")
    os.replace(temporary, STATE)

def hashes():
    return {key: api.hash_file(path) for key, path in PHOTOS.items()}

def run(key, command, cwd, env=None, kind="bench", retry_failure=False):
    if key in DONE:
        return DONE[key]
    codes = []
    before = hashes()
    for attempt in range(1, 4):
        log = r.LOGS / f"{key}-{attempt}.log"
        with api.gate(kind), tempfile.TemporaryDirectory(prefix="p845-suite-", dir=api.WORK) as scratch:
            environment = api.environment() | r.ORACLES | {
                "TMP": scratch, "TEMP": scratch, "TMPDIR": scratch, "LX_QUIET_CRASH": "1",
                "LX_DATA": str(Path(scratch) / "data"),
                "LX_LIBRARY_STORE": str(Path(scratch) / "library"),
                "CARGO_TARGET_TMPDIR": str(Path(scratch) / "integration"),
                "LX_TEST_SCRATCH": str(Path(scratch) / "isolated"),
            } | (env or {})
            if "CARGO_MANIFEST_DIR" not in environment:
                environment["CARGO_MANIFEST_DIR"] = str(cwd)
            start = time.monotonic()
            code = r.launch(command, cwd, log, environment)
        contents = log.read_text(encoding="utf-8", errors="replace")
        codes.append(code)
        details = [line.strip() for line in contents.splitlines() if line.startswith("test result:")
                   or line.endswith(" ... FAILED") or "p95" in line or "storage timings" in line]
        if hashes() != before:
            raise RuntimeError(f"Source photo hash changed during {key}")
        r.append(f"- {key}, attempt {attempt}. Exit {r.displayed(code)}. {time.monotonic()-start:.2f} s. "
                 f"{' '.join(details)} Log {log}.")
        print(key, attempt, r.displayed(code), flush=True)
        if code and "access is denied" in contents.casefold() and not details and kind == "heavy":
            raise RuntimeError(f"Build path denied. Command, tool and exact path in {log}")
        if not code or not (FAULT.search(contents) or code in (0xC0000005, 0xC000001D)
                            or (retry_failure and attempt == 1)):
            break
    result = {"codes": codes, "exit": code, "log": str(log)}
    save(key, result)
    return result

def normal(path):
    return Path(os.fspath(path).replace("\\", "/"))


def changed_ports():
    def sources(path):
        path = normal(path)
        files = [*path.glob("Cargo.toml"), *path.glob("build.rs"), *path.glob("src/**/*"),
                 *path.glob("tests/**/*"), *path.glob("benches/**/*")]
        return {normal(f).relative_to(path): hashlib.sha256(f.read_bytes()).digest() for f in files if f.is_file()}
    return [path.name for path in sorted(PORTS.iterdir()) if (path / "Cargo.toml").exists()
            and sources(path) != sources(r.BASE / "ports" / path.name)]

def artifacts(log):
    for line in Path(log).read_text(encoding="utf-8", errors="replace").splitlines():
        try:
            item = json.loads(line)
        except ValueError:
            continue
        if item.get("reason") == "compiler-artifact" and item.get("executable") and item["profile"]["test"]:
            target = item["target"]
            manifest = Path(item["manifest_path"])
            yield target["name"], target["kind"][0], Path(item["executable"]), manifest.parent

def workspace_suite(package, engines=("",), root=WORKSPACE, revision="final"):
    result = run(f"{revision}-{package}-build", [*r.CARGO, "-p", package, "--no-run", "--message-format=json"],
                 root, {"CARGO_TARGET_DIR": str(r.BASE_TARGET if revision == "base" else api.WORK)}, "heavy")
    if result["exit"]:
        return
    binaries = [(name, kind, exe, cwd) for name, kind, exe, cwd in artifacts(result["log"])
                if cwd.name == package]
    if not binaries:
        raise RuntimeError(f"No test artifacts found in {result['log']}")
    for engine in engines:
        env = {"LX_TEST_RENDER_ENGINE": engine} if engine else {}
        for name, kind, exe, cwd in binaries:
            label = f"{revision}-{package}-{engine or 'default'}-{kind}-{name}"
            run(label, [exe, "--nocapture"], cwd, env, retry_failure=True)
    run(f"{revision}-{package}-doc", [*r.CARGO, "-p", package, "--doc"], root,
        {"CARGO_TARGET_DIR": str(r.BASE_TARGET if revision == "base" else api.WORK)}, "heavy")

def colorout_with_oracle():
    key = "lx-op-colorout-staged-lcms2-complete"
    if key in DONE:
        return
    source = Path("C:/Dev/LUMINEXIS/bench/p469_icc/lcms2-fixtures")
    before = {normal(path).relative_to(source):api.hash_file(path) for path in source.rglob("*") if path.is_file()}
    with tempfile.TemporaryDirectory(prefix="p845-colorout-", dir=api.WORK) as temp:
        folder = Path(temp)
        workspace = folder / "luminexis"
        workspace.mkdir()
        ignore = shutil.ignore_patterns("target", ".git", ".agents", ".codex")
        for crate in ("lx-op-colorout","lx-op-colorin","lx-par","lx-vmath"):
            shutil.copytree(PORTS / crate, folder/"ports"/crate, ignore=ignore)
        for fixture in ("colorin","colorout"):
            shutil.copytree(PORTS/"fixtures"/fixture, folder/"ports/fixtures"/fixture)
        shutil.copytree(WORKSPACE/"crates/lx-cms", workspace/"crates/lx-cms", ignore=ignore)
        metadata = tomllib.loads((WORKSPACE/"Cargo.toml").read_text(encoding="utf-8"))["workspace"]["package"]
        config = '[workspace]\nresolver = "2"\nmembers = ["crates/lx-cms"]\n[workspace.package]\n'
        for name,value in metadata.items():
            config += f"{name} = {json.dumps(value)}\n"
        (workspace/"Cargo.toml").write_text(config,encoding="utf-8")
        snapshots = folder / "bench/p469_icc/lcms2-fixtures"
        shutil.copytree(source,snapshots)
        shutil.copyfile(source.parent/"icc_bench_common.rs",snapshots.parent/"icc_bench_common.rs")
        if before != {name:api.hash_file(snapshots/name) for name in before}:
            raise RuntimeError("LCMS oracle snapshot differs")
        run(key,r.CARGO,folder/"ports/lx-op-colorout",kind="heavy",retry_failure=True)
        if before != {name:api.hash_file(source/name) for name in before}:
            raise RuntimeError("LCMS source oracle SHA-256 changed")
    r.append(f"- Color Output used {len(before)} read-only LCMS capture files, staged and hash-checked.")

def ports():
    selection = sorted(set(changed_ports()) | {
        "lx-vmath", "lx-op-channelmixerrgb", "lx-op-sigmoid", "lx-op-colorin",
        "lx-op-colorout", "lx-op-colorbalancergb", "lx-op-finalscale",
        "lx-op-demosaic-rcd", "lx-op-demosaic-xtrans",
    })
    if "port-selection" not in DONE:
        r.append(f"- Port inventory from source comparison with base, plus required ports. {', '.join(selection)}.")
        save("port-selection", selection)
    for port in selection:
        if port == "lx-op-colorout":
            colorout_with_oracle()
            continue
        if port == "lx-op-demosaic-xtrans":
            if port not in DONE:
                r.xtrans_oracle_suite()
                save(port, {"log": str(r.LOGS / "xtrans-staged-oracle.log")})
            continue
        if port == "lx-par" and not (PORTS / port / "Cargo.lock").exists():
            stage = r.LOGS / "lx-par-source"
            if not stage.exists():
                import shutil
                shutil.copytree(PORTS / port, stage, ignore=shutil.ignore_patterns("target"))
            run(port, ["cargo", "test", "--offline", "--release"], stage, kind="heavy")
            continue
        cmd = [*r.CARGO]
        if port == "lx-vmath":
            cmd += ["--", "--include-ignored"]
        run(port, cmd, PORTS / port, kind="heavy", retry_failure=True)

def storage_and_loss():
    suites = {}
    for revision, root, target in (("base", r.BASE / "luminexis", r.BASE_TARGET), ("final", WORKSPACE, api.WORK)):
        options = {"CARGO_TARGET_DIR": str(target)}
        result = run(f"{revision}-lx-app-storage-build", [*r.CARGO, "-p", "lx-app", "--lib",
                     "--no-run", "--message-format=json"], root, options, "heavy")
        if not result["exit"]:
            suites[revision] = next((exe,cwd) for _, kind, exe, cwd in artifacts(result["log"])
                                    if cwd.name == "lx-app" and kind == "lib")
    for i in range(5):
        for revision in (("base","final") if i % 2 == 0 else ("final","base")):
            if revision in suites:
                exe,cwd = suites[revision]
                run(f"{revision}-storage-{i+1}", [exe, "edit_storage_timings_and_full_state", "--nocapture"], cwd,
                    {"LX_TEST_RENDER_ENGINE": "native"})
    for revision,(exe,cwd) in suites.items():
        run(f"{revision}-storage-full", [exe,"--nocapture"],cwd,{"LX_TEST_RENDER_ENGINE": "native"})
    result = DONE.get("final-lx-app-build", {})
    if not result.get("exit", 1):
        exe,cwd = next((exe,cwd) for name, _, exe, cwd in artifacts(result["log"]) if name == "device_loss_paint")
        for engine in ("native","native-vulkan"):
            for i in range(1,11):
                run(f"final-loss-{engine}-{i}",[exe,"--nocapture"],cwd,{"LX_TEST_RENDER_ENGINE":engine})


EXTRA = {
    "canon-6d": "canon/Canon_-_EOS_6D_-_RAW.CR2",
    "sony-a200": "sony/Sony_-_DSLR-A200_-_12bit_12bit_compressed_(3_2).ARW",
    "pentax-k10d": "pentax/Pentax_-_K10D_-_12bit_12bit_compressed_(3_2).PEF",
    "panasonic-lx7": "panasonic/Panasonic_-_DMC-LX7_-_16_9.RW2",
    "olympus-e10": "olympus/Olympus_-_E-10_-_16bit_(4_3).ORF",
}
VARIANTS = ("default", "off", "max", "masked", "agx", "filmic",
            "mixer-1", "mixer-2", "mixer-4", "mixer-8")

def compare_export(left, right, w, h, folder, env, log):
    def compare(a, b, width, label):
        result = subprocess.run([api.DEVELOP_DT, "--compare-perceptual", a, b, str(width*h), str(width)],
                                env=env, creationflags=api.NO_WINDOW, capture_output=True, text=True, timeout=120)
        line = " ".join(result.stdout.splitlines())
        log.write(f"{label} exit {r.displayed(result.returncode)} {line} {result.stderr}\n")
        return f"{label} exit {r.displayed(result.returncode)} {line}"
    comparisons = [compare(left, right, w, "whole")]
    # Report the last six columns and their complementary interior separately.
    for label, x, width in [("left-six",0,6), ("right-six",w-6,6), ("interior",0,w-6)]:
        paths = [folder / f"{label}-{side}.f32" for side in ("cpu", "gpu")]
        for original, part in zip((left, right), paths):
            with original.open("rb") as source, part.open("wb") as out:
                for y in range(h):
                    source.seek((y*w+x)*16)
                    out.write(source.read(width*16))
        comparisons.append(compare(*paths, width, label))
        for part in paths:
            part.unlink()
    return comparisons

def picture_matrix(core_only=False, edge_only=False):
    photos = {key: PHOTOS[key] for key in ("d750","d850","xt5")}
    photos.update({key: api.CORPUS / "rawspeed" / path for key,path in EXTRA.items()})
    source = api.HERE / "r6_pictures.rs"
    direct = ("lx_core", "lx_history", "lx_pipe", "lx_par", "lx_op_colorout",
              "lx_op_finalscale", "bytemuck", "wgpu", "pollster")
    binaries = {}
    for label,root,target in (("base",r.BASE,r.BASE_TARGET),("final",api.ROOT,api.WORK)):
        binary = r.harness_build(root,target,label,"final-pictures",source,direct,
                                 round6=label=="final",final=label=="final")
        if not binary:
            r.append(f"- Picture matrix blocked by the {label} harness build.")
            return
        binaries[label] = binary
    env = api.environment() | r.ORACLES | {"LX_QUIET_CRASH": "1"}
    groups = [(camera,variant,"bits") for camera in photos for variant in VARIANTS]
    groups = [(camera,"resize-matrix","gpu") for camera in ("d750","d850","xt5")] + groups
    groups += [(camera,variant,kind) for camera in ("d750","d850","xt5")
               for variant,kind in (("masked","gpu"),("masked","fallback"),("off","fallback"))]
    if edge_only:
        groups = [(c,"edge-repeat","gpu") for c in ("d750","xt5")]
        groups.extend(("xt5","masked-export-only",mode) for mode in ("gpu","fallback"))
    if core_only:
        groups = [item for item in groups if item[1] == "default" or item[2] != "bits"]
    for camera,variant,mode in groups:
        key = f"pictures-{camera}-{variant}-{mode}"
        if key in DONE:
            continue
        raw = photos[camera]
        before = api.hash_file(raw)
        report = r.LOGS / f"{key}.log"
        left_binary = binaries["base"] if mode == "bits" else binaries["final"]
        right_backend = "cpu" if mode == "bits" else mode
        exits = {}
        mismatches = []
        distances = []
        counts = 0
        with api.gate("bench"), tempfile.TemporaryDirectory(prefix="p845-pictures-", dir=api.WORK) as temp:
            folder = Path(temp)
            copy = folder / raw.name
            shutil.copyfile(raw,copy)
            if api.hash_file(copy) != before:
                raise RuntimeError("photo snapshot hash changed")
            with report.open("w",encoding="utf-8") as log:
                log.write(f"SHA-256 before {before}\n")
                for side,binary,backend in (("left",left_binary,"cpu"),("right",binaries["final"],right_backend)):
                    spot = folder / side
                    exits[side] = []
                    for attempt in range(3):
                        if spot.exists():
                            shutil.rmtree(spot)
                        result = r.picture_run(binary,copy,spot,backend,variant,env)
                        exits[side].append(r.displayed(result[0]))
                        log.write(f"{side} attempt {attempt+1} exit {r.displayed(result[0])}\n{result[2]}\n")
                        log.flush()
                        if result[0] not in (0xC0000005,0xC000001D):
                            break
                    if side == "left":
                        left = result
                    else:
                        right = result
                names = sorted({*left[1],*right[1]})
                for name in names:
                    # Only the common requested picture must have the same extent.
                    if "-published" in name:
                        continue
                    if name not in left[1] or name not in right[1]:
                        mismatches.append(f"{name}: missing frame")
                        continue
                    a = r.frame_pair(left,folder/"left",name)
                    b = r.frame_pair(right,folder/"right",name)
                    matching = r.picture_compare(binaries["final"],a,b,name,
                                                  "bits" if mode == "bits" else "gpu",log,env)
                    counts += 1
                    if mode != "bits" and variant in ("resize-matrix","edge-repeat","masked-export-only") and name.startswith("export-") and a[1:] == b[1:]:
                        distances.extend(f"{name} {line}" for line in
                                         compare_export(a[0],b[0],a[1],a[2],folder,env,log))
                    if not matching:
                        mismatches.append(name)
                    a[0].unlink()
                    b[0].unlink()
                after = api.hash_file(raw)
                log.write(f"SHA-256 after {after}\n")
                if after != before or api.hash_file(copy) != before:
                    raise RuntimeError("original photo SHA-256 changed")
        r.append(f"- {key}. Compared {counts} frames. Exits {exits}. Outside strict gate or absent {mismatches}. "
                 f"{' '.join(distances)} Log {report}.")
        save(key, {"compared":counts,"mismatches":mismatches,"exits":exits,"distances":distances})
        print(key, counts, mismatches, exits, flush=True)


def mask_app_checks():
    key = "final-app-masked-route"
    binary = r.harness_build(api.ROOT,api.WORK,"final","p845_mask_probe",api.HERE/"final_mask_probe.rs",
                             ("lx_app","lx_semantic","slint","blake3"),package="lx-app",cargo_targets=())
    if not binary:
        r.append("- Real-app masked fallback probe build failed. See the exact compiler exit and log above.")
        return
    for camera in ("d850","xt5"):
        case = f"{key}-{camera}"
        if case in DONE:
            continue
        with api.gate("bench"), tempfile.TemporaryDirectory(prefix="p845-mask-app-",dir=api.WORK) as scratch:
            root = Path(scratch)
            original = PHOTOS[camera]
            before = api.hash_file(original)
            snapshot = root / original.name
            shutil.copyfile(original,snapshot)
            env = api.environment() | {"LX_DATA":str(root/"data"),"LX_LIBRARY_STORE":str(root/"catalogue"),
                                       "LX_QUIET_CRASH":"1","LX_ADVICE_PROFILE":"1"}
            codes = []
            for attempt in range(3):
                evidence = r.LOGS / f"{case}-{attempt+1}.log"
                output = root / f"output-{attempt+1}"
                code = r.launch([binary,snapshot,output],api.ROOT,evidence,env)
                codes.append(code)
                contents = evidence.read_text(encoding="utf-8",errors="replace")
                outcomes = [line for line in contents.splitlines() if line.startswith("MASK_PAINT")
                            or "fallback=" in line]
                r.append(f"- {case} attempt {attempt+1}. Exit {r.displayed(code)}. "
                         f"{' '.join(outcomes)} Log {evidence}.")
                if not code or (attempt > 0 and not (FAULT.search(contents) or code in (0xC0000005,0xC000001D))):
                    break
            if api.hash_file(original)!=before or api.hash_file(snapshot)!=before:
                raise RuntimeError("mask route RAW hash changed")
        save(case,{"codes":codes,"outcomes":outcomes})


def retry_cr3():
    name = "final-lx-pipe-build"
    if DONE.get(name, {}).get("exit", 1):
        return
    _,_,exe,cwd = next(item for item in artifacts(DONE[name]["log"]) if item[0] == "cr3_p807")
    run("final-cr3-with-task-local-build-tmp", [exe, "--nocapture"], cwd, retry_failure=True)

def normalized_tiff(path):
    # TIFF DateTime entries are ASCII. An embedded ICC profile has its own
    # six-component creation date in bytes 24..36 after the profile start.
    data = bytearray(path.read_bytes())
    endian = "little" if data[:2] == b"II" else "big"
    offset = int.from_bytes(data[4:8], endian)
    count = int.from_bytes(data[offset:offset+2], endian)
    for index in range(count):
        start = offset+2+index*12
        tag = int.from_bytes(data[start:start+2], endian)
        length = int.from_bytes(data[start+4:start+8], endian)
        at = int.from_bytes(data[start+8:start+12], endian)
        if tag == 306 and length == 20:
            data[at:at+length] = bytes(length)
        if tag == 34675 and length >= 128 and data[at+36:at+40] == b"acsp":
            data[at+24:at+36] = bytes(12)
    return hashlib.sha256(data).hexdigest()


def tiff_diagnosis(base, final):
    import struct
    import zlib

    def analyze(path):
        data = path.read_bytes()
        endian = "<" if data[:2] == b"II" else ">"
        get = lambda pattern, offset: struct.unpack_from(endian + pattern, data, offset)
        pointer, = get("I",4)
        fields = {}
        count, = get("H",pointer)
        lengths = {1:1,2:1,3:2,4:4,5:8,7:1,8:2,9:4,10:8,11:4,12:8,13:4}
        fmt = {3:"H",4:"I",13:"I"}
        for n in range(count):
            at = pointer+2+12*n
            tag,kind,size,offset = get("HHII",at)
            payload = size*lengths[kind]
            start = offset if payload>4 else at+8
            fields[tag] = (kind,size,start,payload)
        def tag_values(tag):
            kind,size,start,_ = fields[tag]
            return get(fmt[kind]*size,start)
        strips = [data[offset:offset+size] for offset,size in zip(tag_values(273),tag_values(279))]
        compressed = hashlib.sha256()
        pixels = hashlib.sha256()
        for strip in strips:
            compressed.update(strip)
            pixels.update(zlib.decompress(strip) if tag_values(259)[0] in (8,32946) else strip)
        metadata = {tag: (span[1], hashlib.sha256(data[span[2]:span[2]+span[3]]).hexdigest()[:12])
                    for tag,span in fields.items() if tag not in (273,279)}
        return data, metadata, compressed.hexdigest(), pixels.hexdigest()
    a,at,ac,ap = analyze(base)
    b,bt,bc,bp = analyze(final)
    tags = {tag:(at.get(tag),bt.get(tag)) for tag in sorted(at.keys() | bt.keys())
            if at.get(tag)!=bt.get(tag)}
    offsets = []
    for offset,(x,y) in enumerate(zip(a,b)):
        if x!=y:
            offsets.append((offset,x,y))
        if len(offsets)==20:
            break
    return {"bytes":[len(a),len(b)],"tag_payload_differences":tags,"first_original_byte_differences":offsets,
            "compressed_strip_sha256":[ac,bc],"uncompressed_strip_sha256":[ap,bp]}

def library_checks(speed=False):
    fixture = Path("D:/Dev-temp/luminexis/P8-45/set/a")
    files = sorted(p for p in fixture.iterdir() if p.is_file())
    if len(files) != 69:
        raise RuntimeError(f"Expected 69 read-only source photos in {fixture}, found {len(files)}")
    binaries = {}
    direct = ("lx_app","lx_library","slint","image","blake3")
    for version,root,target in (("base",r.BASE,r.BASE_TARGET),("final",api.ROOT,api.WORK)):
        binary = r.harness_build(root,target,version,"verify-library",api.HERE / "final_library.rs",
                                 direct,final=version=="final",package="lx-app",cargo_targets=(),
                                 required_features={"image":("tiff",)})
        if not binary:
            r.append(f"- Library procedure blocked by {version} harness build.")
            return
        binaries[version] = binary
    for case in (("library",) if speed else ("library","import-progress","export-progress","cancel-tiff")):
        results = {}
        key = f"{'speed' if speed else 'correctness'}-{case}"
        if not speed and case == "library":
            key += "-change-rollback"
        if case == "export-progress":
            key += "-same-destination"
        for pair in range(5 if speed else 1):
            checkpoint = f"{key}-{pair+1}"
            if checkpoint in DONE:
                continue
            with api.gate("bench"), tempfile.TemporaryDirectory(prefix="p845-library-", dir=api.WORK) as scratch:
                if speed:
                    from develop_matrix import wait_quiet
                    with (r.LOGS / f"{checkpoint}-idle.log").open("w", encoding="utf-8") as idle_log:
                        wait_quiet(api, idle_log)
                root = Path(scratch)
                originals = files if case in ("library","import-progress") else [api.PHOTOS["d850"]]
                before = {path:api.hash_file(path) for path in originals}
                source = fixture
                if case not in ("library","import-progress"):
                    source = root / originals[0].name
                    shutil.copyfile(originals[0],source)
                for version in (("base","final") if pair % 2 == 0 else ("final","base")):
                    env = api.environment() | {"LX_QUIET_CRASH":"1","LX_GPU":"off",
                        "LX_PIPELINE":"native-cpu"}
                    attempts = []
                    for attempt in range(3):
                        with tempfile.TemporaryDirectory(prefix=version+"-",dir=root) as tmp:
                            dest = Path(tmp)
                            env |= {"LX_DATA":str(dest / "data"),"LX_LIBRARY_STORE":str(dest / "catalogue")}
                            log = r.LOGS / f"{checkpoint}-{version}-{attempt+1}.log"
                            argument = ("8" if version == "final" else "2") if case == "library" else root/"publication"
                            code = r.launch([binaries[version],"library-speed" if speed else case,source,dest,argument],
                                            api.ROOT,log,env)
                            attempts.append(code)
                            out = log.read_text(encoding="utf-8",errors="replace")
                            lines = [line for line in out.splitlines()
                                     if line.startswith(("LIB_","PROGRESS_END"))]
                            tiffs = list((root/"publication").glob("*.tif")) if case=="export-progress" else []
                            normalized = [normalized_tiff(file) for file in tiffs]
                            if len(tiffs)==1 and not code:
                                shutil.copyfile(tiffs[0],root/f"{version}.tif")
                                tiffs[0].unlink()
                            r.append(f"- {checkpoint} {version}. Exit {r.displayed(code)}. "
                                     f"{' '.join(lines)} Normalized TIFF SHA-256 {normalized}. Log {log}.")
                            if not code or not (FAULT.search(out) or code in (0xC0000005,0xC000001D)):
                                break
                    results[version] = {"codes":attempts,"records":lines,"TIFF":normalized}
                if case=="export-progress" and all((root/f"{v}.tif").exists() for v in ("base","final")):
                    results["diagnosis"] = tiff_diagnosis(root/"base.tif",root/"final.tif")
                    r.append(f"- {checkpoint} strip check. {results['diagnosis']}.")
                if before != {path:api.hash_file(path) for path in originals}:
                    raise RuntimeError("Library source corpus SHA-256 changed")
                if source != fixture and api.hash_file(source) != next(iter(before.values())):
                    raise RuntimeError("Export RAW snapshot SHA-256 changed")
            if case in ("library","export-progress"):
                evidence = lambda result: [line for line in result["records"] if line.startswith("LIB_HASH")] + result["TIFF"]
                a,b = (evidence(results[version]) for version in ("base","final"))
                r.append(f"- {checkpoint} comparison. Match {bool(a and a==b)}. Base {a}. Final {b}.")
            save(checkpoint,results)
            print(checkpoint,results,flush=True)


def require_verdict():
    if "### A verdict" not in r.REPORT.read_text(encoding="utf-8-sig"):
        raise RuntimeError("Write the correctness verdict before performance work")

def prepare_speed():
    require_verdict()
    r.matrix_build()
    pulse = r.harness_build(api.ROOT,api.WORK,"final","p845_gpu_warm",api.HERE / "final_gpu_warm.rs",("lx_pipe",))
    if pulse is None:
        raise RuntimeError("GPU wake-up program build failed")

def app_speed():
    require_verdict()
    from develop_matrix import wait_quiet, warm_gpu
    apps = {}
    for label, root, target in (("base",r.BASE,r.BASE_TARGET),("final",api.ROOT,api.WORK)):
        result = run(f"{label}-app-release", ["cargo","build","--offline","--locked","--release",
                     "-p","lx-app","--bin","lx-app"], root / "luminexis",
                     {"CARGO_TARGET_DIR":str(target)}, "heavy")
        if result["exit"] == 0:
            apps[label] = target / "release/lx-app.exe"
    cases = {
        "bench-latency": {"open":r"first_frame .*? input_to_visible_ms=([\d.]+)"},
        "bench-interaction": {
            "exposure":r"(?m)^exposure-slider\t.*?p50[=/ ]+([\d.]+)",
            "mixer":r"(?m)^mixer-blue-lum-slider\t.*?p50[=/ ]+([\d.]+)",
        },
        "bench-zoom": {"zoom":r"first 100% ([\d.]+) ms"},
        "bench-loupe": {"loupe":r"first Z to offscreen presentation ([\d.]+) ms"},
        "bench-export": {"jpeg":r"export_ms=([\d.]+)"},
    }
    fixed = r.LOGS / "pinned/lx-app.exe"
    fixed.parent.mkdir(exist_ok=True)
    for camera in ("d750","d850"):
        for engine in ("cpu","gpu"):
            for case,patterns in cases.items():
                key = f"app-{camera}-{engine}-{case}"
                if key in DONE:
                    continue
                photo = PHOTOS[camera]
                before = api.hash_file(photo)
                readings = {label: [] for label in apps}
                with api.gate("bench"), tempfile.TemporaryDirectory(prefix="p845-app-",dir=api.WORK) as temp:
                    root = Path(temp)
                    snapshot = root / photo.name
                    shutil.copyfile(photo,snapshot)
                    log = r.LOGS / f"{key}-group.log"
                    with log.open("w",encoding="utf-8") as out:
                        wait_quiet(api,out)
                        for index in range(5):
                            order = list(apps)
                            if index % 2:
                                order.reverse()
                            # Keep identical pacing through both launches.
                            power = warm_gpu(api,root,out) if engine=="gpu" else nullcontext()
                            with power:
                                for label in order:
                                    shutil.copyfile(apps[label],fixed)
                                    env = api.environment() | {"LX_QUIET_CRASH":"1","LX_ADVICE_PROFILE":"1",
                                          "LX_BENCH_W":"1920","LX_BENCH_H":"1080","LX_BENCH_SCALE":"1"}
                                    if engine=="cpu":
                                        env |= {"LX_GPU":"off","LX_PIPELINE":"native-cpu"}
                                    else:
                                        # Offscreen workers use the CPU engine unless told otherwise.
                                        env |= {"LX_TEST_RENDER_ENGINE":"native-vulkan"}
                                    for attempt in range(3):
                                        with tempfile.TemporaryDirectory(prefix="process-",dir=root) as scratch:
                                            profile = Path(scratch)
                                            env |= {"LX_DATA":str(profile / "data"),"LX_LIBRARY_STORE":str(profile / "catalogue")}
                                            args = [fixed,"--"+case,snapshot]
                                            if case=="bench-export":
                                                args.append(profile/"export")
                                            evidence = r.LOGS / f"{key}-{label}-{index+1}-{attempt+1}.log"
                                            code = r.launch(args,api.ROOT,evidence,env)
                                            content = evidence.read_text(encoding="utf-8",errors="replace")
                                            numbers = {name:float(m[1]) for name, pattern in patterns.items()
                                                       if (m:=re.search(pattern,content))} if not code else {}
                                            details = next((line for line in content.splitlines() if line.startswith("detail visible=")), "")
                                            r.append(f"- {key}, fresh run {index+1}, {label}, attempt {attempt+1}. "
                                                     f"Exit {r.displayed(code)}. Milliseconds {numbers}. {details} Log {evidence}.")
                                            if not code or not (FAULT.search(content) or code in (0xC0000005,0xC000001D)):
                                                break
                                    readings[label].append(numbers)
                    if before != api.hash_file(photo) or before != api.hash_file(snapshot):
                        raise RuntimeError("App benchmark original photo SHA-256 changed")
                stats = {}
                for label,runs in readings.items():
                    stats[label] = {}
                    for name in patterns:
                        values = [item[name] for item in runs if name in item]
                        if len(values)==5:
                            stats[label][name] = [min(values),statistics.median(values),max(values)]
                r.append(f"- {key} summary. Five-run min/median/max ms {stats}.")
                save(key,stats)
                print(key,stats,flush=True)

if __name__ == "__main__":
    for step in sys.argv[1:]:
        if step == "ports":
            ports()
        elif step == "storage-loss":
            storage_and_loss()
        elif step == "prepare-speed":
            prepare_speed()
        elif step == "app-speed":
            app_speed()
        elif step == "demosaic":
            require_verdict()
            r.isolated_demosaic(final=True)
        elif step == "colorout-oracle":
            colorout_with_oracle()
        elif step == "repair-cr3":
            retry_cr3()
        elif step in ("library", "library-speed"):
            if step == "library-speed":
                require_verdict()
            library_checks(speed=step == "library-speed")
        elif step in ("pictures", "pictures-core", "pictures-edge"):
            picture_matrix(core_only=step == "pictures-core", edge_only=step == "pictures-edge")
            if step == "pictures-edge":
                mask_app_checks()
                library_checks()
        elif step == "lx-app":
            workspace_suite(step, ("native","native-vulkan"))
        else:
            workspace_suite(step)
