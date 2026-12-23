# P8-30 result: Lightroom vibrance and saturation as the reference

Research and measurement only; no production code. Branch `p816-vibrance`, worktree `C:\Dev\LUMINEXIS-vibrance`.
Commit `3b6a715`.

## What the owner asked

"I'm not sure what information you are judging against for Vibrance. Please research how Lightroom vibrance works and
then compare the test results against that."

The earlier editions of `docs/design/overlap/vibrance-saturation.md` judged every candidate by metrics the report
defined itself - lean, gap, skin, clipping. None of them was Lightroom. This task established the target from public
sources, turned it into something measurable, and re-scored all nineteen candidates against it on the same four scenes.

## Done

**1. Research (public sources only).** Adobe's two help pages (the shape of both controls, the -100/+100 endpoints, the
default 0); Julieanne Kost (Saturation is absolute, Vibrance relative, biased against orange/red/yellow); Eric Chan on
PV2012. Three independent measurement sources: **rawmakase** (MIT), which probed Camera Raw 18.7 with synthetic DNGs,
established the stage order and published a directly measured Vibrance table; **McNamee / Society of Photographers**
(2023) with a ColorChecker measurement of both controls at -20 and -40; **Meyer** (2009) with the original
saturation-in/out scatter plots. Full citation table with per-property confidence in the report's "Sources" section.

No Adobe code, binary, profile or asset was read, decompiled or redistributed. Lightroom Classic 16.0.1 is installed on
this machine; it was located and **not run**, per the no-GUI rule and because it has no command-line renderer.

**2. A measurable reference model** (`bench/p830_lightroom.py`, 400 lines). Both controls, both signs, with the
confidence per property. The Saturation half is Adobe's own measured analytic form; the Vibrance half is the measured
36 x 12 x 11 grid, applied through the published interpolation rule. Plus `p830_render.py`, which renders the reference
on the four P8-16 baselines (24 frames) so it sits in the same tables as the candidates, and a second variant
(`lr-vibrance-oklch`) as a placement-sensitivity check.

**3. Every candidate re-scored** against the model (`p830_score.py`, `p830_analysis.py`, `p830_floor.py`): per-pixel
chroma-gain error pooled into a 6-chroma x 12-hue grid, per sign, plus skin-band behaviour, saturated-colour
protection, clipping against the reference's own, and hue shift against the reference's own. Ranked per sign and per
control, with a stated error floor and a robustness check on the placement.

**4. Ground truth.** Lightroom located and recorded; a concrete export request for the owner written into the report
(nine renders per photograph, 16-bit ProPhoto TIFF, exact slider positions, output path).

