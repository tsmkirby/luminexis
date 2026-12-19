## Reproducing the test oracle

From the repository root, run `C:/msys64/ucrt64/bin/python.exe ports/lx-op-colorequal/cref/build.py`.
The script recompiles the original module and Gaussian translation units with the shipped build commands, verifies their `.text` sections byte for byte, and replays the fixed captures with 32 OpenMP workers. It generates a trace TU with copies at completed process stages and checks the traced replay against the original replay for output pixels and all four LUTs. The original build tree and fixture inputs are read-only.

The `.real.out` files contain RGBA pixels followed by the three adjustment LUTs and gamut LUT (512 f32 entries apiece). `.trace.out` appends four planes of 8 floats per pixel. Stage 0 stores UV, L, and saturation; stage 1 stores the same arrays after prefiltering and saturation blur; stages 2 and 3 store HSB+alpha, the two corrections, brightness correction, and Scharr array, before and after the guide respectively. The first two planes have unused padding. All binary values are little-endian. Large generated buffers and rebuild binaries can be recreated by the script.

`gcc/` and `legacy-build.rs` are archived from the former crate build. The latter is historical source, and the shipping Rust crate has no build script or C reference dependency. The complete original TU in `build.py` is the replay oracle.
