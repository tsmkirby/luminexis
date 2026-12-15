# Third-party licences

LUMINEXIS is GPL-3.0-or-later. Everything reused is recorded here.

| Component | Where | Licence | Notes |
|---|---|---|---|
| darktable 5.6.2, commit `20891f6c6fa7be995e5bf9dff9d1ee5062051773` | Staged at `luminexis/runtime/darktable/` (git-ignored; not committed) | GPL-3.0-or-later | Built in the read-only tree `spikes/s4_dt_build`. The runtime holds `libdarktable.dll`, `lib/darktable` modules, `share/darktable` data, and `LICENSE` / `AUTHORS` from that install. |
| darktable toneequal, channelmixerrgb and opposed highlights algorithms | `luminexis/crates/lx-pipe/src/gpu/{toneequal,channelmixerrgb,highlights}.wgsl` | GPL-3.0-or-later | WGSL translations through the in-repo CPU ports. The source mapping is recorded in `docs/ports/toneequal.md`, `docs/ports/channelmixerrgb.md` and `docs/tasks/P4-44-result.md`. |
| MSYS2 UCRT64 runtime DLLs | Same runtime directory, `bin/` | The MinGW-w64 / MSYS2 package each DLL came from (GPL, LGPL, and permissive; see the MSYS2 package metadata) | Resolved with `ldd` from `dtbridge.dll`, `libdarktable.dll`, and the darktable modules. Listed in `luminexis/runtime/darktable/dll-manifest.txt` and `docs/tasks/P1-01-result.md`. Not committed. |
| `dtbridge` C shim | `luminexis/crates/lx-dtbridge/c/` | GPL-3.0-or-later | Original LUMINEXIS code (from spike S6). It is not a copy of darktable sources. The build reads darktable's internal headers from `spikes/s4_dt_build` and does not write there. |
| Instrument Sans, regular variable font | `luminexis/crates/lx-app/ui/fonts/InstrumentSans.ttf` and `InstrumentSans-OFL.txt` | SIL Open Font License 1.1 | Unmodified [Google Fonts distribution](https://github.com/google/fonts/tree/main/ofl/instrumentsans), font SHA-256 `b24f1812584816958afcf22e22d08e44318c5e51651e25d2438efdde389b33b1`. |
| Geist Mono, regular variable font | `luminexis/crates/lx-app/ui/fonts/GeistMono.ttf` and `GeistMono-OFL.txt` | SIL Open Font License 1.1 | Unmodified [Google Fonts distribution](https://github.com/google/fonts/tree/main/ofl/geistmono), font SHA-256 `d00e590b8eb3a59acc329b2d044fd143ae935090b7da33199ebee27cc7de8196`. |
| GreyCard mask geometry, brush schema, and composition maths | `luminexis/crates/lx-mask/` | GPL-3.0-or-later | Lifted from `spikes/s5_greycard/src/crates/greycard-edit/src/mask.rs` and `brush.rs`; CPU reference implementation. GreyCard Edit/Look types, AI inference, UI, GPU code, and sidecars are excluded. |

ChromaScope's FiveK-derived Retoucher looks are research-only and are not shipped.

## AI models (downloaded on first use, never bundled; owner decision 2026-12-15)
Following GreyCard's licence interpretation (see `docs/design/MASKS.md`):
- BiRefNet lite (MIT; ImageNet backbone caveat);
- EoMT-S (MIT);
- SAM 2.1 Hiera-S (Apache-2.0; SA-1B research data, released by the same owner);
- SAM 3 (Meta SAM License);
- Depth Anything 3 Metric Large (Apache-2.0, to be confirmed);
- LaMa (Apache-2.0);
- RORem (CreativeML Open RAIL++-M; use restrictions passed on to users).

## ChromaScope (owner's own project)
`lx-chroma` ports ChromaScope's analysis, harmony fitting and advice (C:\Dev\ChromaScope, Python). The owner confirmed
on 2026-12-15 that ChromaScope is licensed under **GPL-3.0-or-later**, the same licence as LUMINEXIS, so the ported
code is distributed under GPL-3.0-or-later.
