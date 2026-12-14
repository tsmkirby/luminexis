# P3-06v — Verify Sol's slice 3 build (DeepSeek, run-and-report)

You are a **verifier**. Run things and report them; do not edit any source file. The only file you write is
`docs/tasks/P3-06v-result.md`.

**Context:**
- Sol implemented `docs/tasks/P3-06-slice3-photo-interactions.md` in `luminexis/crates/lx-app`, and wrote
  `docs/tasks/P3-06-result.md` with its claims.
- The shell is PowerShell. First run `$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"`, then work from
  `C:\Dev\LUMINEXIS\luminexis`.
- Another agent may be editing `lx-dtbridge` and `lx-pipe`. Test only the packages named below.

## Steps
1. Run `cargo build -p lx-app --release`. Report any errors verbatim (only the first 30 lines) and any warnings count.
2. Run `cargo test -p lx-app -- --nocapture`, then `cargo test -p lx-semantic`. Report:
   - every `test result:` line;
   - every failing test name with its panic message (one line each);
   - the test names that exist for the inspector, tone touch, the variation strip and Esc/cancel. Grep `lx-app/tests` and
     `src` for `#[test]`.
3. Run `cargo run --release -p lx-app -- --bench-latency`. Report the summary lines verbatim.
4. **Screenshots.**
   - Check that these exist under `docs/ui/shots/`: `p3-06-inspector.png`, `p3-06-tonetouch.png`,
     `p3-06-variation.png`, `p3-06-basic.png`.
   - Report the file sizes and modification times. If they are missing, find the documented screenshot command in
     `P3-06-result.md` and run it, offscreen only; never open a window.
5. **Rule checks** (grep only, report hits with file:line):
   - any reduced-resolution render for previews: search `lx-app/src` for `interactive_px`, `LX_INTERACTIVE`, `/ 2`
     applied to the fit size, `half`, `downscale`, `thumbnail`, and any `render_pipe(` call whose size argument is not
     `fit_px()`;
   - any write to the RAW path or a sidecar: search for `File::create`, `fs::write` and `OpenOptions` in `lx-app/src`,
     and list what each one writes to.
6. **Compare** Sol's claims in `P3-06-result.md` (latency numbers, tests passing, screenshots) with what you measured.
   List every mismatch.

## Output
`docs/tasks/P3-06v-result.md`, at most about 60 lines:
- the verdict: **PASS** or **FAIL**, with the reasons;
- then the sections in the order above.

No prose padding.
