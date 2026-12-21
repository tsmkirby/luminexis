"""Verify the complete oracle record stream and source hashes at one and eight workers."""

from collections import Counter
from hashlib import sha256
from itertools import zip_longest
import json

from run import WORK

STATE = {b"P", b"K", b"S", b"Q", b"E", b"R", b"O", b"I", b"M", b"F", b"H", b"A"}
METADATA = {b"C", b"D", b"G", b"X", b"Y"}


def capture(workers):
    digest = sha256()
    counts = Counter()
    metadata = []
    actual_workers = None
    with (WORK / f"matrix-{workers}.tsv").open("rb") as stream:
        for line in stream:
            record, delimiter, value = line.partition(b"\t")
            if not delimiter:
                continue
            if record == b"W":
                actual_workers = int(value)
            if record in STATE:
                digest.update(line)
                counts[record.decode()] += 1
            if record in METADATA:
                metadata.append(line)
    assert actual_workers == workers
    return (digest.hexdigest(), counts), metadata


def main():
    (state1, metadata1), (state8, metadata8) = [capture(workers) for workers in [1, 8]]
    assert state1 == state8, (state1, state8)
    manifests = [json.loads((WORK / f"matrix-{workers}-{phase}.json").read_text(encoding="utf-8"))
                 for workers in [1, 8] for phase in ["before", "after"]]
    assert all(manifest == manifests[0] for manifest in manifests)
    digest, counts = state1
    assert counts["S"] == len(manifests[0])
    print(f"1 and 8 workers: {dict(counts)}; state SHA-256 {digest}", flush=True)
    print(f"Verified {len(manifests[0])} unchanged photo hashes across both captures.")
    differences = Counter(left.split(b"\t")[0].decode() if left else "missing"
                          for left, right in zip_longest(metadata1, metadata8) if left != right)
    if differences:
        raise SystemExit(f"Upstream metadata records with bit differences: {dict(differences)}")


if __name__ == "__main__":
    main()
