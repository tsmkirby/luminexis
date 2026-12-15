# P4-15 result: RAW-side oracle fixtures (rawprepare, temperature, highlights, demosaic, colorin)

Status: done, with the Z8 status behaviour kept **as-is** (owner decision: no rebuild, no recapture for Z8). No git,
no GUI window; edits only in `tools/module_oracle/`, writes only under `ports/fixtures/{…}` (git-ignored). Originals
unchanged: `rawplan` hashes all 10 corpus files before and after every mode and prints `originals unchanged: true`
(leica_m10 `26be5e06…325f95e`, z6_2 `1b67d158…621030`, z9, z8 `82df0415…0c53e7`, …).

**Harness.** New `src/bin/rawplan.rs`: `image|synthetic|reload|det|verify|validate|clean [module…] [--case NAME]`.
Mosaic data cannot use Fit-512 (clip&zoom returns zeros), so every tap runs at native scale on the decoded frame and
only a bounded centre window is stored (`window`, `full_frame_wh`, `in_margin`, `valid_interior`);
`dtb_process_direct_ex` feeds mosaic buffers to `process()` with the pipe's own descriptor. Mandatory bridge fixes:
`dtb_set_*` could not take `uint16_t` introspection fields (blocked every black/white case) — width-aware
unsigned/signed get/set added; `commit_data_hex` read uninitialised `malloc` bytes (colorin:1583, temperature:734,
highlights:1106, demosaic:1462) — `zero_piece_data` before commit; plus six-point `hex_ranges`, camera aliases,
multi-image corpus expansion, gain-map geometry/values from the plan, `processed_maximum` and WB coeffs.

| module | planned | captured | JSONs | files | size |
|---|---:|---:|---:|---:|---:|
| rawprepare | 21 | 21 | 31 | 109 | 48.6 MB |
| temperature | 15 | 15 | 46 | 124 | 68.7 MB |
| highlights | 18 | 17 | 78 | 250 | 111.3 MB |
| demosaic | 20 | 20 | 61 | 199 | 118.4 MB |
| colorin | 14 | 14 | 20 | 82 | 61.5 MB |
| **total** | **88** | **87** | **236** | **764** | **408.5 MB** |

**Not captured.** `highlights/highlights-legacy-prefix` (the only gap): needs `legacy_params` on a packed old blob,
which the bridge does not drive — not faked, params not bent. `temperature`'s `bogus-daylight-fallback`,
`wb-validity-per-lane` and `wb-preset-fallback-order` are the plan's "RAW metadata" recipes with no synthetic
builder, so they are captured as `reload_defaults` probes (params_hex + chroma) instead of pixel fixtures: 15/15.
**Z8 HE decode status, as-is.** The five `<mod>__…z8…` fixtures are `probe: decode_status`, `"decode": "decoded"`,
`decode_detail: "0x0, 0 bytes, channels 1"` — the Z8 HE decode gap recorded verbatim, not pixel parity (`taps: []`, no
buffers invented). The written-but-unbuilt fix (empty buffer ⇒ decode gap) is deliberately not recaptured, so the
fixtures stay consistent with the binary that produced them.
**Clamping.** Final set reports **0 clamped fields**: `validate` compares every requested scalar with the committed
read-back; all 236 JSONs pass. One clamping-class finding: `rawprepare/crop-max` — dt's `_image_set_rawcrops` rejects
left/top/right/bottom 65535 (params keep 65535) and the ROI goes negative (`width: -130769, height: -130867`), stored
verbatim with `valid_interior: 0`, no pixel pass. (The 16 `65535→0` / `wb 0→1` clamp lines were a superseded capture,
gone from the final one.)
**Determinism.** `det`: 25 rows (5 cases × 5 modules, two cold captures) — all byte-identical and equal to the fixture
on disk. `verify`: 216/216 pixel fixtures re-rendered IDENTICAL, 0 differ (216 = all JSONs minus 15 reload probes and
5 decode-status probes).
**Format change vs P4-04.** `input`/`output` descriptors now carry `width`/`height` (with `datatype`, `colorspace`,
`filters`, `processed_maximum`, `wb_coeffs`, `raw_black_level`, `raw_white_point`, `gain_maps`, `xtrans`) so mosaic
geometry is self-describing; P4-04 carried only `w`/`h`/`channels`. All 764 files come from one clean recapture, so the
format is internally consistent but not interchangeable with P4-04 JSONs.
**Demosaic folder.** Fixtures go to `ports/fixtures/demosaic/` (folder `demosaic`), while the plan is
`docs/ports/demosaic-rcd-fixtures.json`; the RCD method (5/2053) is inside the fixtures, not in the path.
**`plan.rs` LEICA path: repointed and verified.** `LEICA` now points at
`C:\Dev\LUMINEXIS\spikes\s3_oracle\fixtures\leica_m10.dng` (old `%TEMP%` path gone) with a new `LEICA_SHA256`
asserted at startup. SHA-256 check: **pass** —
`26be5e06dfb53a2938dab3ca8f06024533a9c0dd0c652938f39eb48bc325f95e`, equal to
`tools/decode_matrix/work/files/leica_m10.dng`; `plan` builds and prints the same hash.

**Commands** (from `tools/module_oracle`, `$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"`; bridge via MSYS2
`C:\msys64\usr\bin\bash.exe -lc 'export PATH=/ucrt64/bin:$PATH; cd /c/Dev/LUMINEXIS/tools/module_oracle && ./build.sh'`):
`cargo build --release --bin plan` and `--bin rawplan`; then `rawplan.exe clean` → `image` → `synthetic` → `reload` →
`det` → `verify` → `validate` (logs `work/logs/p415*.log`, reports `work/p415_{image,synthetic,reload,det,verify,validate}_*.txt`).
Final `validate`: rawprepare 31, temperature 46, highlights 78, demosaic 61, colorin 20 JSONs checked — **0 problems**.
Not covered: OpenCL (bridge built `--disable-opencl`), masks/blending, tiling, multi-instance.
