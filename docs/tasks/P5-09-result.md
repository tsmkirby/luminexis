# P5-09 result

## Source dossier

- ChromaScope `chromascope/harmony/__init__.py:18–83,86–206,408–442` defines the six templates, f64 normalization and nearest-node geometry. Each integer rotation scores chromatic weight outside the ±15° sectors and coverage capped at 5% per node. Analogous uses occupancy of the whole arc. Rotation search orders by score and deviation rounded to 1e-9, then the smallest degree. Relationship ranking uses the raw scores and template order for exact ties. Fractional pinned rotations use continuous geometry.
- `chromascope/harmony/__init__.py:232–346` uses a wrapped Gaussian (σ=4 bins, radius 16), asymmetric peak ties, first minimum valley, half-open partitioning and a 2% share filter. `chromascope/color/__init__.py:187–196` and `chromascope/color/wheel.py:73–90` supply circular means, hue names and signed angles.
- `chromascope/harmony/__init__.py:29–45,349–405,445–466` consumes skin measurements, including provenance, and derives the BT.601 line from the analogue I axis and `chromascope/analysis/skin.py:12–15` Cb/Cr scales. The live path also uses the colour-candidate measurement in `chromascope/analysis/skin.py:18–95` to supply these metrics.
- `chromascope/advisor/harmony_rules.py:20–152,155–248,251–328` normalizes weights, uses wrapped support runs split at nearest-node boundaries, intersects integer hue-shift landing intervals, rescales trial histograms for the saturation checks, and selects accents or tonal tints for missing nodes. The advice trial score uses mean per-node coverage for every relationship, including analogous.
- The oracle gate will compare selection, rotation bins, cluster bounds, priority and text exactly, with 1e-9 absolute tolerance for score/share/confidence and 1e-5° for measured angles. These bounds cover f64 reduction and trigonometric differences and follow the slice-1 wheel gate. The app mapping uses the existing full-range grading bindings. P5-04 owns measured calibration.
## Oracle gate

The new differential test passes on eight slice-1 images and fifteen synthetic cases, with all six relationships, four fixed rotations per case and every advice category. It checks the exact advice fields and discrete fit outputs under the thresholds above. The ChromaScope venv launcher points to a missing Python installation. Fixtures were generated with the available Python 3.12.14 runtime using the original ChromaScope venv's NumPy 2.5.5 and SciPy 1.18.1 and `-B` to disable bytecode writes.

The Rust translation and oracle output derive from ChromaScope's source files named in the dossier. Its checkout provides no source licence declaration in the package metadata or a root licence file. This result records that provenance alongside the prior LUMINEXIS slice; confirm the licence for distribution before release. Screenshot files live inside `lx-app` under the task's edit boundary.

## App wiring and approximation

- The existing Live wheel, Card, Chevron and Disclosure layout is preserved. Auto and all six relationships show their fit scores. A pinned chip selects the target until another chip or Auto is chosen. The wheel marks the dominant cluster and the selected sectors, with amber S/M/H pointers showing the proposed grading positions.
- The card displays the highest-ranked ChromaScope harmony action. The render instruments feed the fitter their sampled wheel histogram. For skin overlap, the app measures colour-based candidates on the same stride of the encoded display frame. The extra encoded-patch oracle case checks that measurement against `chromascope/analysis/skin.py:18–95`.
- Hover renders an alternative at full Fit resolution through the existing revision-tagged worker. Leaving the card restores the live frame. Apply writes the same proposed S/M/H values through the existing colorbalancergb bindings as one undoable edit.
- The wheel uses the hard chroma range 0–1 (outer ring = 1.0). The advice mapping is approximate. It adds a tonal chroma vector to the existing grade, using the chord of the smaller recommended hue shift, a vector opposing the affected hue for a saturation cut, or a vector toward the accent or tint. It uses standard wheel angles directly for colorbalancergb hue, and broad tonal weights for recommendations that describe a local hue range. Tonal tints use radius 0.10 in their named range and 0.05 in the midtones. P5-04 owns the measured hue-space transform, fit improvement and protection of neutrals and skin.

## Execution notes

The initial workspace inventory ran a read-only `git status --short` before the task-specific no-git rule was read. No git operation followed it.

## Offscreen screenshots

`--screenshot-v2` regenerated 15 PNGs in [lx-app/screenshots/p5-09](../../luminexis/crates/lx-app/screenshots/p5-09). The Nikon D750 sample gives [Analogous at 100% in Auto](../../luminexis/crates/lx-app/screenshots/p5-09/p5-09-harmony-auto.png) and [Split-complementary at 63% when pinned](../../luminexis/crates/lx-app/screenshots/p5-09/p5-09-harmony-pinned.png). The [hover preview](../../luminexis/crates/lx-app/screenshots/p5-09/p5-09-harmony-preview.png) shows the proposed grade on the photo. The RAW SHA-256 matched before and after the run (`f90deb2819863f5a6ca9913c255fdd83a94963f4284eb88df9d389da7a6c7665`).

## Verification

`cargo test --manifest-path luminexis/Cargo.toml --offline --release -p lx-app -p lx-chroma --no-fail-fast -- --test-threads=1` passed all 28 app tests and six ChromaScope tests. Two pre-existing archived fixture tests stayed ignored. The V2 integration test checks that hover changes the full-fit photo without editing state, leaving restores the original view, clicking produces the same pixels as preview, and undo restores the prior grade.

## P5-09b advice routing

- Preview and Apply share one semantic edit for the highest-ranked advice. Hue advice uses the midpoint of the recommended interval. The Mixer projects the wheel range into darktable UCS, selects the overlapping bands, and converts the requested turn at each current band centre into a fraction of the 45° native node spacing. The projection uses a reference OKLab lightness of 0.65 and chroma of 0.12. Selective saturation advice uses Mixer saturation and a 45% cut, the midpoint of the oracle's 30–60% interval. ChromaScope labels its missing-node saturation boost as Accent, which follows the requested S/M/H route along with TonalTint.
- The mapping uses darktable's existing node geometry, periodic interpolation, and native hue and saturation correction. See `colorequal.c:1642–1707,1751–1762,1805–1812,1109–1113`. The S/M/H calibration remains in P5-04.
- The offscreen V2 test measures the D750's linear Fit renders with the sampled `lx-chroma` histogram. With Square selected, Apply changes only Red Hue and matches the full-fit hover preview pixel for pixel. The refitted score rises from **36.61% to 37.23%**. At the original rotation it falls to **32.44%**. Summed absolute bin changes from 50° through 289° are **0.27%** of the original total chroma weight. Outside the narrower source-to-destination interval they are **11.40%**, mostly in the nearby warm hues.
- The original Split-complementary example still misses the fit and tight-range acceptance criteria. Its Red Mixer node has a broad interpolated response, so it also moves warm hues that already contribute to the fit. On the screenshot's edited D750 state the refitted score goes from **63.10% to 36.13%**. The screenshots retain that example and show its full preview caption. [Auto](../ui/shots/p5-09-harmony-auto.png), [Pinned](../ui/shots/p5-09-harmony-pinned.png), [Preview](../ui/shots/p5-09-harmony-preview.png).
- A future **Next advice** button could advance through the ranked actions while sharing the same hover preview and explicit Apply. After Apply, the card could remeasure the updated photo and refresh the ranked actions.
- Offline release tests passed for `lx-app`, `lx-chroma`, and `lx-semantic`. Two archived fixture tests stayed ignored. The D750 RAW SHA-256 matched before and after offscreen testing and capture (`f90deb2819863f5a6ca9913c255fdd83a94963f4284eb88df9d389da7a6c7665`).
