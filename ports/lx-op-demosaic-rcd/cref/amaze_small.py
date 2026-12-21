"""Probe the shipped AMaZE worker with controlled backing around the CFA ROI."""
import ctypes as c
import hashlib
import os

import bayer_preview as oracle


def main():
    dll = oracle.INSTALL / "libdarktable.dll"
    assert hashlib.sha256(dll.read_bytes()).hexdigest() == (
        "ca14aa1fb650c9123f463485d9f0f7a482bab2e81efe39a68dcf13c2861ea456")
    oracle.WORK = oracle.ROOT / "target" / "amaze-small"
    oracle.WORK.mkdir(parents=True, exist_ok=True)
    with os.add_dll_directory(str(oracle.INSTALL)), os.add_dll_directory(str(oracle.BIN)):
        dt = c.CDLL(str(dll))
        omp = c.CDLL("libgomp-1.dll")
        wrapper = oracle.build_demosaic_wrapper()
    run = wrapper.bayer_amaze_dual
    run.argtypes = [c.POINTER(c.c_float)] * 2 + [
        c.c_int, c.c_int, c.c_uint32, c.c_float, c.c_float, c.c_int, c.c_int]
    run.restype = None

    sizes = [(w, h) for w in range(16, 33) for h in range(16, 33)]
    sizes += [(w, h) for n in range(16, 33) for w, h in ((n, 151), (151, n))]
    hashes = []
    sensitive = head_sensitive = tail_sensitive = differing_workers = lanes = 0
    for w, h in sizes:
        count = w * h
        # At size 16 the lower or right reflection can use coordinate -1.
        # Keep the passed pointer 64-byte aligned and back both ends of the ROI.
        head = ((w + 16) // 16) * 16
        tail = max(0, 32 * w + max(w, 33) - count)
        backing = oracle.aligned_floats(head + count + tail)
        src = c.cast(c.byref(backing, head * 4), c.POINTER(c.c_float))
        backing[head:head + count] = [((17 * x + 31 * y + 7 * x * y) % 173 - 42) / 128
                                      for y in range(h) for x in range(w)]
        for filters in oracle.PHASES:
            results = []
            for workers, before, after in (
                    (1, 0.0, 0.0), (1, 0.0, 0.75), (1, 0.75, 0.0),
                    (1, -0.25, -0.25), (1, 0.0, 0.0), (8, 0.0, 0.0)):
                omp.omp_set_num_threads(workers)
                backing[:head] = [before] * head
                backing[head + count:] = [after] * tail
                out = oracle.aligned_floats(count * 4)
                run(out, src, w, h, filters, 1.0, 0.0, 0, 0)
                results.append(bytes(out))
            zero, changed_tail, changed_head, changed_both, repeat, eight = results
            assert zero == repeat, (w, h, filters)
            sensitive += zero != changed_tail or zero != changed_head or zero != changed_both
            head_sensitive += zero != changed_head
            tail_sensitive += zero != changed_tail
            differing_workers += zero != eight
            lanes += count * 4
            hashes.append(oracle.digest(zero))
    (oracle.WORK / "zero-tail-digests.txt").write_text("\n".join(hashes) + "\n")
    print(f"{len(hashes)} dimension/phase pairs, {lanes} RGBX lanes")
    print(f"{sensitive} pairs depend on backing outside the CFA ROI at one worker "
          f"({head_sensitive} before the ROI, {tail_sensitive} after it)")
    print(f"{differing_workers} zero-backed pairs differ at eight workers")


if __name__ == "__main__":
    main()
