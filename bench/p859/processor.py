"""Windows clock evidence for the P8-59 paired benchmarks."""

from concurrent.futures import ThreadPoolExecutor
import ctypes
from ctypes import wintypes
from pathlib import Path
import statistics
import threading
import time
import zlib


COUNTER = r"\Processor Information(_Total)\% Processor Performance"
MIN_MEDIAN_PERFORMANCE = 145.0
MIN_INTERVAL_PERFORMANCE = 130.0
REFERENCE_INPUT = bytes(range(256)) * 16_384


class CounterValue(ctypes.Structure):
    _fields_ = [("status", wintypes.DWORD), ("value", ctypes.c_double)]


class ProcessorPerformance:
    def __enter__(self):
        self.pdh = ctypes.WinDLL("pdh")
        self.query = wintypes.HANDLE()
        self.counter = wintypes.HANDLE()
        self.check(self.pdh.PdhOpenQueryW(None, ctypes.c_size_t(0), ctypes.byref(self.query)))
        self.samples = []
        self.invalid_intervals = 0
        self.stop = threading.Event()
        self.error = None
        try:
            self.check(self.pdh.PdhAddEnglishCounterW(
                self.query, ctypes.c_wchar_p(COUNTER), ctypes.c_size_t(0),
                ctypes.byref(self.counter)))
            self.check(self.pdh.PdhCollectQueryData(self.query))
            self.worker = threading.Thread(target=self.poll, daemon=True)
            self.worker.start()
        except BaseException:
            self.pdh.PdhCloseQuery(self.query)
            raise
        return self

    @staticmethod
    def check(status):
        if status:
            raise RuntimeError(f"PDH {COUNTER} error 0x{status & 0xffffffff:08X}")

    def poll(self):
        try:
            while not self.stop.wait(0.25):
                value = CounterValue()
                self.check(self.pdh.PdhCollectQueryData(self.query))
                status = self.pdh.PdhGetFormattedCounterValue(
                    self.counter, 0x8200, None, ctypes.byref(value))  # DOUBLE | NOCAP100
                if status & 0xffffffff in (0x800007D5, 0x800007D6):
                    self.invalid_intervals += 1
                    continue
                self.check(status)
                if value.status not in (0, 1):
                    self.check(value.status)
                self.samples.append(value.value)
        except RuntimeError as error:
            self.error = error

    def __exit__(self, *_):
        self.stop.set()
        self.worker.join()
        self.pdh.PdhCloseQuery(self.query)


class ReducedSpeed(RuntimeError):
    pass


def record(log, label, clock, median_floor):
    if clock.error:
        raise clock.error
    if not clock.samples:
        raise ReducedSpeed(f"no {COUNTER} samples for {label}")
    log.write(f"{label} {COUNTER}: " + ",".join(f"{s:.1f}" for s in clock.samples)
              + f" (invalid intervals: {clock.invalid_intervals})\n")
    log.flush()
    if clock.invalid_intervals:
        raise ReducedSpeed(f"{label}: incomplete processor counter coverage")
    if (statistics.median(clock.samples) < median_floor
            or min(clock.samples) < MIN_INTERVAL_PERFORMANCE):
        raise ReducedSpeed(f"{label}: processor performance below normal")


def paired(log, label, call, median_floor=MIN_MEDIAN_PERFORMANCE):
    with ProcessorPerformance() as clock:
        started = time.monotonic()
        try:
            result = call()
        finally:
            time.sleep(max(0.26, 0.76 - (time.monotonic() - started)))
    record(log, label, clock, median_floor)
    return result


def reference(log, directory):
    def fixed_workload(executor):
        started = time.perf_counter()
        sizes = list(executor.map(lambda _: len(zlib.compress(REFERENCE_INPUT, 6)), range(1536)))
        if len(set(sizes)) != 1:
            raise RuntimeError("fixed reference workload produced inconsistent sizes")
        return time.perf_counter() - started

    baseline = Path(directory) / "stage2-speed-reference-32.txt"
    with ThreadPoolExecutor(max_workers=32) as executor:
        durations = [paired(log, "Fixed reference", lambda: fixed_workload(executor), median_floor=140.0)
                     for _ in range(3 if not baseline.exists() else 1)]
    elapsed = statistics.median(durations)
    ceiling = float(baseline.read_text()) if baseline.exists() else elapsed * 1.25
    log.write(f"Fixed reference elapsed {elapsed:.4f} s, ceiling {ceiling:.4f} s\n")
    log.flush()
    if elapsed > ceiling:
        raise ReducedSpeed("fixed reference workload exceeded its normal-speed ceiling")
    if not baseline.exists():
        baseline.write_text(f"{ceiling:.9f}\n")
