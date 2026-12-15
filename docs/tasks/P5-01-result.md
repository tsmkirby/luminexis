# P5-01 result

Built the Field / River direction in `docs/ui/V2-DESIGN.md` and a single-file browser prototype at `prototypes/develop-v2.html`. The shell uses the three supplied photographs, a compact scope/Looks rail, a visible timeline and filmstrip, a conventional Basic stack, Rendering comparison and Mixer. The prototype includes numeric/range editing, reset, history navigation and snapshots, a command entry, before/after, and visual demonstrations of touch, inspector and comparison. It uses no network resources.

## Prototype limitations

This is a visual interaction study, not the production rendering engine. Its CSS filters are illustrative approximations on the original image assets, not native colour-managed renders or faithful individual Basic/mapper/Mixer operations. They do not meet the requirement for real full-fit engine renders; comparison cards show full source images scaled by the browser, not independently rendered engine frames. Tone touch currently targets Shadows; colour touch targets a proxy Red band, and its striped range is illustrative rather than a sampled affected-area mask. The inspector and Live wheel are illustrative, diagnostics are switches without computed overlays, and several panels are placeholders. The wheel handles, advanced mapper controls, genuine per-band H/S/L rendering, complete keyboard paths, branch-preserving history, and all before/after modes remain production work. Slider edits after restoring history currently discard the later prototype path. These limitations must be resolved before treating the prototype as implementation acceptance.

## Questions for the owner

- Does the 224 px workspace rail earn its space, or should Looks and masks live in a collapsible drawer?
- Is the always-visible river and filmstrip worth the stage height at 1440×900, and which should collapse first?
- Should Compare use a shelf over the image as shown or temporarily replace the stage with larger full-frame alternatives?
- Is the Live wheel prominent enough in the right column, or should it be independently collapsible?
- Which default touch feedback best balances a clear affected range with an unobscured photo?

## Slint 1.19 feasibility

The grid, neutral surfaces, text, controls, clipping, modest shadows and disclosure are conventional Slint components. A custom renderer or native texture bridge is needed for the colour-managed photo, sampled overlays, hue cloud and grading wheel; bind it to semantic state rather than duplicating the pixel pipeline in UI. Full-fit comparisons require multiple cancellable, revision-tagged engine renders and memory budgeting; never substitute reduced resolution. Cache static chrome, avoid full-window blur and continuous animation, and measure input-to-frame latency on target hardware. Accessibility, precise colour management, keyboard focus, branch history and render scheduling need implementation validation; the browser study is not proof of those properties.
