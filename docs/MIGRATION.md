# Rust migration plan (owner direction, 2026-12-14)

**Goal:** move as much of LUMINEXIS to Rust as possible, one piece at a time. darktable (C) and ChromaScope (Python)
remain the **oracles**, never the destination. Each step ships a working app.

## How a piece moves (strangler)
1. **Dossier** from the source (`docs/ports/<module>.md`), then an independent review.
2. **Faithful port** in `ports/lx-op-<module>` against darktable fixtures. Parity is bit-exact where achievable; any other
   tolerance comes from measured sensitivity and is never loosened.
3. **Live swap.** The bridge replaces the module's `process_plain` with the Rust op inside darktable's own pixelpipe
   (P3-01). The app renders through it. A parity test compares the swapped render with the stock render on the corpus.
   The swap is per module and can be switched off at runtime: `LX_SWAP=off` or a per-module list.
4. **Optimise** (rayon, SIMD, WGSL twin) with the parity tests kept green.
5. **Hollow out the bridge.** Once a contiguous run of pipeline stages is Rust, `lx-pipe` runs them directly and darktable
   is no longer called for them. The order is from the display end inward, and from the input end outward
   (rawprepare/demosaic last unless rawler parity is proven).

## Status board
| Area | Piece | State |
|---|---|---|
| Pipeline | sharpen | bit-exact port (36/36); live swap next (P3-01) |
| Pipeline | colorbalancergb | port 16/18 within ~2e-5; JzAzBz path 7e-4 open |
| Pipeline | rgbcurve | port; residual to recheck with the dumped Rec.2020 matrix |
| Pipeline | exposure | **bit-exact port (42/42)**, deflicker not ported; live swap after P3-01 |
| Pipeline | sigmoid | **bit-exact port (56/56 commit, 36/36 pixels)**, Grok P3-08b; exactness relies on Windows UCRT libm (portable exp/pow needed for other OSes) |
| Pipeline | agx | **bit-exact port**: 115/115 commit, 114/115 pixels; one case has undefined darktable output and is asserted on its defined properties (DeepSeek P4-09, verified by Opus) |
| Pipeline | basecurve | port: commit 73/74 exact (+1 undefined), pixels 55/74 exact; fusion residual ≤512 ulp (max_abs 2.4e-7), traced to the oracle build's instruction schedule; **gate 2 open**, queued for Grok (DeepSeek P4-10) |
| Pipeline | colorequal | port (Grok P4-11): commit 18/18 exact **only via compiled darktable C + OpenMP** (native Rust is 1 ulp off in a LUT); pixels 0/18 exact (max_abs ≤ 1.9e-6). **Decision (Opus, ADR-002):** the compiled-C path becomes a test-only reference; the shipping path is native Rust within a measured perceptual tolerance, and the bit-exact reference test stays. Pixel residual open |
| Pipeline | the rest of the default pipe | inventory and suggested order: `docs/tasks/P3-04-inventory.md` |
| Semantic / edit / UI | lx-semantic, lx-app | Rust already |
| Display encode | Rec.2020 → sRGB | Rust (`lx-app/display.rs`); ICC via lcms2 later |
| ChromaScope | analysis (hue/chroma, harmony, advice, skin) | Python; `lx-chroma` port after the inventory |
| Decode | LibRaw/rawspeed via darktable | rawler evaluation later (P1-02 matrix) |

## Agent roster and routing (owner, 2026-12-14: Sol replaces Sonnet; DeepSeek V4.1 Flash added)
Three subscriptions:
- **Claude**: this Opus session, plus Haiku subagents.
- **ChatGPT via Codex CLI**: Sol, Luna, Terra, Astra. Each call carries about 19k tokens of fixed overhead, and the
  sandbox cannot run cargo or Python.
- **Cursor CLI**: Grok and DeepSeek. These run on the host with cargo, Python and the built binaries.

