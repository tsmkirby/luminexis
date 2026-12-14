## 1. Rendering characters

**Mental model:** Choose how the photo translates from scene light to display, then adjust it with familiar controls.

**Beginner:** Basic opens as usual. A collapsed Rendering panel shows the active character and a “Compare characters” button.

**Mapper choice:** Compare AgX, Sigmoid, Filmic rgb and Base curve as four real renders of the current photo. Selecting one commits its named settings; hovering or focusing only previews it.

**Expert access:** Expand **Rendering → Advanced** for the active mapper’s complete, grouped controls, modes, pickers and curves. Search by parameter name or use the command bar to jump to it.

**Photo and interaction:** The inspector identifies a sampled tone and links to relevant controls; tone touch edits its locked Basic zone. The photo’s histogram provides context. `V` previews five values for a selected control as real renders. The command bar selects a character, sets a value or opens its control.

**Basic relationship:** Basic owns its six independent semantic adjustments, composed at defined pipeline stages around the active mapper. Advanced owns mapper parameters. Neither writes the other’s values; switching characters preserves Basic values. The mapping and processing order must be validated for each mapper.

## 2. Range map

**Mental model:** Shape how the photo’s captured darks, midtones and highlights fit into the display range.

**Beginner:** Basic remains first. Rendering opens to the photo’s histogram with labeled shadow, midtone and highlight regions and a single “Compare renderings” action.

**Mapper choice:** A comparison shows four mapper renders, with the same histogram and clipping indicators for each. The chosen mapper is named in the panel.

**Expert access:** Selecting a region reveals relevant active-mapper controls; **All parameters** opens the complete grouped parameter list, including options that do not belong to a tone region.

**Photo and interaction:** Sampling a pixel marks its location on the range map and links to the controls affecting it. Tone touch edits Basic, while map controls edit explicitly named mapper parameters. The variation strip compares five values of the focused control; the command bar finds any parameter or mapper.

**Basic relationship:** Basic and mapper parameters have separate owners and compose in a fixed order. A map handle edits a named mapper parameter, never a hidden second copy of a Basic slider. Both can affect the same tonal region, so the UI shows their changed values separately.

## 3. Guided rendering recipe

**Mental model:** Answer a few visual questions, then refine the resulting editable rendering.

**Beginner:** Rendering offers optional prompts such as “Keep more highlight detail?” Each prompt shows real alternatives on the current photo; skipping leaves the default rendering in place.

**Mapper choice:** One prompt compares the four named mapper characters. Later prompts vary settings within the selected mapper. Nothing changes until the user selects an alternative.

**Expert access:** **Edit recipe** exposes every active-mapper parameter in grouped controls. Each accepted choice writes named, editable values; there is no hidden recipe layer.

**Photo and interaction:** The inspector can anchor a prompt to a sampled highlight or shadow, with the histogram showing its distribution. Tone touch remains a Basic adjustment. The variation strip supplies five real alternatives for a focused parameter; the command bar jumps to prompts, mappers or controls.

**Basic relationship:** Recipe choices write mapper parameters only. Basic adjustments remain independent semantic values applied in a defined order. Changing Basic does not rewrite the recipe; editing an advanced parameter updates the displayed recipe values.

## Scores

Complexity: **1 = simplest to implement; 5 = most complex.**

- **Rendering characters:** innovation 4/5; Lightroom-user intuitiveness 5/5; expert depth 5/5; implementation complexity 3/5.
- **Range map:** innovation 5/5; intuitiveness 3/5; expert depth 5/5; complexity 5/5.
- **Guided rendering recipe:** innovation 4/5; intuitiveness 4/5; expert depth 5/5; complexity 4/5.

## Recommendation: Rendering characters

It makes the consequential choice visible on the actual photo while keeping everyday editing familiar. Fall back to a Lightroom-like Basic panel with conventional sliders, numeric entry, reset and undo. Rendering stays a separate, collapsed panel; advanced controls remain precise and searchable.

```text
CANVAS                                RIGHT PANEL
+----------------------------------+  +----------------------------+
| Photo                            |  | Scope: Global              |
|   inspector: highlight, +2.1 EV  |  | Live wheel                 |
|   tone-touch zone + value        |  | Basic                      |
|                                  |  |   Exposure       [----] 0  |
|                                  |  |   Contrast       [----] 0  |
|                                  |  |   Highlights     [----] 0  |
| [AgX] [Sigmoid] [Filmic] [Base] |  |   Shadows        [----] 0  |
| real-render character comparison |  |   Whites         [----] 0  |
+----------------------------------+  |   Blacks         [----] 0  |
| V: -2  -1  current  +1  +2      |  | Rendering: AgX          > |
| Edit river                      |  |   Compare characters       |
+----------------------------------+  |   Advanced >               |
                                      +----------------------------+
```

Character comparison and the five-value variation strip appear on demand, with clear preview and applied states.

## Risks and first prototype

- **Basic ownership and composition:** Independent controls can still produce confusing combined effects. Define and test the processing order and semantic mappings across all four mappers; preserve named values through mapper switches and undo.
- **Performance:** Four character renders and five variations are expensive. Prototype cancellable, revision-tagged renders at **full fit resolution**, measure input-to-frame latency, and discard stale results.
- **Choice overload and misleading previews:** Test whether beginners understand character differences without technical labels or assuming previews are applied. Show the active choice and exact values clearly.
- **Expert completeness:** Audit every mapper option, conditional control and picker against the engine; ensure command-bar and keyboard access.
- **First prototype:** Build Basic plus character comparison for all four mappers, with one complete Advanced panel and the inspector. Test switching, undo, tone touch and preview latency on difficult highlight and shadow images before extending the remaining Advanced panels.