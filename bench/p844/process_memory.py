"""Symmetric Windows process and WDDM memory counters for P8-44."""
import ctypes as c
from ctypes import wintypes as w
import time


class ProcessCounters(c.Structure):
    _fields_ = [("cb", w.DWORD), ("faults", w.DWORD)] + [
        (name, c.c_size_t)
        for name in ("peak_working_set", "working_set", "peak_paged_pool", "paged_pool",
                     "peak_nonpaged_pool", "nonpaged_pool", "pagefile", "peak_private_commit")
    ]


class Value(c.Structure):
    _fields_ = [("status", w.DWORD), ("value", c.c_longlong)]


class Item(c.Structure):
    _fields_ = [("name", w.LPWSTR), ("reading", Value)]


def process_peaks(process, monitor_gpu):
    """Return host lifetime peaks and GPU bytes on the common 50 ms schedule."""
    handle = c.c_void_p(int(process._handle))
    memory = ProcessCounters()
    memory.cb = c.sizeof(memory)
    peaks = {"peak_private_commit": 0, "peak_working_set": 0}
    pdh = c.windll.pdh if monitor_gpu else None
    query = c.c_void_p()
    counters = {}
    try:
        if pdh is not None:
            if pdh.PdhOpenQueryW(None, 0, c.byref(query)):
                raise OSError("PdhOpenQueryW failed")
            for label, english in (("dedicated", "Dedicated Usage"), ("shared", "Shared Usage")):
                counter = c.c_void_p()
                path = f"\\GPU Process Memory(*)\\{english}"
                if pdh.PdhAddEnglishCounterW(query, path, 0, c.byref(counter)):
                    raise OSError(f"GPU Process Memory counter unavailable: {english}")
                counters[label] = counter
        gpu_seen = set()
        deadline = time.monotonic() + 590
        while True:
            done = process.poll() is not None
            if c.windll.psapi.GetProcessMemoryInfo(handle, c.byref(memory), memory.cb):
                for label in ("peak_private_commit", "peak_working_set"):
                    peaks[label] = max(peaks[label], getattr(memory, label))
            if pdh is not None and pdh.PdhCollectQueryData(query) == 0:
                for label, counter in counters.items():
                    size, count = w.DWORD(), w.DWORD()
                    status = pdh.PdhGetFormattedCounterArrayW(
                        counter, 0x0400, c.byref(size), c.byref(count), None
                    )
                    if status & 0xffffffff != 0x800007d2 or not size.value:  # PDH_MORE_DATA
                        continue
                    buffer = c.create_string_buffer(size.value)
                    if pdh.PdhGetFormattedCounterArrayW(
                        counter, 0x0400, c.byref(size), c.byref(count), buffer
                    ):
                        continue
                    items = c.cast(buffer, c.POINTER(Item))
                    matching = [
                        item.reading.value for item in items[:count.value]
                        if item.name.startswith(f"pid_{process.pid}_") and item.reading.status <= 1
                    ]
                    if matching:
                        gpu_seen.add(label)
                        peaks[label] = max(peaks.get(label, 0), sum(matching))
            if done:
                break
            if time.monotonic() >= deadline:
                raise TimeoutError("memory job exceeded 590 seconds")
            time.sleep(0.05)
        if not peaks["peak_private_commit"] or not peaks["peak_working_set"]:
            raise OSError("Windows process peak counters unavailable")
        if monitor_gpu and gpu_seen != counters.keys():
            raise OSError("missing per-process WDDM dedicated/shared samples")
        return peaks
    finally:
        if query:
            pdh.PdhCloseQuery(query)