| Agent | Mechanism | Use for |
|---|---|---|
| Opus | this session | specs, architecture, tolerance decisions, spot-check review, integration, commits |
| **Sol** (GPT-6.2 Sol) | `codex exec -m gpt-6.2-sol` | source dossiers and dossier review, independent numerics verification, UI/integration slices (formerly Sonnet) |
| **Luna** (GPT-6 Luna) | `codex exec -m gpt-6-luna` | faithful ports against dossier + fixtures, test harnesses |
| **Terra** (GPT-6.1 Terra) | `codex exec -m gpt-6.1-terra ... -i shot.png` | UX review of offscreen screenshots, UI ideation |
| **DeepSeek** V4.1 Flash | `cursor-agent -p --force --model deepseek-v41-flash-1017-low` (`-medium` for edits) | **runs** things: cargo test/bench, harnesses, screenshot generation; digests logs and test output into short reports; mechanical edits from a precise spec (renames, boilerplate, fixture plumbing, doc formatting) |
| **Haiku** | Claude Code Agent, `model: haiku` | repo intelligence: inventories, LOC counts, call-site maps, reading many files to answer one question |
| Grok 4.7 | `cursor-agent -p --force --model grok-4.7-high` | native/bridge C work, disassembly-level parity, optimisation |
| Astra | `codex exec -m gpt-6.2-astra` | escalation only, after repeated substantive disagreement |

### Routing rules (token efficiency)
1. **Cheapest capable model first.** Escalate only on a measured failure, not on a guess:
   DeepSeek or Haiku → Luna → Sol → Grok → Astra.
2. **Opus context is the scarcest resource:**
   - Opus does not read raw logs, test output, or large sources;
   - DeepSeek (execution output) or Haiku (repo reading) digests them into fewer than about 40 lines first;
   - Opus reads result summaries and spot-checks the claims that drive decisions.
3. **Batch Codex work.** A Codex call costs about 19k tokens before it starts, so give one task file per coherent unit of
   work, never one-liners.
4. **Split by environment:**
   - Codex agents write code and docs;
   - a DeepSeek run then builds, tests and reports;
   - anything that needs to execute binaries (oracle runs, benches, screenshots) goes to DeepSeek or Grok, not Codex.
5. **Implementer ≠ verifier:**
   - a Luna or Grok port is reviewed by Sol or Opus;
   - DeepSeek's test runs are evidence, not review.
6. **Blind ports must be iterated by an agent that can run things.** Luna cannot run cargo, so its first pass on a
   module with non-trivial commit maths is blind. The sigmoid port, for example, had 51/56 commit values wrong and a
   harness that never ran. Once DeepSeek has measured a structural mismatch, the iteration to parity goes to Grok
   (host execution plus disassembly), not to another blind Luna round. Simple modules (exposure) still go to Luna
   alone.
7. **Decompose big jobs by tier** (owner, 2026-12-14):
   - **Haiku** extracts facts (source maps, layouts, call graphs);
   - **Luna** drafts the simpler modules' dossiers and fixture plans;
   - **Sol** takes only the hard numerics and reviews Luna's work;
   - **DeepSeek** captures and runs.

   Batch **within** a tier, one Codex call per tier per wave, never one huge call that makes the most expensive agent
   do mechanical work. Example: `docs/tasks/P4-07-raw-side-breakdown.md`.
8. **Visual judgement goes to Terra, not Opus** (2026-12-14).
   - **Screenshot review:** Terra reviews every UI screenshot set against `DEVELOP-UI.md` and principle 7, and returns a
     short verdict. Opus reads the verdict, and a screenshot only when one is flagged.
   - **Presence checks** ("did it render, is the element there") go to a Haiku subagent reading the image, which is
     cheap and costs no Codex quota.
   - **Image-quality and artistic scoring** (ADR-002) also goes to Terra. **DeepSeek prepares compact, blind, labelled
     crop sheets**, never full frames, so each review stays cheap.
   - Terra shares the Codex quota with Sol and Luna, so it never takes text or numerics work.
9. **Reasoning effort is matched to the task:** DeepSeek `low` for run-and-report, `medium` for edits; Grok `high` only
   for native/numerics; Sol/Luna at default.

Sonnet is no longer used.

## When a subscription hits its limit
The ChatGPT/Codex usage limit was first hit on 2026-12-14 (reset 18:41). **Never buy credits.** Re-route instead:

| Codex agent | Fallback | Notes |
|---|---|---|
| Sol | Grok (Cursor) | Grok can build and test, so it finishes the work itself |
| Luna | DeepSeek `-medium` (Cursor), or Grok for numerics | |
| Terra | a Haiku subagent reading the screenshots, or wait for the reset | the visual judgement is weaker |

An unfinished Codex task leaves partial edits and no result file. The fallback agent must first inventory what exists
(`git status`, the spec) and then finish it.

