# LUMINEXIS

LUMINEXIS is a GPL-3.0 RAW photo editor written in Rust. It aims to be native, multithreaded and GPU-accelerated.

- **Image science:** darktable's image science is ported to Rust module by module. Each port is checked against darktable
  running live through a bridge, and swapped into the real pipeline once it matches.
- **Colour intelligence:** ChromaScope's colour intelligence, rewritten in Rust (`lx-chroma`).
- **Interface:** its own Develop interface, "touch the photo, see before you set". Every UI decision must be both
  innovative and intuitive.

Status: early development.

## Where to start reading
- `LUMINEXIS_README.md`: the product specification.
- `docs/ui/DEVELOP-UI.md`: the Develop UI definition.
- `docs/adr/`: architecture decisions; ADR-002 covers the output standard and the efficiency gates.
- `docs/SOURCING.md`: what is ported from darktable, borrowed from GreyCard, or built here.
- `docs/MIGRATION.md`: the Rust migration plan, its status, and how the agents are routed.
- `docs/PORTING.md`: the porting method (source dossier → faithful port → optimisation).
- `docs/THIRD_PARTY.md`: third-party code and its licences.

## Layout
- `luminexis/`: the Cargo workspace:
  - `lx-app`: the Slint UI;
  - `lx-semantic`: controls mapped to native parameters;
  - `lx-dtbridge`: the darktable bridge;
  - `lx-pipe`: live swaps;
  - `lx-chroma`;
  - `lx-core`.
- `ports/`: the Rust ports of darktable modules, with their oracle tests. The fixtures are not included.
- `prototypes/`: HTML UI prototypes.
- `spikes/`, `tools/`: the Phase 0 investigations and oracle tooling.

**Not in this repository:**
- the test RAW corpus;
- the oracle fixtures;
- the darktable source and build tree;
- the bundled runtime.

See `docs/CORPUS.md` for the corpus.

## Licence
GPL-3.0-or-later. See `LICENSE` and `docs/THIRD_PARTY.md`.