**5. Report.** `docs/design/overlap/vibrance-saturation.md` gained a third-edition preamble, three new sections
("Lightroom reference", "Re-scoring every candidate against the model", "Revised recommendation"), a "Ground truth: a
request for the owner" section and a "Sources" section with per-property confidence. `docs/SOURCING.md` and
`docs/THIRD_PARTY.md` record the new measured-data source and its licence. Review sheets copied to
`C:\Dev\LUMINEXIS_data\review\vibrance-p816\p830-lightroom\` (9 sheets and 10 JSON tables, 3.6 MB).

## The findings that matter

**The earlier report's central metric was measuring a proxy.** It binned chroma gain by OKLCh chroma and treated the
pale/rich ratio as decisive. Lightroom's law keys on HSV saturation *and value* of linear ProPhoto. Measured, Lightroom's
own Vibrance has a lean of **0.99 on the portrait, 1.11 on the landscape, 0.96 on the muted scene** - flatter than
darktable's 1.18, GreyCard's 1.23 and the designs' 1.48. The report's rule "a control that is really a vibrance has lean
1.4 or more" would have rejected Lightroom's own Vibrance. Its Saturation, meanwhile, has a lean of 1.19, not the flat
1.0 the report assumed.

**Saturation is a solved problem.** ART's Saturation is the same operator as Camera Raw's: dE **0.02** on the portrait
and the landscape, 0.04 on the lantern, 0.010-0.015 off the rails, identical clipping (5.78 % against 5.77 %) and
identical hue drift. It is first at both signs (0.003 / 0.004). The designs' flat OKLCh scale is dE 0.68 away - a
different operator for no gain. This is the single most actionable result: a three-line operator that already exists in
a shipped GPL engine matches the reference, and the report had dismissed it as unremarkable.

**The designs win at +60 and are fourth of eight at -60.** design B is the closest vibrance at +60 (0.126, excess over
the floor 0.029). At -60 GreyCard wins (0.376) and design B is at 0.660. The cause is measurable: Lightroom's negative
law takes 65 % of the palest colour's chroma and 51 % of the richest (a lean of 1.28); design B takes 51 % and **7 %**
(a lean of 6.91). The designs' `room` term multiplies the *gain*, so it over-leans at negative amounts by 5x.

**Clipping is a distance, not a race to zero.** Lightroom clips 2.98 % of the portrait with Vibrance and 5.77 % with
Saturation. The designs' 0.00-0.17 % is *less* than the reference, i.e. a behavioural difference, not a superiority.

**Lightroom's negative Vibrance has no skin protection at all** - the measured loss is 99-100 % of the plateau at every
hue - while the positive direction protects by ~74 %. No candidate in the report has that asymmetry.

**Lightroom's hue shift is not zero.** It moves OKLCh hue by 0.43-1.75 degrees (Vibrance) and 0.98-2.29 (Saturation),
all of it from the sRGB clip; the operator preserves hue exactly in its own space. The report's "no hue shift" target
was stricter than the reference.

## Verification evidence

Every number in the new sections is written to JSON by a bench script and printed from there, so tables regenerate
without re-measuring.

```
python bench/p830_fetch.py --check      # artefacts verified: True (152,064 bytes, sha256 c5cbe0b7...168804)
python bench/p830_lightroom.py          # self-check: saturation -100 leaves max OKLCh chroma 2.14e-05
python bench/p830_render.py             # 24 reference renders; identity at 0: max abs 0.0e+00 to 6.7e-16
python bench/p830_score.py              # 144 candidate/scene/sign rows -> review/scores.json  (646 s)
python bench/p830_floor.py              # 16 floors -> review/floor.json
python bench/p830_analysis.py           # per-sign ranking -> review/analysis.json  (337 s)
python bench/p830_validate.py           # 8 published statistics reproduced
python bench/p830_saturation_check.py   # 8 ART-vs-model rows -> review/saturation-check.json
python bench/p830_print.py              # every table, from the JSON
python bench/p829_verify_sources.py     # all sources unchanged: True
```

| Check | Result |
|---|---|
| Model at 0 is the identity | max abs 0.0e+00 to 6.7e-16 on all 12 (scene, variant) pairs |
| Saturation -100 is monochrome | max OKLCh chroma 2.14e-05 (float noise) |
| Saturation +100 doubles chroma | 2.01-2.16x in gamut, as documented |
| Model vs McNamee's ColorChecker, 8 statistics | averages within 10 %, ordering reproduced, yellow/orange bias reproduced |
| Model vs ART's independently written saturation | dE 0.010-0.015 in gamut, 0.02-0.04 overall, on four photographs |
| Model's hue preservation | 0.00 deg on in-gamut patches across the hue circle |
| Rank stability under the alternate placement | top two and bottom one unchanged; places 3-5 reshuffle by 0.04-0.05 |
| Originals unchanged | 4 RAW SHA-256 MATCH, 2 tarball SHA-256 MATCH |
| Candidate renders scored | 19 candidates x 4 scenes x 2 signs, 144 rows, none missing |
| Report numbers cross-checked against the JSON | `work/verify_numbers.py` and `work/verify_claims.py`, all quoted figures present |

## Speed

Not applicable in the usual sense: no production code and no engine was benchmarked. The reference model's own cost, for
the record, is a per-pixel function of one matrix round trip, one HSV conversion and a trilinear lookup - no
neighbourhood, no iteration, no table build. Measured on the four scenes at 1600 px long edge: **~3.0 s per frame per
control in numpy float64, single-threaded**, which is the usual numpy upper bound and not a performance claim. The
Python scoring pass is the only slow part of the task (646 s for 144 rows) because it computes CIEDE2000 on every pair.

## Remaining items, with blockers

1. **The model is not Lightroom output on these four photographs.** It is a measured law from a synthetic chart, checked
   against one published ColorChecker study and one independently written shipped engine. Blocker: Lightroom has no
   command-line renderer, and this task's rules forbid opening a GUI window. The report contains the exact export
   request (nine renders per photograph, 16-bit ProPhoto TIFF) that would close it; with those 36 files the model can be
   checked pixel by pixel.
2. **Process-version history is medium confidence.** Adobe documents which PV changed which stages, not that the
   Vibrance/Saturation law is unchanged from PV2012 to PV6. No measured PV2012-vs-PV6 comparison was found. Blocker: it
   needs Lightroom's own exports at two process versions, i.e. the same manual step as item 1.
3. **Sbaraglia's papers (Zenodo, 2026)** - a third independent response-surface model of the same operator - could not
   be fetched: Zenodo returns 403 to this tool and the DOI redirect is refused. Nothing in this report depends on them.
   Blocker: network access to Zenodo; low value now that a direct measurement exists.
4. **The value term is unimplemented anywhere.** No candidate has one, and it is the largest remaining error source
   (floor 0.27-0.34 log2 on the two colour scenes). It needs a design decision, not more measurement.
5. **The recommended Saturation operator is not implemented** and is out of this task's scope ("NO production code").
   It is three lines and the reference form is in `bench/p830_lightroom.py`. Blocker: none technical; it needs the
   owner's decision on the history/version question, because adopting it moves every existing edit's saturation slider.

## Notes for the integrator

- **Nothing to merge but docs and bench scripts.** One commit, `3b6a715`: 16 new files under `bench/p830_*.py` and the
  report. No crate, no app, no runtime, no bridge change.
- **`bench/work/p830/raw_vibrance.bin` is gitignored** (it matches `bench/work/`) and must be re-fetched on a fresh
  clone with `python bench/p830_fetch.py`. The report's numbers depend on that exact file; the hash is recorded in
  `docs/SOURCING.md` and checked by the script.
- **`docs/SOURCING.md` and `docs/THIRD_PARTY.md` gained one new source each** (rawmakase's measured table, MIT). Both
  edits are additive and appended to the existing "read-only reference sources" sections, so they should merge cleanly
  with the other P8 agents' work.
- **The report's earlier sections are unchanged.** The third-edition preamble names the three findings that supersede
  them and points forward; no earlier number was edited, so the P8-16 and P8-29 measurements remain as recorded.
- **`README.md` and `docs/STATUS.md` were not touched**, per the rules. Proposed text below.
- **Portability:** no Windows-only code. The bench scripts are Python and run anywhere; the only platform-specific
  thing in the task is that Lightroom was located by reading `C:\Program Files\Adobe`, which is a one-line probe in the
  report's prose, not code.
- **Disk:** `D:\Dev-temp\luminexis\P8-30` holds 231 MB - 227 MB of reference TIFFs (24 frames, needed to re-run any
  table), 3.6 MB of review output, 152 KB of fetched table. No cargo target was created by this task (no Rust was
  built), so there is no `target/` to clean; `Test-Path D:\Dev-temp\luminexis\P8-30\target` is false.
  `C:\Dev\LUMINEXIS_data\review\vibrance-p816\p830-lightroom\` holds 3.6 MB. Nothing was deleted: the reference frames
  are the evidence for every number in the report and are small enough to keep.

## Proposed STATUS row

| Vibrance and saturation | Reference established | P8-30 measured Lightroom's Vibrance and Saturation from public sources and a directly measured Camera Raw 18.7 table, and re-scored all nineteen candidates against it on four photographs. ART's Saturation is the same operator as Lightroom's (dE 0.02); no vibrance in the report is closer than a factor of 1.09 to Lightroom's response, and the closest is the wrong shape at negative amounts. Decision needed: adopt the measured Saturation operator (3 lines, exact) and correct the Vibrance design's negative direction and skin window. |

## Proposed README text

**Vibrance and Saturation.** Both sliders are being brought to Lightroom's behaviour rather than to a metric of our own.
Lightroom's Saturation is a uniform scale of each colour's distance from its luminance in a linear wide-gamut space,
with a per-channel clamp: at -100 the picture is luminance grey, at +100 every colour's chroma doubles, and it is the
same operator ART ships. Lightroom's Vibrance is a hue-preserving rescale that leans on how saturated a colour already
is, peaks on dark-but-not-black colour, and holds orange, red and yellow to about a quarter of its effect so skin does
not turn orange - but only when adding colour, not when removing it. Measured on four photographs, our current sliders
are a factor of 1.13 from that response, and the two are close enough to each other that a photographer cannot tell
them apart. The plan is a matched pair: Lightroom's exact Saturation, and a Vibrance with the correct lean in both
directions, the right skin window, and a term for how dark the colour is.