## Agent environment notes
- Codex sandboxes (Luna, Sol, Terra) cannot see cargo or Python. After each Codex implementation task, a DeepSeek run
  builds and tests the result.
- **DeepSeek in non-interactive mode can stop to ask** ("say go") or switch language. Every DeepSeek prompt must say
  "Write and reply only in English. Do not ask for confirmation; you are authorised; implement now."
- Cursor agents run in PowerShell. Prepend `$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"` for cargo.

**Routing lesson (2026-12-15):** Luna's source dossiers came back too thin twice in a row: P4-32 at about 3 KB and
P4-46 at about 5 KB, with invalid fixture JSON. Each needed a full Sol pass anyway. **From P4-48, dossiers go straight
to Sol.** Luna keeps the faithful-port and test-harness work, where it has been reliable with a DeepSeek runner.

**Cursor limits (2026-12-15).** When DeepSeek and Grok are both at their usage limits:
- **In-flight Cursor runs** are left to stop on their own. Their partial work stays in the tree, uncommitted, until Opus
  reviews it. Nothing is killed.
- **Codex** (Sol, Luna) takes the reading and writing work: dossiers and plans to Sol; port code to Luna. The Codex
  sandbox cannot run cargo.
- **A Haiku subagent is the host runner:** it builds, runs the tests and benchmarks, and reports pass counts and
  residuals. It never edits source. Codex then iterates on that report. Haiku shares the Claude plan with Opus, so
  runner prompts stay short and output-only.
- **No new Cursor launches** until the owner says the limits have reset. Grok's and DeepSeek's queued tasks (P4-54,
  P4-55, the P4-51 GPU twin) wait.

**Update (2026-12-15): Codex can run cargo.** A Luna probe built and tested `ports/lx-op-sigmoid` inside the
workspace-write sandbox (cargo/rustc 1.100.1, `--offline`). The "no cargo in the Codex sandbox" note is obsolete.
**Cursor is out until 2026-12-22.** Until then:
- **Sol takes Grok's role:** hard numerics, shipped-object transcription and GPU twins (GPU access in the sandbox is to
  be confirmed on the first twin run).
- **Luna takes DeepSeek's role:** faithful ports, captures and speed work, iterating with its own test runs.
- **Opus** re-runs the gates before every commit.
- **The stalled Cursor runs** (P4-44, P4-48, P4-51, P4-53) were stopped. Their partial work stays in the tree for the
  Codex continuation.

**Owner rule (2026-12-15): Sol never runs above medium reasoning effort.** `~/.codex/config.toml` defaults to
`model_reasoning_effort = "medium"`. Every Codex launch also passes `-c model_reasoning_effort=medium` explicitly, so a
config change cannot raise it.

**Routing lesson (2026-12-15, P4-59/P4-60):** Luna at medium effort stops after the first easy half of multi-step
tasks: it skipped the shipped-side driver and the capture. **Give Luna single-step tasks** (one capture, one speed
pass, or one runner job). Multi-step closure work (capture, then port, then transcribe) goes to Sol at medium.

**Owner rule (2026-12-15): serial work.** After the Live wheel and ChromaScope priority, there is one module in flight
at a time, until parity. No parallel agent launches across modules. See `docs/PORT-FOCUS.md`.

## Cost-aware routing v2 (owner, 2026-12-19)
**The owner's direction:** Sol is over-used. Break tasks down further and use Haiku, Luna and Terra properly.

**Measured and published cost (2026-12; secondary sources, so verify on OpenAI's pricing page before relying on exact
numbers):**

| Codex model | API $/M in/out | Plus messages per 5 h (official page) | Credits per message (legacy card) | Use for |
|---|---|---|---|---|
| gpt-6-luna | 0.10 / 0.50 | 350–3,000 | ~1 | **default worker**: one-step ports, captures, harness code, test runs, speed passes |
| gpt-6.1-terra | 1.00 / 5.00 | ~35–285 (unofficial) | n/a | visual judgement; mid-difficulty code where Luna failed once |
| gpt-6.2-sol | 2.00 / 10.00 | 15–150 (gpt-6-sol row) | ~5 (gpt-6-sol) | **only** shipped-object lowering analysis and decisions Luna and Terra cannot make; medium effort maximum, low by default |
| gpt-6.3/6.2 Astra | 8 / 40 | n/a | n/a | never |
| gpt-5.6-* | n/a | 5.6 Luna 250–2,000 | n/a | no: 5.6 Sol and Terra retire on 2026-12-23, and 6 Luna beats 5.6 Luna |

