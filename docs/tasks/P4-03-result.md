# P4-03 tonemapper dossiers

| Module | Porting difficulty | Estimated effort | Main parity risk |
|---|---|---:|---|
| [AgX](../ports/agx.md) · [117 fixture cases](../ports/agx-fixtures.json) | High | 5–8 engineer-days | ICC primary transforms and inverses, curve fallbacks, hue and picker behavior |
| [Filmic rgb](../ports/filmicrgb.md) · [163 fixture cases](../ports/filmicrgb-fixtures.json) | Very high | 12–18 engineer-days | Five colour-science modes, three spline variants, approximate power and multiscale reconstruction |
| [Base curve](../ports/basecurve.md) · [113 fixture cases](../ports/basecurve-fixtures.json) | High | 7–11 engineer-days | Quantized LUT, camera presets and tile-dependent exposure fusion |

Effort includes fixture capture, the faithful Rust CPU port, a WGSL twin and parity checks. It excludes UI design. Filmic’s CPU begins recovery at ten qualifying pixels, while OpenCL can begin at one. Base curve’s first fusion reduction assumes a second pyramid level, which the CPU may leave unallocated for small ROIs. Both differences have dedicated cases.

Checked the local source, generated s4 build rules and compiled objects. Fixture plans are ready for capture. AgX v1–v6 layouts and sizes are absent from the inspected tree. Their migration ignores the old bytes and resets to current scene defaults.
