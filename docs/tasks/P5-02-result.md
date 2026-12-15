# P5-02 result

Field replaces the persistent left rail with a photograph, two linked fields, a contextual lens and an intent inspector. The tone histogram and hue density are computed from the displayed photo. Dragging a tone region or hue handle edits the same values as the named sliders; dragging on the photo samples real pixels and edits the tone or weighted neighbouring Mixer bands. The worker processes the fit-size JPEG pixels for white balance, exposure, contrast, four tone ranges, saturation, vibrance and eight-band H/S/L. A pixel-derived range overlay, clipping and change overlay can be shown. The colour wheel plots a sampled photo cloud. This makes the novel paths understandable through familiar labels and numeric controls.

The river previews saved states on the main canvas, pins moments and retains a branch when an earlier state is edited. The cards summarize changes before opening; F reclaims space for the photo and ribbons. The inspector, command bar, Looks, character choices, variations, filmstrip and before/after toggle provide entry points for exploration. The three supplied photographs are the only images used.

## Prototype limitations

- The pipeline is a display-referred demonstration, not the production colour-managed engine or the real AgX, Sigmoid, Filmic and Base curve implementations. Its gamut diagnostic is limited by its simplified RGB model. It does not meet the production latency or high-DPI full-resolution guarantee; worker requests are not cancelled.
- Carousel and variation tiles, and history thumbnails, show the source photo rather than rendered variants. Hover previews a processed full fit image on the main canvas, but there is no A/B wipe. The wheel handles and harmony ghost are illustrative. Advanced mapper, mask, Detail and Optics controls are placeholders.
- The inspector does not yet expose all pixel diagnostics or relevant controls; keyboard probe movement, complete gesture parity, redo, split/side-by-side comparison, all WB presets, and the full command grammar remain to build. The colour ribbon does not yet mark the clicked sample. Branches are labelled in a linear list rather than drawn as paths.

## Verification

The page was opened in headless Chrome at 1920×1080. The initial capture showed that the asynchronous worker had not produced a frame before capture; the source image is now drawn immediately while the processed frame is pending. The worker script was syntax-checked in Chrome. This is not a complete interaction, performance, high-DPI or 2560×1440 validation; those checks and the limitations above remain open before this can satisfy the task's quality bar.