Luna is about 20× cheaper per token than Sol and gets about 20× the Plus message allowance. Terra is about half of Sol.

**Rules:**
1. **One step per launch.** For example: "write the capture bin and run it", "fix departure #2 and report the
   residual", "re-gate the twin". Each step has one acceptance check that Opus or Haiku verifies before the next.
2. **The default worker is Luna at medium effort** (low for mechanical edits). Escalate to Terra after one Luna failure
   on the same step, and to Sol only for evidence-heavy numerics (disassembly, GIMPLE, ablations) or after a Terra
   failure.
3. **Haiku (Claude) does the cheap reading and running:** inventories, finding a file:line, running test suites and
   benchmarks, summarising logs, checking screenshots against a spec list. Its prompts stay short and its output short.
4. **Sonnet (Claude) does focused UI work in lx-app** when the owner asks, or when a step needs fast iteration with
   screenshots.
5. **Opus writes the step specs, verifies by re-running the gate, commits,** and never reads raw logs.
6. **Effort:** every Codex launch passes `-c model_reasoning_effort=low|medium` (never high).
7. **Record the model per step** in the task result, so cost per module can be reviewed.

### Token efficiency, measured from our own runs (2026-12-19)
"Tokens used" per Codex run, from `docs/tasks/*.log`:

| Model (effort) | Runs | Median tokens | Mean | Approx. cost per median run* |
|---|---:|---:|---:|---:|
| Luna (medium) | 19 | 69,520 | 74,207 | ~$0.01–0.03 |
| Terra (medium; one at high) | 5 | 32,243 | 48,635 | ~$0.05–0.25 |
| Sol (medium) | 24 | 195,504 | 206,342 | ~$0.60–1.20 |

\*At the published API rates; most tokens are cached input, so real cost sits at the low end. Codex plan allowances
scale similarly: Luna gets about 20× Sol's messages.

- **A median Sol run costs about 40–60 median Luna runs.**
- **Where Luna fell short was finishing, not tokens.** It stopped after the easy half of multi-step tasks (P4-59,
  P4-60) and wrote thin dossiers (P4-32, P4-46).
- **Owner hypothesis: Luna at high effort is where it pays.** There is no high-effort Luna run on record yet. An A/B
  test is under way: P4-62 step 1 runs at medium, step 2 at **high**. We compare tokens, wall time and whether the
  acceptance check passes first time. The default is set from the result.

### Cursor returns on 2026-12-22
- **DeepSeek V4.1 Flash** (cheap, host execution) takes runner-heavy steps again: captures, test loops, speed passes.
- **Grok** takes evidence-heavy numerics again (shipped-object lowering), in Sol's place.
- Sol then drops to reviews and decisions only.

### Routing v3 (owner-approved, 2026-12-19, after the P4-62 experience)
**The colorbalancergb tally:** 14 steps cost about 1.26 M tokens, roughly 270 k Sol-equivalent (Luna about 960 k,
Terra 149 k, Sol 147 k). That is cheaper in Codex terms than Sol alone. But the Opus round trips per step (Claude usage)
and the elapsed time outweighed the saving, and Luna failed 4 of 5 detective steps.

**From now on:**
- **Investigation (find and fix hidden differences, build trace tooling): one larger job per module.** Sol at medium
  until 2026-12-22, then **Grok**, which does not use Codex quota. The job stops only when the gate passes or a decision
  is needed.
- **Luna at high, for well-specified mechanical work only:** captures, gate tests, thread invariance, GPU twin
  re-gates, speed passes and doc updates. Batch these into as few launches as possible.
- **Terra:** visual checks, and a second opinion when an investigation stalls.
- **Haiku:** cheap reading and runs.
- **Opus:** writes fewer, larger specs; verifies each by re-running the gate; commits.

**Routing note (2026-12-19, P4-65):** Luna at high did Filmic threading well (two jobs) but produced no code on the
GPU twin twice (about 128k tokens on the second try), so new multi-pass GPU twins go to Sol at medium (Grok after
2026-12-22), with Luna kept for re-gates and timing.
