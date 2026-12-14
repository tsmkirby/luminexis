# P1-02 — Decode-support matrix over the corpus (Sonnet)

Read `CLAUDE.md`, `docs/CORPUS.md`, `docs/phase0/S1-result.md` (rawler usage) and `docs/phase0/S3-result.md` (oracle).
Work only in `tools/decode_matrix/`, a standalone crate and scripts, not part of the `luminexis/` workspace that another
agent is creating.

For every file in `C:\Dev\LUMINEXIS_data\corpus\nikon\` plus the two Phase 0 fixtures, record:
- **rawler 0.8.0 (pinned):** decodes? (yes/no, and the error); dimensions; CFA pattern; bit depth; black and white
  levels; as-shot WB coefficients; the camera colour matrix present?; crop and active area; orientation; decode time.
- **darktable 5.6.2** (the installed darktable-cli via `spikes/s3_oracle/oracle.py`, CPU): renders? render time;
  output dimensions.
- **Agreement:** decoded dimensions and crop, and WB coefficients rawler vs darktable (read darktable's from the XMP
  it writes in the isolated config, or from its stock-render history via darktable-cli; document the method). Also
  record the exposure-bias EXIF darktable uses (S1 found +0.5 EV on the Canon that rawler reported as 0): which tag it
  is, and whether rawler or the EXIF crate can read it.
- **Special attention:** Nikon Z8 and Z9 "8bit compressed" (high-efficiency) NEFs. Does either decoder support them?
  If not, what would it take (codec name, licence, existing open implementations)?

Deliver `docs/phase0/../tasks/P1-02-result.md`: the matrix table, failures with their causes, and recommendations for
the decoder strategy (rawler primary? bridge fallback? LibRaw?).

Rules:
- the corpus is read-only: copy files to a temp dir before any tool that might write sidecars, and hash before and
  after;
- never open windows;
- no git commands;
- report real results.
