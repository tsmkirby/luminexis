# P3-07 — GreyCard pipeline and module analysis: port, borrow or build (Haiku + Sol ×2)

**Owner question (2026-12-14):** before we go too far, analyse GreyCard's pipeline and modules and build a hierarchy:
- what is worth **porting directly from darktable** into Rust;
- what is worth **borrowing from GreyCard**;
- what is worth **creating ourselves** in Rust.

**Context:**
- The GreyCard source is v0.14.1, at `spikes/s5_greycard/src` (read-only; GPL-3.0-or-later, Rust + WGSL + Slint).
- The earlier project-level evaluation is `docs/phase0/S5-greycard.md`; ADR-001 adopted G3 (code source, no fork).
- LUMINEXIS facts:
  - darktable 5.6.2 is the oracle and runs live through `lx-dtbridge`;
  - the porting method is in `docs/PORTING.md` (source dossier → faithful port → optimise, with bit-exact parity where
    achievable);
  - the migration plan is `docs/MIGRATION.md`;
  - the darktable modules our pipe uses are listed in `docs/tasks/P3-04-inventory.md`;
  - the UI and semantics are our own (`docs/ui/DEVELOP-UI.md`, `lx-semantic`);
  - working space is linear Rec.2020;
  - originals are immutable, with no sidecars beside them.

**Decision criteria for each pipeline piece:**
1. **Fidelity.** Does it reproduce darktable/RawTherapee numerically, or depart from it (and how much)? Can it pass our
   darktable oracle tests?
2. **Quality** of the algorithm itself, compared with the darktable equivalent, or a better state-of-the-art one.
3. **Engineering:**
   - a CPU reference plus a tested WGSL twin;
   - unsafe code;
   - coupling to GreyCard's own types (`Picture`, kept points, edit schema);
   - size;
   - test coverage;
   - the cost of lifting it out.
4. **Licence and provenance:** headers, attributions, blobs.
5. **Strategic value.** Is this where LUMINEXIS should differ (UI, semantics, ChromaScope colour intelligence) or match
   the reference (core image science)?

**Output categories:**
- **PORT-DT:** port faithfully from darktable C, with darktable as the oracle.
- **BORROW-GC:** lift GreyCard's code (attributed in `docs/THIRD_PARTY.md`), adapted to our crates and validated against
  darktable or RawTherapee.
- **REFERENCE-GC:** don't lift, but read it as a guide (e.g. its WGSL twin shows how to parallelise a darktable port).
- **BUILD:** our own design in Rust.

## Rules (all agents)
- Everything is read-only except your own output file.
- No git, no builds of GreyCard, no GUI.
- Cite file:line for every claim about the code.
- Mark anything not verified as "unverified".
