# S2, round 2 (Luna): make the differential tests pass honestly

The oracle fixtures now exist in ./fixtures, exported from ChromaScope (the Python reference). `cargo test --release
--offline` runs, and all 4 tests fail:
- XYZ max error 2.3e-4 (tolerance 1e-5);
- wheel mapping over 0.01 degrees;
- LUT apply error 0.33 (tolerance 1/255);
- histogram and fit failing.

These are real porting errors. Fix the Rust code so the tests pass. Read the Python source in C:\Dev\ChromaScope
(read-only) to find each exact behaviour: matrix constants and precision, the wheel interpolation table, the histogram
chroma gate and binning, the fit scoring, and the LUT axis order (R fastest?), gamut handling and colour-only path.

NEVER loosen a tolerance or edit the fixtures or the exporter's numbers. If a residual difference comes from
float32-vs-float64 evaluation order, quantify it and explain it in the report, but still try to match the Python dtype
choices first.

Then update C:\Dev\LUMINEXIS\docs\phase0\S2-result.md:
- the final maximum error per check;
- every bug found, with its cause (this is the evidence for the oracle-driven method);
- timings, Rust vs Python: compute the Python side with the fixtures already exported, or say it is unmeasured;
- the final lines of code.
