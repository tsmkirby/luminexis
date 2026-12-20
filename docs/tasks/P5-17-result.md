# P5-17 — README app screenshots

All seven app screenshots were regenerated through the real 1920×1080 offscreen Slint UI and visually checked. The capture example uses the same controller, pointer and Library fixture paths as the app integration tests. It waits for current instruments, harmony advice and disclosure animations before writing each frame.

- **app-v3-colour-touch.png** — horizontal drag on the red fabric, held at Red saturation +32, with a 3×3 sample readout and a highlighted Colour strip band.
- **app-v3-tone-touch.png** — upward drag on the same fabric, held at Shadows +54, with the live tone value and strip markers.
- **app-v3-strip-edits.png** — committed Exposure +0.35, Shadows +30, Highlights −25, Vibrance +12 and nine mixer edits. The fine Tone and Colour histograms, displaced and recoloured band dots, and open Colour swatches are visible.
- **app-v3-sat-adjust.png** — Blue saturation +65 with Hue +25 during the adjustment. Both the strip dot and the Colour card swatch show the active ring and value readout.
- **app-v3-panels-collapsed.png** — Light and Rendering are collapsed, with the Light change count and summary, Colour swatches open, and reorder handles visible.
- **library-river.png** — actual Library Time River at 42% using the test's deterministic 180-photo synthetic catalogue, with session banks, three-frame burst decks, picks, rejects, ratings, selected photo details and the keyboard map.
- **panels-restarted.png** — a new process restores the persisted card order (Colour, Rendering, Light, Detail, Optics), with Colour and Light collapsed, Rendering open and the Live wheel pinned above all five handles.

The Develop shots show the current Live wheel with its measured hue cloud and the native-resolution strips. The original corpus D750 RAW SHA-256 was checked before and after both successful capture passes: `f90deb2819863f5a6ca9913c255fdd83a94963f4284eb88df9d389da7a6c7665`. The source RAW is opened only through a disposable copy. The two HTML prototype PNGs were excluded from the capture list.

Regenerate using the command in [README-shots.md](../readme/README-shots.md). Render latency text reflects the machine running the capture, so the PNGs can differ in those timing digits.

Validation: `cargo test --offline --manifest-path luminexis/Cargo.toml -p lx-app -- --test-threads=1` completed successfully with 41 passing tests, zero failures and eight existing ignored tests. The panel test also passed its three child-process phases. All builds used the single `luminexis/target` directory with CARGO_BUILD_JOBS=8, LX_THREADS=8 and LX_QUIET_CRASH=1.
