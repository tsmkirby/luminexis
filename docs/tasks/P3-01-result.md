# P3-01 result: Rust sharpen inside darktable's pixelpipe

Outcome: done. With sharpen swapped, preview and export renders of the Nikon D750 and Leica M10 corpus files are bit-identical to stock on channels 0–2 (alpha bit-diffs were also 0) at 1600 px for four parameter sets, and at full resolution for the default parameters. Swap and unswap take effect on the next render of either image. Originals were unchanged.

## API

C (`luminexis/crates/lx-dtbridge/c/dtbridge.h`):

- `dtb_swap_process(op, fn, user)` replaces that module's CPU `process_plain`. A second call for the same op replaces `fn` and `user` (the previous `user` is not freed). Unknown ops, a null callback, and a full table (32 slots) fail.
- `dtb_unswap_process(op)` restores the original CPU process. It is idempotent if `op` is not swapped. After it returns, `fn` is not called again.
- The callback receives packed float input and output, both ROIs (`x, y, width, height, scale`), `piece->iscale`, `piece->colors`, and `piece->data` with its CRT block size.

Rust (`Engine` in `lx-dtbridge`):

- `swap_process(op, Box<dyn for<'a> Fn(ProcessArgs<'a>) + Send + Sync>)`
- `unswap_process(op)`
- `ProcessArgs` holds `input` / `output` slices, `roi_in` / `roi_out` (`Roi`), `iscale`, `channels`, and `data: &[u8]`.

The callback runs on the thread darktable uses for that piece, with the swap table's reader lock held. It must not call back into `Engine` or `dtb_*`.

`lx-pipe` is the registry. `apply_swap(&engine)` reads `LX_SWAP`: unset or `all` installs every known op, `off` installs none, otherwise a comma-separated list (`sharpen`). Unknown names are an error. Ops that are not selected are unswapped. The only registered op is `sharpen`. The host calls `apply_swap`; the engine does not read `LX_SWAP` itself.

`ports/lx-op-sharpen` gained a non-breaking constructor, `Data::from_committed(radius, amount, threshold)`. `radius` is the value `commit_params` already stored (`2.5 * params.radius`, `sharpen.c:369-378`). `commit` still applies that factor; `from_committed` does not. The live adapter reads `dt_iop_sharpen_data_t` (`sharpen.c:55-58`) as three little-endian f32s and calls `process` with `roi_in.scale` and `piece->iscale`.

## Mechanism

`dtb_swap_process` (`dtbridge.c:951`) saves the module SO's `process_plain` and `commit_params`, then points both at wrappers. New instances copy those pointers at load (`module_api.h:67-70`, and `process_plain` again at `imageop.c:398`), so an export develop created after the swap is born swapped. Instances that already exist (`g_dev.iop` and history items) are patched in place. `default_process` (`imageop.c:188-189`) and tiling (`tiling.c:762`, which calls `module->process`, set to `default_process` at `imageop.c:320-321`) both end in `process_plain`, so one replacement covers the untiled and tiled CPU paths.

OpenCL is forced off for that piece by the flag darktable documents for this purpose. `pixelpipe_hb.h:70` says `process_cl_ready` is set FALSE in `commit_params` to disable `process_cl`. `dt_iop_commit_params` sets the flag TRUE when `process_cl` is non-NULL (`imageop.c:2188-2191`) and then calls `commit_params` (`imageop.c:2214`). The wrapper runs the module's own commit and then clears the flag (`dtbridge.c:892`). The pipe takes the OpenCL path only when `module->process_cl && piece->process_cl_ready` (`pixelpipe_hb.c:2180-2183`). Live pieces are cleared immediately as well, because a preview that does not re-commit would otherwise keep the old flag. `dtb_init` still passes `--disable-opencl`; the flag is what keeps the swapped module on the CPU if that global switch is later removed.

The only mutable global added for this is the swap table (`dtbridge.c:748`, 32 slots, op names up to 19 characters) and its `GRWLock`. Process and commit take the reader lock for the whole call, so `unswap`'s writer lock waits until no callback is in flight. `piece->data`'s size is `_msize` of that CRT block (`dtbridge.c:945`): at least the struct, possibly rounded up. Adapters use a known prefix (12 bytes for sharpen). Swap and unswap flush the preview pipe cache, because the cache key does not include which function ran. Non-float pieces (`bpc` other than 0 or 32) keep the stock CPU process.

`dtbridge.dll` was rebuilt with `build_shim.sh` and copied to `luminexis/runtime/darktable/bin/` (54070 bytes). `dll-manifest.txt` size and `total_bytes` (341986559) were patched. `stage_runtime.ps1` was not run.

## Tests

`cargo test --workspace --exclude lx-app --offline -- --test-threads=1`: all passed (lx-core 2, lx-dtbridge 12, lx-pipe 4, lx-semantic 14). The release live test (`cargo test -p lx-pipe --release --test live -- --nocapture`) also passed, in 21.9 s, and is the source of the hashes and timings below. `ports/lx-op-sharpen` lib tests: 7 passed, including `from_committed_matches_commit`.

