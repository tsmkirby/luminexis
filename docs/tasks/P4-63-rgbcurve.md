# P4-63: rgbcurve to parity (routing v3)

**Read:** `docs/ports/rgbcurve.md` (Sol's P4-52 dossier, which lists the departures), `docs/PORTING.md` and the
colorbalancergb precedent `docs/tasks/P4-62-result.md` (capture `p462`, bit-pattern-first gates, the `cref/` trace
tooling).

The uncommitted Luna P4-60 edits were moved to `docs/tasks/patches/rgbcurve-luna-P4-60-uncommitted.patch` (unverified).

| Phase | Worker | Content | Acceptance |
|---|---|---|---|
| A | Luna (high), one job | `p463` capture bin (one process per case, struct size/offset asserts, the plan in `docs/ports/rgbcurve-fixtures.json`, original hashes); Gate 1 (committed piece/LUTs) and Gate 2 (pixels) at tolerance 0 with a bit-pattern-first comparator; residual tables. No port fixes. | fixtures written, gates compile and report |
| B | Sol (medium) until 12-22, then Grok; one job | investigation to parity, as in P4-62b: shipped-TU rebuild proven identical, validated trace, transcribe the evidenced lowering, iterate until both gates pass in both thread modes | gates pass |
| C | Luna (high), one job | thread-invariance test, GPU twin re-gate against the exact port, timing | twin within its gate; timing table |

Each phase appends to `docs/tasks/P4-63-result.md`. Rules: no git; `cargo --offline`; never loosen a test; Python at
`C:/msys64/ucrt64/bin/python.exe`.
