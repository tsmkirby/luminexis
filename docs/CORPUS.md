# Test corpus (read-only fixtures; stored outside the repo)

Location: `C:\Dev\LUMINEXIS_data\corpus\`.
- Each folder has a `manifest.json` with file, camera, mode, licence, source URL and verified SHA-256.
- Fixtures are never modified and never get sidecars beside them; tests hash them before and after.

| Set | Files | Licence | Source |
|---|---|---|---|
| `nikon/` | Nikon D750, D780, D850, Z5, Z6 II, Zf (14-bit) and Z8, Z9 (8-bit high-efficiency compressed): 8 NEF, about 300 MB | CC0-1.0 (checked per file) | raw.pixls.us |
| Phase 0 fixtures | Leica M10 DNG, Canon R6 CR3 | from the owner's earlier session (scratchpad) | — |
| `tests/data` in ChromaScope | astronaut.png (person) | public domain (NASA) | scikit-image |

**Gaps to fill:**
- Fujifilm X-Trans, Sony ARW, OM System ORF, Panasonic RW2 (spec section 11);
- high-ISO, mixed-light and saturated scenes;
- portraits with several skin tones.

Only CC0 or other redistributable files may enter the corpus; raw.pixls.us also hosts CC BY-NC-SA files, so check
the licence of each file.

## Status after P1-02 (2026-12-13)
- **Repaired.** The first download kept `:` in the file names ("(3:2)"), so NTFS stored the data in an alternate data
  stream and left 0-byte stubs. The files are now stored as "(3x2)" and re-verified against the published SHA-256
  (8/8). The stubs were removed. **Never use `:` in fixture names.**
- **Decoding:**
  - rawler 0.8.0 and darktable 5.6.2 both decode 9/10 (all Nikon except the Z8, plus the Leica and Canon).
  - **The Nikon Z8 high-efficiency NEF is unsupported by both.** It is probably TicoRAW-based (unverified). The
    workaround is DNG conversion.
  - The Z9 sample is ordinary compressed, not high-efficiency.
- **Exposure bias:**
  - darktable's hidden +0.5 EV on the Canon is its highlight-preservation compensation, read from the Canon
    makernote `LightingOpt` (0x4018).
  - The Nikon Z9 gets +0.33 EV from `ActiveDLighting`.
  - rawler does not expose these makernote tags.
