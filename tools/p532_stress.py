"""Run all four suites with CPU and offscreen GPU load and check source hashes.

Run from the checkout root with the UCRT64 Python. Cargo, cached dependencies,
the staged oracles, corpus, and nvidia-smi are required.
"""
import argparse
from concurrent.futures import ThreadPoolExecutor
import ctypes
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[1]
PACKAGES = ("lx-app", "lx-library", "lx-pipe", "lx-semantic")
NO_WINDOW = subprocess.CREATE_NO_WINDOW
ENV = os.environ | {
    "CARGO_BUILD_JOBS": "4",
    "CARGO_PROFILE_DEV_DEBUG": "0",
    "CARGO_PROFILE_TEST_DEBUG": "0",
    "CARGO_INCREMENTAL": "0",
    "LX_THREADS": "8",
    "OMP_NUM_THREADS": "8",
    "OMP_DYNAMIC": "FALSE",
}
CARGO = ["cargo", "test", "--offline", "--manifest-path", "luminexis/Cargo.toml"]
PACKAGES_ARGS = [arg for package in PACKAGES for arg in ("-p", package)]


def cpu_load():
    def burn():
        while True:
            hashlib.pbkdf2_hmac("sha256", b"test load", b"CPU", 120_000)

    workers = max(2, (os.cpu_count() or 4) // 2)
    with ThreadPoolExecutor(max_workers=workers) as pool:
        list(pool.map(lambda _: burn(), range(workers)))


def system_times():
    times = [ctypes.c_ulonglong() for _ in range(3)]
    if not ctypes.windll.kernel32.GetSystemTimes(*(ctypes.byref(t) for t in times)):
        raise OSError("GetSystemTimes failed")
    return tuple(t.value for t in times)


def machine_load():
    previous = system_times()
    gpu = subprocess.check_output(
        ["nvidia-smi", "--query-gpu=utilization.gpu", "--format=csv,noheader,nounits"],
        creationflags=NO_WINDOW, text=True, timeout=15,
    )
    time.sleep(0.3)
    idle, kernel, user = (new - old for new, old in zip(system_times(), previous))
    cpu_busy = 100 * (1 - idle / max(1, kernel + user))
    return cpu_busy, max(float(row) for row in gpu.splitlines())


def source_paths():
    roots = [
        ROOT / "bench/work/corpus",
        ROOT / "bench/work/fullcorpus",
        Path("C:/Dev/LUMINEXIS_data/corpus"),
    ]
    paths = [path for root in roots for folder, _, files in os.walk(root)
             for name in files if (path := Path(folder) / name).is_file()]
    for name in ("dtbridge.dll", "libdarktable.dll"):
        paths.append(ROOT / "luminexis/runtime/darktable/bin" / name)
    for name in ("dll_dump_stream.exe", "libraw_dll_dump_stream.exe"):
        paths.append(ROOT / "ports/lx-rawspeed/target/p532" / name)
    return sorted(set(paths))


def snapshot(destination):
    paths = source_paths()
    assert len(paths) >= 100, f"Corpus inventory incomplete ({len(paths)} paths)"
    hashes = {}
    for path in paths:
        with path.open("rb") as stream:
            hashes[str(path)] = hashlib.file_digest(stream, "sha256").hexdigest()
    destination.write_text(json.dumps(hashes, indent=2), encoding="utf-8")
    return hashes


def stop_process(process):
    if process and process.poll() is None:
        process.kill()
        process.wait(timeout=15)


def run_logged(arguments, log, env, tick=lambda: None):
    with log.open("wb") as output:
        process = subprocess.Popen(arguments, cwd=ROOT, stdout=output,
                                   stderr=subprocess.STDOUT, env=env, creationflags=NO_WINDOW)
        last_progress = time.monotonic()
        size = 0
        try:
            while process.poll() is None:
                actual = log.stat().st_size
                if actual != size:
                    last_progress = time.monotonic()
                    size = actual
                if time.monotonic() - last_progress > 600:
                    raise TimeoutError(f"10 minutes without output from {arguments}; see {log}")
                tick()
                time.sleep(0.2)
        finally:
            if process.poll() is None:
                subprocess.run(["taskkill", "/PID", str(process.pid), "/T", "/F"],
                               creationflags=NO_WINDOW, timeout=30, check=True)
                process.wait(timeout=15)
        return process.returncode


class Load:
    def __init__(self, work, gpu_worker):
        self.control = work / "load-control"
        self.control.mkdir()
        self.gpu_worker = gpu_worker
        self.pause_gpu = work / "pause-gpu"
        self.cpu = None
        self.gpu = None
        self.gpu_log = (work / "gpu-load.log").open("ab")
        self.load_log = (work / "load.log").open("w", encoding="utf-8", buffering=1)
        self.next_sample = 0
        self.idle_samples = 0

    def tick(self):
        requests = sorted(self.control.glob("*.request"))
        if requests:
            stop_process(self.cpu)
            self.cpu = None
            self.pause_gpu.touch()
            # Drain the final GPU submission before acknowledging quiet.
            if self.gpu is not None and self.gpu.poll() is None:
                return
        if self.gpu is not None and self.gpu.poll() is not None:
            if self.gpu.returncode or not self.pause_gpu.exists():
                raise RuntimeError("GPU load worker exited unexpectedly; see gpu-load.log")
            self.gpu = None
        if not requests:
            self.idle_samples = 0
            if self.cpu is None:
                self.cpu = subprocess.Popen([sys.executable, __file__, "--cpu-load"],
                                            creationflags=NO_WINDOW)
            if self.gpu is None:
                self.pause_gpu.unlink(missing_ok=True)
                self.gpu = subprocess.Popen(
                    [str(self.gpu_worker), str(self.pause_gpu)],
                    env=ENV, creationflags=NO_WINDOW, stdout=self.gpu_log, stderr=subprocess.STDOUT,
                )
        now = time.monotonic()
        if now < self.next_sample:
            return
        self.next_sample = now + (1 if requests else 10)
        cpu, gpu = machine_load()
        if requests:
            ready = requests[0].with_suffix(".ready")
            if ready.exists():
                print(f"timed window {ready.stem}: CPU {cpu:.0f}%, GPU {gpu:.0f}%", file=self.load_log)
                return
            self.idle_samples = self.idle_samples + 1 if cpu < 70 and gpu < 55 else 0
            print(f"waiting for timing {ready.stem}: CPU {cpu:.0f}%, GPU {gpu:.0f}%",
                  file=self.load_log)
            if self.idle_samples >= 3 and requests[0].exists():
                ready.touch()
                self.idle_samples = 0
        else:
            print(f"stress: CPU {cpu:.0f}%, GPU {gpu:.0f}%", file=self.load_log)

    def close(self):
        stop_process(self.cpu)
        if self.gpu and self.gpu.poll() is None:
            self.pause_gpu.touch()
            try:
                self.gpu.wait(timeout=60)
            except subprocess.TimeoutExpired:
                stop_process(self.gpu)
        self.load_log.close()
        self.gpu_log.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--runs", type=int, default=5)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    output = args.output.resolve()
    output.relative_to(ROOT / "target")
    output.mkdir(parents=True, exist_ok=False)
    build = CARGO + PACKAGES_ARGS + ["--no-run", "--message-format=json"]
    print("Building the four test suites", flush=True)
    gpu_build = ["cargo", "build", "--offline", "--manifest-path", "luminexis/Cargo.toml",
                 "-p", "lx-pipe", "--example", "p532_load", "--message-format=json"]
    log = output / "gpu-build.jsonl"
    if run_logged(gpu_build, log, ENV):
        raise SystemExit(f"GPU workload build failed; see {log}")
    artifacts = []
    for line in log.read_text(encoding="utf-8", errors="replace").splitlines():
        if line.startswith("{"):
            item = json.loads(line)
            if item.get("reason") == "compiler-artifact" and item.get("executable"):
                if item["target"]["name"] == "p532_load":
                    artifacts.append(Path(item["executable"]))
    (gpu_worker,) = set(artifacts)
    log = output / "build.jsonl"
    if run_logged(build, log, ENV):
        raise SystemExit(f"Build failed; see {log}")
    command = CARGO + PACKAGES_ARGS + ["--no-fail-fast", "--", "--test-threads=4", "--nocapture"]
    streak = 0
    for attempt in range(1, args.runs + 1):
        print(f"Loaded suite run {attempt}/{args.runs}", flush=True)
        work = output / f"run-{attempt}"
        work.mkdir()
        before = snapshot(work / "before.json")
        load = Load(work, gpu_worker)
        log = work / "cargo.log"
        try:
            status = run_logged(command, log, ENV | {"LX_TEST_LOAD_CONTROL": str(load.control)}, load.tick)
        finally:
            load.close()
            after = snapshot(work / "after.json")
            changed = [path for path in before.keys() | after.keys() if before.get(path) != after.get(path)]
            assert not changed, f"Changed source paths: {changed}"
        report = log.read_text(encoding="utf-8", errors="replace")
        targets = re.split(r"^\s*(?:Running|Doc-tests) ", report, flags=re.M)
        counts = [0, 0, 0]
        for target in targets[1:]:
            results = re.findall(r"^test result: \w+\. (\d+) passed; (\d+) failed; (\d+) ignored;", target, re.M)
            if results:
                counts = [count + int(value) for count, value in zip(counts, results[-1])]
        gpu_log = (work / "gpu-load.log").read_text(encoding="utf-8", errors="replace")
        dispatches = sum(map(int, re.findall(r"^(\d+) completed synthetic GPU dispatches before pause", gpu_log, re.M)))
        print(f"Run {attempt}: cargo exit {status}, {counts} passed/failed/ignored, "
              f"{len(before)} matching hashes, {dispatches} GPU dispatches", flush=True)
        if status or not dispatches:
            return 1
        streak += 1
    return int(streak != args.runs)


if __name__ == "__main__":
    if sys.argv[1:] == ["--cpu-load"]:
        cpu_load()
    else:
        raise SystemExit(main())

