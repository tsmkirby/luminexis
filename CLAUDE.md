# LUMINEXIS — project instructions

LUMINEXIS is a GPL-licensed, non-destructive RAW editor. It extends ChromaScope's colour intelligence into a full
editing suite. The governing spec is `LUMINEXIS_README.md` (rev 0.1). Owner decisions (2026-12-13):
- GPL release with source;
- Windows first;
- Phase 0 explores every foundation option, including Rust and a hybrid "oracle-driven port".

## Hard rules
- **ChromaScope (`C:\Dev\ChromaScope`) is read-only from this project.**
  - Never edit its source, data, settings, packaging or history.
  - Importing it as a library from LUMINEXIS-owned code, or running it, is fine.
- **Original photos are immutable:** hash them before and after; never overwrite or write sidecars beside them by
  default.
- **Never weaken numerical tolerances or delete failing tests.** Reference implementations are the oracles: darktable
  (darktable-cli renders) and ChromaScope (Python).
- **Data and licences:** no Adobe algorithms, assets or profiles. Track the licence of every reused file in
  `docs/THIRD_PARTY.md`. Never ship ChromaScope's FiveK-derived "Retoucher" looks, which are research-only.
- **No destructive git, no push, no paid services** without owner approval.
- **Never open GUI windows on the owner's desktop during automated work:** run offscreen or headless.

## Porting method
Source-first, in three gates: **read** (a source dossier with file:line references) → **port faithfully** (oracle parity) → **optimise for Rust** (parity stays green). See `docs/PORTING.md`. The C source is the specification, not docs or READMEs.

Before writing or optimising any module, read `docs/PERFORMANCE.md`, follow its rules, and put its checklist, filled in, in
the result file.

## Working docs
- `docs/phase0/PLAN.md`: options, spikes and the decision gate.
- `docs/phase0/*.md`: research and spike reports.
- `docs/adr/`: decision records.