Corpus: Nikon D750 NEF and Leica M10 DNG, sharpen added and enabled. Each case renders stock, swaps, renders again, and compares `to_bits` on channels 0–2. Preview is `preview_render(Fit(1600))`; export is `render(Fit(1600))` (fresh export pipe) plus one full-resolution export at the defaults. Alpha was compared and not used as the pass condition; it matched too, so the SHA-256 is of the whole RGBA buffer.

| image | path | radius | amount | threshold | size | rgb bit diffs | alpha bit diffs | sha256 |
|---|---|---:|---:|---:|---|---:|---:|---|
| Nikon D750 | preview and export | 2 | 0.5 | 0.5 | 1600×1069 | 0 | 0 | `964690a4040c7177c08f54f1a3532f017cff1f037aaab5057d88da25ed521d71` |
| Leica M10 | preview and export | 2 | 0.5 | 0.5 | 1600×1066 | 0 | 0 | `8c415cf725e27acc916e3f0f727a45dfe072dd4e958fb3fdcfd0c6990d178d1e` |
| Nikon D750 | preview and export | 4 | 1.5 | 0 | 1600×1069 | 0 | 0 | `f983420707d6f8e1e6529bbbd4a5619d03233fba73477ffd9782909094e7790b` |
| Leica M10 | preview and export | 4 | 1.5 | 0 | 1600×1066 | 0 | 0 | `6bc02b4f4c2ac798278688e962f3f9aed32b99cba4edd1207d7aeddfc8da7f22` |
| Nikon D750 | preview and export | 0.8 | 0.25 | 2 | 1600×1069 | 0 | 0 | `364b08f16d851102a82ba139ef52fbca83194323ca81eed2045f9b642b1b8f1a` |
| Leica M10 | preview and export | 0.8 | 0.25 | 2 | 1600×1066 | 0 | 0 | `f50afb83908359385bafa56ad713dc3481d64cd58bcef6c0196f66e3c555c73d` |
| Nikon D750 | preview and export | 8 | 1 | 0.1 | 1600×1069 | 0 | 0 | `c029b7404d5bfb2ab39cce9b71788a7f4647212707259295fd043d5dc658f246` |
| Leica M10 | preview and export | 8 | 1 | 0.1 | 1600×1066 | 0 | 0 | `d08a6232bba481221955bd7d2003616daf797f75bfa91b4603e54d0f51a0ff41` |
| Nikon D750 | export full | 2 | 0.5 | 0.5 | 6032×4032 | 0 | 0 | `980562b3f51cf458e61666f6df0a2ec18059ec8443e0ce7250d49521282ad742` |
| Leica M10 | export full | 2 | 0.5 | 0.5 | 5976×3984 | 0 | 0 | `a6c8924f4abc36007c4f0a139e234e098029d3793605000cff5e8fc3f7b2db18` |

Preview and export at the same Fit size produced the same hash. The two full-resolution rows are the full-pipe hashes.

Swap/unswap: a sentinel callback that adds 50 to channel 0 changed both images at 800 px, on preview and on export. After unswap, both matched the stock renders captured before the sentinel. Installing the real op again after `LX_SWAP=off` stayed bit-identical to stock.

Originals, hashed before and after, same length, no sidecar, directory listing unchanged:

- Nikon D750: `f90deb2819863f5a6ca9913c255fdd83a94963f4284eb88df9d389da7a6c7665`, 26336302 bytes
- Leica M10: `26be5e06dfb53a2938dab3ca8f06024533a9c0dd0c652938f39eb48bc325f95e`, 34209792 bytes

## Timing

Release build, i9-13900K. Each sample is a fresh `render(Fit(1600))` with sharpen at radius 2, amount 0.5, threshold 0.5, after one warmup. Median of 5. The number is the whole export pipe; the gap is the Rust sharpen (single threaded, plus the trampoline) against stock sharpen.

| image | stock p50 | swapped p50 |
|---|---:|---:|
| Nikon D750 | 181.7 ms | 201.3 ms |
| Leica M10 | 198.6 ms | 237.6 ms |

## Open issues

- `lx-app` does not call `lx_pipe::apply_swap`. Until it does, the app still runs stock sharpen. `LX_SWAP` defaults to `all` only inside that call.
- `data_size` is `_msize` of a CRT `malloc` block. A module that allocates `piece->data` with `dt_alloc_align` or another heap needs a different size source.
- The callback must not re-enter the engine. The pipe thread is inside the call, and the reader lock is held.
- Swap and unswap flush the whole preview cache, not only lines from the swapped module down.
- Only sharpen is registered. A non-float piece, or a sharpen ROI whose input and output sizes differ, is not run through the Rust op (stock process, or a copy-through, respectively). Sharpen's ROI mapping is the identity (`imageop.c:86-92`), and the tested pipes are float.
