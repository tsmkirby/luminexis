# P4-18r — Sol: review the toneequal and channelmixerrgb dossiers (one call)

Review Luna's `docs/ports/toneequal.md` and `docs/ports/channelmixerrgb.md` and their `-fixtures.json`, in your P3-03
format. Append `## Sol review (2026-12-14)` to each dossier with:
- the verdict;
- numbered corrections, each with file:line evidence from `spikes/s4_dt_build/src/src` **and** the compiled s4 DLLs
  (`spikes/s4_dt_build/install/lib/darktable/plugins/lib{toneequal,channelmixerrgb}.dll`): struct sizes and offsets,
  compiler lowering;
- the missing fixture cases. Fix the fixture JSONs where they are wrong.

Answer Luna's open questions in `docs/tasks/P4-18-result.md`.

**Priority: channelmixerrgb.** It is now on the critical path for the live GPU editing pipeline (ADR-002 correction: the
GPU suffix starts at exposure and must include colorin and channelmixerrgb). Mark precisely:
- which channelmixerrgb paths the default scene-referred workflow uses (CAT16 adaptation, the as-shot illuminant);
- which paths are exotic;
so the first port can cover the default path bit-exactly.

**Rules:**
- No git.
- Write only those four files and `docs/tasks/P4-18r-result.md` (one screen).
