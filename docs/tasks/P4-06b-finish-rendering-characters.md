# P4-06b — Finish the Rendering characters build (Grok, taking over from Sol)

**Situation.**
- Sol was implementing `docs/tasks/P4-06-rendering-characters.md`, the spec you must satisfy (read all of it, and the
  documents it lists). Sol hit its subscription limit partway through, so no result file exists.
- Sol's partial work is uncommitted in the working tree:
  - `luminexis/crates/lx-semantic/src/lib.rs` and `tests/semantic.rs`;
  - `luminexis/crates/lx-app/src/{controller.rs,controller/photo_controls.rs,headless.rs,worker.rs}` and
    `ui/{app.slint,widgets.slint}`;
  - `docs/ui/CONTROLS.md`;
  - the screenshots `docs/ui/shots/p4-06-*.png`.
- **Separately,** DeepSeek's P3-10 is now committed; see `docs/tasks/P3-10-result.md`. It added `apply_swap` to
  `lx-app/src/worker.rs` and the swap header to `controller.rs`, and those edits are interleaved with Sol's in the same
  files. Keep both.

## Steps
1. **Inventory first.** Diff the working tree against HEAD (`git diff`; read-only git commands are fine). List each P4-06
   requirement as **done**, **partial** or **missing**.
2. **Finish every requirement**, keeping these hard points:
   - **Basic Contrast** is bound to `colorbalancergb.contrast`, mapper-independent. A test enumerates every mapper field
     and checks that no Basic control writes one.
   - **Exactly one mapper** is enabled at a time.
   - **Compare characters:** four real **full fit-resolution** renders, which are revision-tagged and cancellable.
     Hover previews a character, click or Enter applies it as one history entry, and Esc cancels.
   - **Switching character keeps the Basic values,** and undo restores the previous character **bit-identically**.
   - **The Sigmoid Advanced panel** is complete. AgX, Filmic and Base curve show "Full controls coming".
   - **Each new interaction gets one line** in the result: what is innovative about it, and why it is intuitive
     (`DEVELOP-UI.md` principle 7).
3. **Build and test it yourself.** Prepend `$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"`, then run, from
   `luminexis/`:
   - `cargo build -p lx-app --release` with 0 warnings;
   - `cargo test -p lx-semantic -p lx-app -p lx-pipe -- --test-threads=1`;
   - `cargo run --release -p lx-app -- --bench-latency` with `LX_SWAP=off` and with `LX_SWAP=all`.

   Regenerate the `p4-06-*.png` screenshots offscreen.
4. **Latency.** The P3-10 bench showed the live drag frame rising from about 60 ms (P3-06) to about 90 ms. Find out
   whether that comes from this work, for example the extra modules now enabled (colorbalancergb for Contrast, or the
   mapper modules added but disabled). Report it with evidence, and fix it if the cause is accidental, such as disabled
   modules still costing time or pipe reopens. **Do not reduce render resolution.**

**Rules:**
- No git writes.
- Don't touch `ports/`, `spikes/` or `lx-chroma`, and leave the P3-10 swap code intact.
- Touch `lx-dtbridge` only if forced, and document why.
- No GUI windows. Originals are read-only.

**Deliverable.** `docs/tasks/P4-06-result.md`:
- the inventory table;
- what you finished;
- the Contrast decision;
- the innovative/intuitive lines;
- test output summary;
- bench numbers (swaps off/on) and the latency finding;
- open issues.
