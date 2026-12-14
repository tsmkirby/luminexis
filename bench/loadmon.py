"""Sample machine load and foreign CPU-heavy processes during a measurement run.

  python bench/loadmon.py <log.jsonl> [seconds]

Writes one JSON line every 2 s: total CPU %, and the CPU seconds of any
cargo/rustc/link/darktable/lx-/python process, so a concurrent build from
another agent is visible in the record next to the timings. Stops on
<log>.stop or after `seconds`.

The sampler is cheap: the CPU figure comes from the CIM performance class, which
returns immediately, rather than blocking on a perf counter sample.
"""
import json, pathlib, subprocess, sys, time

PS = (
    "# cpu"
    "\n$c = (Get-CimInstance Win32_PerfFormattedData_PerfOS_Processor |"
    "\n  Where-Object { $_.Name -eq '_Total' }).PercentProcessorTime"
    "\n'CPU=' + $c"
    "\nGet-Process | Where-Object { $_.Name -match 'cargo|rustc|link|darktable|colorequal|lx-|python|ninja|cmake|gcc|cc1' } |"
    "\n  ForEach-Object { $_.Name + ':' + $_.Id + ':' + [math]::Round($_.CPU, 1) }"
)


def main():
    log = pathlib.Path(sys.argv[1])
    seconds = float(sys.argv[2]) if len(sys.argv) > 2 else 3600.0
    every = float(sys.argv[3]) if len(sys.argv) > 3 else 2.0
    log.parent.mkdir(parents=True, exist_ok=True)
    stop = log.with_suffix(".stop")
    if stop.exists():
        stop.unlink()
    end = time.time() + seconds
    with open(log, "a", encoding="utf-8") as fh:
        while time.time() < end and not stop.exists():
            out = subprocess.run(["powershell", "-NoProfile", "-Command", PS],
                                 capture_output=True, text=True, errors="replace").stdout
            lines = [l.strip() for l in out.splitlines() if l.strip()]
            pct, procs = None, []
            for line in lines:
                if line.startswith("CPU="):
                    try:
                        pct = int(line[4:])
                    except ValueError:
                        pct = None
                else:
                    procs.append(line)
            fh.write(json.dumps({"t": round(time.time(), 2), "cpu_pct": pct,
                                 "procs": " ".join(procs)}) + "\n")
            fh.flush()
            time.sleep(every)


if __name__ == "__main__":
    main()
