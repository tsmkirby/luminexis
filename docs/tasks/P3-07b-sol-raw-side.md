# P3-07b — Sol: GreyCard RAW-side pipeline evaluation

Read `docs/tasks/P3-07-greycard-sourcing.md` first. Its context, criteria, categories and rules apply.

**Scope.** The GreyCard stages from the sensor up to the working space:
- decode (rawler fork usage, `core/src/decode`, `raw.rs`, `dng.rs`, `opcodes.rs`, `gain_table.rs`);
- Prepare (levels, crop, DNG opcodes, hot pixels, noise estimate, WB gains, highlight reconstruction);
- CA correction;
- demosaic (RCD, AMaZE, VNG4, dual, X-Trans Markesteijn);
- profiled denoise (darktable denoiseprofile/eaw/nlmeans) and the learned denoiser;
- learned HighlightFill (`hl-1.bin`);
- IntoWorking (camera matrix → linear Rec.2020, DCP).

Find the code from `crates/greycard-engine/src/stages.rs`, `crates/greycard-core/src`, `crates/greycard-gpu/src` and the
headers.

**For each piece:**
1. **Locate the GreyCard implementation and its source of origin.** For darktable ports, compare against
   `spikes/s4_dt_build/src/src/iop/<module>.c` (and `common/`), 5.6.2, read-only, and list the concrete algorithmic or
   numeric departures with file:line on both sides. For RawTherapee ports, note what darktable uses instead: darktable's
   demosaic is in `src/iop/demosaic.c` and `demosaicing/`, and it also ships RCD/AMaZE/VNG4/Markesteijn ports. If
   darktable's version of the same algorithm differs, say how.
2. **Rate** each criterion from P3-07 (fidelity, quality, engineering, licence, strategy) as high/med/low with one line
   of evidence each.
3. **Recommend** PORT-DT / BORROW-GC / REFERENCE-GC / BUILD, giving: the reason, the lift-out cost (person-days, an
   estimate), and the validation needed (which oracle test, at which tap).

**Also answer:**
- **Decode.** Should LUMINEXIS move from darktable's rawspeed/LibRaw to rawler as GreyCard does? Consider coverage risk,
  LGPL-2.1, the personal fork and the Z8/Z9 HE NEFs (see `docs/tasks/P1-02-result.md` if present).
- **The dividing line.** Where should the "darktable parity" zone end and "our own" begin on the RAW side?

**Output.** `docs/tasks/P3-07b-result.md`:
- a summary table first: piece | GreyCard file | origin | departures | recommendation | cost;
- then the evidence.

Keep it under about 400 lines.
