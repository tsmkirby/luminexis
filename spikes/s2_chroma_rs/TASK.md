# S2 task for Luna (from docs/phase0/SPIKES.md, section S2)

Work only inside C:\Dev\LUMINEXIS\spikes\s2_chroma_rs. ChromaScope at C:\Dev\ChromaScope is READ-ONLY: read its source as
the specification and import it from Python, but never modify anything there.

1. Python oracle exporter `export_oracle.py`. Run it with C:\Dev\ChromaScope\.venv\Scripts\python.exe and put the repo
   on sys.path to import chromascope. It writes deterministic fixtures to ./fixtures/ as raw little-endian float32
   files plus a small JSON manifest (shapes, names):
   - 10,000 random sRGB colours plus edge cases (0, 1, greys, primaries), with their linear sRGB, XYZ, OKLab, OKLCh and
     standard-wheel hue (chromascope.color and chromascope.color.wheel);
   - 360 wheel hues → OKLab hue and back;
   - for 3 images, the probe's normalised 360-bin wheel histogram plus the six relationship fits (score, rotation).
     The images are C:/Dev/ChromaScope/tests/data/astronaut.png and 2 synthetic images. Use
     chromascope.harmony.ColourProbe, measured_weights and fit_relationships with the default Intent;
   - for 2 looks from chromascope.looks.library(), the 17^3 LUT plus apply_look(colour_only=True, strength 1.0 and 0.5)
     on a 64x64 test image.
2. Rust library crate `chroma_core`, std only (no external crates: offline build), with modules colour, wheel, histogram,
   harmony (all six relationship templates, scoring, best rotation exactly as ChromaScope does) and lut (trilinear 17^3,
   colour-only with lightness kept, strength blend in OKLab, same gamut handling). Port faithfully from the Python.
3. Rust tests (`cargo test --release`) read the fixtures and assert:
   - colour transforms: max abs error 1e-5;
   - wheel mapping: 0.01 degrees;
   - histogram: L1 1e-6;
   - fit score: 0.05;
   - rotation: 0.5 degrees;
   - LUT apply: max 1/255.

   Never loosen a tolerance. If one fails, find the cause and record it.
4. Write C:\Dev\LUMINEXIS\docs\phase0\S2-result.md:
   - lines of code ported (Python source vs Rust);
   - test results, with the maximum error per check;
   - timing, Rust vs Python, for the histogram and fits on the astronaut probe, and for the LUT on 1 MP;
   - every mismatch with its cause;
   - an honest note on how hard the rest of ChromaScope would be to port.

Cargo is at %USERPROFILE%\.cargo\bin\cargo.exe (the MSVC toolchain; Visual Studio 2022 is installed). No git operations.
