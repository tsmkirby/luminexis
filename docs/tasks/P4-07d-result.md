# P4-07d Sol result

Completed the [highlights dossier](../ports/highlights.md) and [RCD dossier](../ports/demosaic-rcd.md) with AgX-shaped capture plans. Both plans include the nine decodable corpus files, the Z 8 HE decode-status case, odd CFA crops, synthetic stress patterns and module/colour boundary taps.

- **Highlights — dossier complete.** Opposed depends on whole-image chroma estimates and cached clip state. INPAINT and SEGMENTS are gated to CPU. A forced CL entry reaches CLIP with the original mode's threshold multiplier.
- **Demosaic RCD — dossier complete.** The riskiest boundary is the 112-pixel CPU tiles with 92-pixel stride and PPG margins. Commit maps 1027/1029 to 3/4, and CPU/CL still choose different reduced-preview passthrough paths.
- **Rawprepare — approve with corrections.** A scaled crop can select different CPU and CL black/gain-map indices. The actual Leica M10 DNG is RGGB with no OpcodeList2. Gain-map coverage moves to synthetic four-map Bayer cases.
- **Temperature — approve with corrections.** The inverted daylight-helper result and the separate as-shot and D65 fallback rules can change all downstream WB. The 4f CPU/CL probes also cover lane 3.
- **Colorin — approve with corrections.** Immediate output is Lab. The plan captures camera RGB, Lab and converted Rec.2020 separately and probes CPU/CL blue mapping. Built-in sRGB selects nonlinear proper. A generated matrixless ICC passed the bundled lcms2 transform probe and needs filename selection in the capture harness.

Verified s4 CPU lowering in the installed DLLs and matching objects, OpenCL host dispatch in source, Leica metadata and JSON plan structure. Full image captures and OpenCL device traces remain capture work. The current direct bridge uses four-channel CPU buffers and disables OpenCL.
