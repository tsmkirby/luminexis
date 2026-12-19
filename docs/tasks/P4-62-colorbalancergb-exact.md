# P4-62: colorbalancergb to parity: ONE module, run as steps (see `P4-62-steps.md`)

**Owner rule:** every already-ported module reaches parity before anything new. colorbalancergb is first.

Today `ports/lx-op-colorbalancergb` **fails its own gate** (max residual about 5e-4). Its GPU twin was gated against
this inexact CPU port, not against darktable.

**Read:** `docs/ports/colorbalancergb.md` (Sol's P4-52 dossier, which lists the departures: forced FMA, the serial UCS
reduction, and others), `docs/tasks/P4-60-result.md` and the Luna patch `docs/tasks/patches/P4-60-luna-regressed.patch`
(already applied in the tree; keep or revert each hunk on evidence), and `docs/PORTING.md` ("The shipped object is the
oracle", the hardware-defined instructions).

**Steps:**
1. **Capture.** A `p462` bin in `tools/module_oracle`:
   - one process per case;
   - struct size/offset assertions against darktable's real alignment;
   - the plan cases in `docs/ports/colorbalancergb-fixtures.json`, plus the existing 18 pairs;
   - original RAW hashes before and after.
2. **Exact port.** Fix every departure, using the shipped-object method (link or rebuild the shipped translation unit,
   tap the stages, transcribe the evidenced lowering).
   - **Gates:** gate 1 (commit) and gate 2 (pixels) at **tolerance 0**, both thread modes, with `lx-par` banding on
     global coordinates.
3. **GPU twin re-gate.** Re-gate the `lx-pipe` colorbalancergb twin against the *new exact* CPU port, at the approved
   twin tolerance. Report the timing against darktable's OpenCL (18 ms).

**Rules:**
- No git.
- `cargo --offline`.
- Headless only.
- Never loosen a test.
- Edit only `tools/module_oracle/`, `ports/lx-op-colorbalancergb/`, the colorbalancergb twin in `lx-pipe` and the
  result file.
- **Do not touch** `crates/lx-grade` or rgbcurve (each is its own later item).

**Report** in `docs/tasks/P4-62-result.md`, written first and updated as you go.
