# Library features: survey and recommendation

Status: proposal for owner review (research only, no code changed). Date: 2026-12-20.
Scope: filtering and organisation features of the LUMINEXIS Library, surveyed against darktable 5.6.2 and GreyCard 0.14.1.
Method: read the source named in each cell. "dt" paths are under `spikes/s4_dt_build/src/src/`, "gc" paths under
`spikes/s5_greycard/src/` (crates abbreviated), "lx" paths under `luminexis/crates/`. Nothing here was run or measured by
me; performance figures are quoted from `docs/tasks/P6-01-result.md` and `P6-02-result.md`.

## 0. Where LUMINEXIS is today (facts)

- Engine filter (`lx-library/src/culling.rs`, `Filter`): rating min/max, flag, colour label (equality), camera, lens,
  path substring, capture-time from/until, collapse bursts, 4 sorts (capture, newest, path, rating). All terms are ANDed.
  One SQL query returns `Vec<PhotoId>`; no counts, no facets, no OR/NOT.
- The Library UI exposes only five fixed "Decision funnel" buttons (All, Unreviewed, Picked, 3+ stars, Rejected) and a
  150 px filename/path search box (`lx-app/ui/library.slint` lines 112-130; `lx-app/src/library.rs` `set_filter`/`search`).
  Camera, lens, date, label, sort and burst-collapse exist in the engine but have no UI.
- Schema (`lx-library/src/schema.sql`) already stores exposure, aperture, ISO, focal length, width, height, orientation,
  OKLab mean (l,a,b), day/session/burst, plus a `tags` table (`set_tag`/`tags` in `lib.rs`) that no UI or query uses.
  No GPS, no keywords/title/caption, no hierarchy, no collections table, no saved filters.
- Culling keys (`library.rs` `key`): 0-5 rate, P/X/U flag, 6-9 label (red/yellow/green/blue), `;` clear label, N next
  unrated, `[`/`]` undo/redo, Space open deck, R/C/L/G view, F2 Develop. Views: Time River, Colour Constellation,
  Decision lanes, Grid.
- Measured at 50k photos: filter 25-51 ms, grouping 240-480 ms, import 1.5-3.5 s (P6-01/P6-02 results).

## 1. Feature matrix

Legend: Y = present, N = absent, ~ = partial. LX column also says whether the engine has it but the UI does not.

### 1a. Filters and queries

| Feature | darktable 5.6.2 | GreyCard 0.14.1 | LUMINEXIS today |
|---|---|---|---|
| Rating filter (range, plus rejected/unrated buckets) | Y `libs/filters/rating_range.c`, `rating.c` | Y rating chips + `rating>=3` (`gc library/src/filter.rs`) | ~ min/max in engine; UI has "3+ stars" only |
| Pick/reject flag filter | Y (reject is rating -1) | Y `flag:pick` | ~ UI via funnel buttons |
| Colour label filter (multi, AND/OR toggle) | Y `filters/colors.c` (operator toggle) | Y `label:red`, `label!=red` | ~ engine single equality; no UI |
| Capture date/time range | Y `filters/date.c` (range with histogram) | Y `date:2026-09` prefix; no UI date range yet (roadmap) | ~ engine `from_us/until_us`; no UI |
| Other timestamps: import, modified, exported, printed | Y `collection.h` PROP_IMPORT/CHANGE/EXPORT/PRINT_TIMESTAMP | N | N |
| Month / day-of-year facet | Y `PROP_MONTH`, `PROP_DAY` | Y Day chips | N |
| Exposure time | Y `filters/exposure.c` | Y `shutter<1/60` | N (column stored) |
| Aperture | Y `filters/aperture.c` | Y `aperture:1.8` | N (column stored) |
| Focal length | Y `filters/focal.c` | Y `focal<=35` | N (column stored) |
| ISO | Y `filters/iso.c` | Y `iso>=3200` | N (column stored) |
| Exposure bias | Y `filters/exposure_bias.c` | N | N |
| Camera / lens | Y `filters/misc.c` | Y camera/lens chips and terms | ~ engine equality; no UI |
| White balance, flash, exposure program, metering mode | Y `filters/misc.c` | N | N |
| Aspect ratio (portrait/square/landscape) | Y `filters/ratio.c` | N | N (w/h stored) |
| Filename, extension, folder/path | Y `filters/filename.c`, `PROP_FOLDERS` | Y `name:`, `folder:`, `kind:raw` | ~ path substring only |
| Free-text search over metadata, tags, path, camera | Y `filters/search.c` (`PROP_TEXTSEARCH`) | Y bare words match name and keywords | ~ filename/path only |
| Tag / keyword filter | Y `PROP_TAG`, `libs/tagging.c` | Y `keyword:` + chips | N (tags table unused) |
| Title/description/creator/etc. metadata filter | Y `PROP_METADATA` | N | N |
| Geotag filter (has/none, area) | Y `PROP_GEOTAGGING` | N | N |
| History/altered filter | Y `filters/history.c` (basic/auto/altered) | Y `has:versions`, edited marks | N (edits table exists, not queried) |
| Duplicates/versions filter | Y `filters/duplicates.c` | Y `has:versions` | N |
| Group filter (grouped / group id) | Y `PROP_GROUP_ID`, `PROP_GROUPING` | Y stacks | ~ `collapse_bursts` in engine |
| Local copy, module order, module used | Y `filters/local_copy.c`, `module_order.c`, `PROP_MODULE` | N | N (n/a: no local copies) |
| Colour/OKLab-based filter (hue, chroma, lightness) | N | N (colour signature used for burst grouping only) | N, but OKLab mean is stored; unique opportunity |
| Focus/sharpness score filter | N | Y `focus>0.6` (`gc library/src/score.rs`) | N |
| Missing-file filter | N | Y `missing:yes` | ~ `present` flag; no UI |
| File kind (raw/jpeg/tiff) | Y extension filter | Y `kind:` | N |
| Facet counts on every option ("N frames left") | ~ range histograms with counts | Y chips with live counts via GROUP BY (`filter.rs` `Facet`, `facet_counts`) | N |
| Typed query language | N (widget UI only) | Y `camera:"R6" iso>=3200 date:2026-09` | N |

### 1b. Rule combination, saved filters, collections

| Feature | darktable | GreyCard | LUMINEXIS today |
|---|---|---|---|
| Rule combination logic | Y AND / OR / BUT NOT per rule, up to 10 rules (`filtering.c` 1257-1258, 1490-1500; `collection.h` MAX_RULES) | ~ all terms AND; `!=` negation; chip groups OR within a facet | ~ AND only |
| Rules pinned to a top toolbar | Y `libs/tools/filter.c` | Y filter bar chips | N |
| Disable a rule without deleting it | Y rule "off" toggle (`filtering.c` w_off) | N | N |
| Saved filters as presets | Y presets (`filtering.c` 308-342: square, landscape, portrait, imported last 24h/30d, taken last 24h/30d) | Y smart collections (`gc library/src/collections.rs`) | N |
| Recent collections / filters | Y `libs/recentcollect.c` (`recentcollect/max_items`) | Y Recently opened folders (last 10) and back/forward history (`panel/recent.rs`, `visited.rs`) | N |
| Smart collections (named saved query) | Y (collect presets) | Y `<id>.smart.json`, sparkles mark in list | N |
| Manual collections (hand-picked set) | Y via tags/film roll; no plain collections | Y `<id>.json`, content-hash refs | N |
| Film rolls | Y `PROP_FILMROLL` (per import) | N (folders are the unit) | ~ roots; `scan` per root |
| Folder tree browse | Y `PROP_FOLDERS` hierarchy | Y tree with counts and roots | ~ roots listed in catalogue; no tree UI |
| Filter persistence across sessions | Y conf | Y "filter remembered between sessions" | N |
| Multi-level sort | Y up to 10 stacked sorts (`filtering.c` `sort[]`) | Y single sort, either direction, tie-break rules (`gc library/src/order.rs`) | ~ 4 sorts, one level, no UI |

### 1c. Sort orders

| Sort key | darktable (`collection.h` DT_COLLECTION_SORT_*) | GreyCard (`order.rs`) | LUMINEXIS (`culling.rs` Sort) |
|---|---|---|---|
| Capture time | Y | Y | Y (newest-first too) |
| Filename / full path | Y | Y | Y path only |
| Rating | Y | Y | Y |
| Colour label | Y | N | N |
| Import / modified / export / print time | Y | modified (develop-saved) only | N |
| Aspect ratio | Y | N | N |
| Title / description | Y | N | N |
| Group | Y | stack order | N |
| Custom (manual) order | Y | stack order | N |
| Shuffle | Y | N | N |
| Focus score | N | Y | N |
| Colour (hue/chroma/lightness of OKLab mean) | N | N | N (opportunity) |

### 1d. Organisation: ratings, labels, tags, metadata

| Feature | darktable | GreyCard | LUMINEXIS today |
|---|---|---|---|
| Star rating 0-5 | Y `libs/tools/ratings.c` | Y keys 1-5/0 | Y |
| Pick/reject flag | Y reject | Y P/X/U | Y |
| Colour labels | Y 5 colours `tools/colorlabels.c` | Y 5 (purple menu-only) | ~ 4 (red/yellow/green/blue); no purple |
| Undo/redo of rating changes | Y global undo | Y Ctrl+Z, restores filter-hidden frame | Y `[` `]`, filter-aware |
| Flat tags | Y | Y keywords | ~ DB table, no UI |
| Hierarchical tags (`a|b|c`) | Y `libs/tagging.c` tree, category flag, "include sub-hierarchies" (`collect.c` 2646) | N (flat; suggestions as you type) | N |
| Tag import/export (Lightroom keyword file) | Y `tagging.c` | N | N |
| Keyword autocomplete from library | Y | Y (`panel/words.rs`) | N |
| Metadata editor (title, description, creator, rights, notes) | Y `libs/metadata.c` (configurable fields, visible/private) | Y Title/Caption/Keywords/location (`panel/words.rs`) | N |
| Mixed-value display for multi-select edit | Y "<leave unchanged>" | Y "Mixed", dimmed partial keywords | N |
| Capture-time shift (clock correction) | Y `libs/geotagging.c` date/time offset | Y non-destructive shift field (`panel/time_shift.rs`) | N |
| Geotag from GPX / map view | Y `geotagging.c`, `views/map.c`, `libs/location.c` | N | N |
| EXIF refresh | Y `libs/image.c` | Y re-index | ~ rescan detects modified files |

### 1e. Grouping, stacks, versions, duplicates

| Feature | darktable | GreyCard | LUMINEXIS today |
|---|---|---|---|
| Auto burst detection | N (manual grouping; RAW+JPEG auto-group on import) | Y `bursts.rs` (time + preview signature + focus score; sharpest on top) | Y by time gap under 1 s same camera (`timeline.rs`) |
| Auto bracket detection | N | N (roadmap) | Y exposure steps of 0.3 EV or more |
| Day / session grouping | N (Day facet only) | Day chips | Y day, session (30 min gap) |
| Manual stacks/groups | Y `common/grouping.c`, `image.c` "group/ungroup" | Y stacks `stacks.rs`, Ctrl+G, top frame, order | N |
| Expand/collapse all groups toggle | Y `tools/global_toolbox.c` grouping button | Y stack badge, S key | ~ Space opens one deck |
| RAW+JPEG pairing | Y group on import | Y companion rule `pairs.rs` | N (each file separate) |
| Virtual copies / duplicates (versions) | Y `libs/duplicate.c`, "duplicate virgin" | Y versions in sidecar | ~ `edits` pointers, no versions UI |
| Exact duplicate detection by content hash | N | Y content hash identity | Y BLAKE3 + move detection |
| Burst winner pick by pairs | N | planned (roadmap) | N |

### 1f. Import, selection, batch actions, culling

| Feature | darktable | GreyCard | LUMINEXIS today |
|---|---|---|---|
| Import in place (no move) | Y "add to library" `libs/import.c` | Y roots | Y (read-only scan, never writes) |
| Copy and import with naming rules | Y `import.c` | N | N |
| Camera/tethered import | Y `import.c`, `views/tethering.c` | N | N |
| Mark already-imported files | Y `import.c` | Y index | ~ unchanged detected by size/mtime/hash |
| Import override date, apply metadata/tags/presets on import | Y `import.c` | N | N |
| Folder import with cancel and progress | Y | Y | Y |
| Live folder watch | ~ | Y roadmap (sidecar changes) | deferred (P6-01) |
| Select all / none / invert / untouched / film roll | Y `libs/select.c` | Y Ctrl+A, shift/ctrl click | ~ single selection only |
| Range select, rubber band | Y `views/lighttable.c` | Y | N (single selected id in `Culler`) |
| Copy/paste edit history, selective | Y `libs/copy_history.c` | Y | N (no Library action) |
| Apply style/preset to selection | Y `libs/styles.c` | Y presets | N |
| Export selection | Y `libs/export.c` | Y export queue | N in Library |
| Rotate, delete, remove, move, copy files | Y `libs/image.c` | Y move frames with sidecars (`move_frames.rs`) | N (read-only by rule) |
| Write XMP sidecars | Y `copy_history.c` "write sidecar" | Y optional | Forbidden by LUMINEXIS rule |
| Culling / compare mode (fixed and dynamic) | Y `dtgtk/culling.c` (fixed-N, dynamic, full preview) | Y compare 1/2/4 with V; 1:1 zoom; focus peaking | ~ expanded deck, up to 8 adjacent frames |
| Move-on after rating | Y | Y "Move on" toggle | Y (next navigation via `N`) |
| Next unrated jump | N | N | Y `N`, 3 us at 50k |
| Timeline scrub | Y `libs/tools/timeline.c` | N | Y Time River |
| Map view | Y `views/map.c` | N | N |
| Slideshow / print | Y | N | N |
| Similarity / semantic search | N | planned CLIP-style, local (roadmap) | planned (README), not built |
| People/face grouping | N | planned (roadmap issue 351) | N |
| Colour-based browse | N | N | Y Colour Constellation (grid-binned, no filter hookup) |

## 2. Recommendations for what LUMINEXIS lacks

Priority: P1 = needed in a photographer's daily workflow, P2 = strong value, P3 = later or niche.
"Improved" notes how it should differ from darktable/GreyCard.

| Feature | Verdict | Priority | How / why |
|---|---|---|---|
| Filter UI over the existing engine fields (rating range, flag, label, camera, lens, date range) | Adopt improved | P1 | Engine already supports them. One filter strip with chips that show live counts (GreyCard's facet idea) instead of darktable's rule-per-property popup. |
| Capture-setting filters (ISO, aperture, shutter, focal length) | Adopt improved | P1 | Columns exist. Use darktable's range-with-histogram widget (`filters/iso.c`, `dtgtk_range_select`) but draw it as a small density strip so the photographer sees where their shots cluster. Keyboard: arrow keys nudge range ends. |
| Text search across filename, folder, camera, lens, tags, title | Adopt improved | P1 | Single box. Plain words search everything (dt `search.c`, gc bare words); `field:value` and `iso>=3200` for power users (gc `filter.rs` grammar, refuse unknown fields rather than silently matching nothing). Show chips for parsed terms so the text and the UI stay in sync. |
| AND / OR / NOT between filters | Adopt improved | P1 | Default AND across facets, OR within a facet (multi-select camera, label), per-chip NOT via right-click or `!`. Skip darktable's 10-rule nested list: it is powerful but slow to use (`filtering.c`). Cap at flat groups. |
| Saved filters (smart collections) and recent filters | Adopt | P1 | Named saved filter stored in the catalogue DB (`filters` table). Recent filters: last 10 in an MRU list. dt presets for "last 24 h", "portrait" etc. are a good starter set. |
| Persist last filter between sessions | Adopt | P1 | GreyCard and dt both do. Per-catalogue setting in the DB. |
| Multi-selection (ctrl/shift click, range, select all in filter, invert) | Adopt | P1 | Prerequisite for every batch action. Current `Culler` holds one `selected`. Make rating/flag/label keys act on the selection. |
| Hierarchical keywords and keyword editor with autocomplete | Adopt improved | P1 | Store in catalogue DB (existing `tags` table, add parent path). Improved: type-ahead from library vocabulary, "Mixed" display on multi-select (gc `panel/words.rs`); no tag-tree dialogs like dt. Written nowhere beside the photo. |
| Title/caption/place metadata editor | Adopt | P2 | Catalogue DB only. Mixed-value display from GreyCard. Include read-only camera copyright/artist. |
| Colour label: add purple, label filter UI | Adopt | P1 | Both reference apps have five; LX has four. |
| Burst/stack manual control (stack, unstack, set top, expand all) | Adopt improved | P1 | Auto decks exist. Add manual stack/unstack and "set top" (gc keys Ctrl+G, S). Improved: stacks stored by content hash in catalogue, shown as river decks. Burst "pick best" by pairs (gc roadmap) fits the deck compare. |
| Sharpness/focus score as sort and filter | Adopt | P2 | gc `score.rs` computes from embedded preview. Helps culling bursts; compute from the thumbnail already generated. |
| Sort UI with direction, plus colour and aspect | Adopt improved | P1 | Engine has 4 sorts; expose them. Improved: add "sort by colour (hue then lightness of OKLab mean)" which only LUMINEXIS can do. Skip shuffle, title, description sorts for now. |
| Colour-range filter (hue/chroma/lightness window) | Adopt improved (unique) | P1 | Lasso or drag a region in the Colour Constellation, or pick a hue arc on a mini wheel; the same range appears as a removable chip. Neither dt nor gc has it. OKLab mean already stored. |
| Time-range filter by dragging on the Time River | Adopt improved (unique) | P1 | Selecting a span in the river sets the date range chip. |
| Facet counts and "this would leave 0" dimming | Adopt | P1 | gc `Facet` GROUP BY counts. Requires in-memory index to be instant (section 3). |
| Missing/offline file filter and badge | Adopt | P2 | gc `missing:yes`. `present` is already tracked. |
| File kind filter (raw/jpeg/tiff) | Adopt | P2 | Cheap. |
| Aspect ratio filter | Adopt | P3 | Width/height stored. |
| Folder tree with counts | Adopt | P2 | Browse by root and subfolder; counts live. Also "go to folder" from a photo (gc `go_to_folder`). |
| Manual collections (hand-picked) | Adopt improved | P2 | Catalogue table keyed by photo id plus content hash for move survival (gc references frames by hash, `collections.rs`). Do not mirror them into `.greycard/sets` beside photos. |
| Back/forward history of views | Adopt | P3 | gc `visited.rs`. Cheap and pleasant. |
| Capture-time shift for out-of-sync cameras | Adopt improved | P2 | Stored offset in catalogue; grouping and River use shifted time. Useful for multi-camera shoots; gc design is right. |
| RAW+JPEG pairing | Adopt | P1 | One deck/stack per pair; rule from gc `pairs.rs` (same folder, same stem, case-insensitive). |
| Read existing XMP/IPTC ratings, labels, keywords on import (read only) | Adopt | P1 | Photographers arrive with ratings from the camera or other tools. Read at scan, never write. |
| Culling compare modes (2/4-up, survey) | Adopt improved | P1 | Existing deck window (8 frames) is a start. Add 2/4-up synchronized zoom and pan with 1:1 on one key (gc `V`, Space; dt culling.c fixed/dynamic). Keep full-resolution rendering per project rule. |
| Copy/paste edits, apply preset to selection from Library | Adopt | P2 | Needs multi-select and edit store. Selective paste (dt `copy_history.c`) is a P3 refinement. |
| Export selection from Library | Adopt | P2 | Depends on export module. Output always to a user-chosen folder, never beside originals. |
| Tag import/export (Lightroom keyword file) | Adopt | P3 | dt `tagging.c`. Plain text, easy migration help. |
| Geotag filter, map, GPX apply | Skip for now | P3 | Large UI (dt `map.c`, `geotagging.c` 2000 lines) for a minority of users, and ideation ranked the Atlas last. Do store GPS from EXIF at import so a later map view needs no rescan. |
| Import timestamp / modified / exported filters | Adopt | P3 | "Imported last 24 h" preset is useful; the others rarely. Add `imported_at` column now; cheap. |
| Exposure bias, WB, flash, program, metering filters | Skip | P3 | Rarely used by photographers; text search `flash:fired` can cover it later. |
| Local copy, module order, module-used filters | Skip | n/a | darktable internals with no LUMINEXIS equivalent. |
| History/altered filter ("edited", "not edited") | Adopt | P1 | `edits` table exists. One chip "Edited / Unedited" is a daily need. |
| Camera import / tethering / copy-and-import with naming | Skip in Library, revisit | P3 | Import in place is the policy. A later "copy from card" tool is a separate feature. |
| Delete / move / rename files on disk | Skip | n/a | Violates read-only originals. Offer "Reject" and "Show in Explorer" only. |
| Write XMP sidecars | Skip | n/a | Hard rule. |
| Similarity / semantic phrase search | Adopt later | P3 | Planned opt-in local model. gc roadmap proposes embeddings in the index only, never sidecars, ranked in the filter field: same shape. |
| People/face grouping | Skip for now | P3 | Heavy, privacy-sensitive; revisit after similarity. |
| Slideshow, print | Skip | n/a | Out of Library scope. |
| Shuffle, title, description sorts | Skip | n/a | Low value. |

## 3. Proposed filtering UX

### 3.1 Principles

1. One filter state for the whole Library, shared by Time River, Colour Constellation, Decision lanes and Grid. A view
   never has its own filter (today lanes, grid and river already share `Culler.filter`).
2. Filters are cheap to read and cheap to change: a chip row, not a dialog.
3. Everything has a key. Mouse is optional.
4. Filtered-out photos stay visible as context (see 3.3).

### 3.2 Layout

A single filter strip replaces the current five-button funnel row:

```
[Decision: All|Unreviewed|Picked|3+|Rejected]  [+ Filter]  chips...  [search box]  [Sort v]  [Save]  [N shown / 50,000]
```

- Decision funnel stays as the first control (it is the owner's design and is the stage filter). It is simply a chip
  group with presets; it combines with the rest by AND.
- `+ Filter` opens a typeahead list of facets (Rating, Flag, Label, Camera, Lens, Date, ISO, Aperture, Shutter, Focal
  length, Keyword, Folder, Kind, Edited, Colour, Aspect). Each facet becomes a chip; clicking a chip opens a popover
  with value toggles plus counts (gc "chips show how many frames they would leave", dimmed at zero) or a range strip for
  numeric/date facets (dt `dtgtk_range_select` look, with density histogram).
- Combination rules: different facets AND; values inside one facet OR; right-click or `!` on a chip makes it NOT;
  a chip can be switched off without removing it (dt rule "off" toggle).
- The search box accepts plain words and `field:value`, `iso>=3200`, `date:2026-09` (gc grammar), parses into the same
  chips, and flags an unknown field instead of matching nothing.
- A footer count shows "N shown of M" and, if a view's selection falls outside the filter, says so (gc "hidden by the
  filter" message, with undo restoring the frame).

### 3.3 Interaction with the views

| View | How the filter appears |
|---|---|
| Time River | Matching photos drawn in full; non-matching drawn as faint ticks on the ground line ("ghost" mode) so the shape of the shoot survives; a toggle hides them. Dragging a span on the timeline adds a date chip. Burst decks count only matching members; a deck with 0 matches fades. |
| Colour Constellation | Non-matching cells dim; lasso or hue-arc drag adds a colour-range chip (OKLab window). Selecting a cell sets the filter to that cell's range. |
| Decision lanes | Lanes are the funnel chips made visual; other filters narrow what each lane shows. |
| Grid | Matching only (the fallback view stays fast and plain); ghost not shown. |
| Develop filmstrip | Uses the same filtered order (existing Develop roll uses selected burst). |

Brushing and linking: a selection or lasso in one view highlights the same photos in the others.

### 3.4 Saved filters

- A saved filter is a named, serialised filter state in the catalogue SQLite DB (never beside photos). Fields: name,
  chips, sort, optional view. It is a smart collection: re-evaluated on open.
- Recent filters: last 10 in a menu, automatic. Last-used filter restored at start.
- Starter presets (from dt `filtering.c`): imported last 24 h, last 30 days, taken last 24 h, portrait, landscape, plus
  "Unreviewed from last import", "Picks not edited", "Edited, not exported".
- Manual collections are separate tables of photo ids (with hashes for move survival). A filter can include
  "in collection X" as a chip.

### 3.5 Keyboard

Proposal, to be reconciled with the existing keymap (R/C/L/G views, 0-9 ratings and labels, P/X/U, N, `[`/`]`):

| Key | Action |
|---|---|
| `/` | Focus the search box |
| `F` | Open `+ Filter` typeahead |
| `Shift+1..5` | Toggle "rating at least N" chip |
| `Alt+P`, `Alt+X`, `Alt+U` | Toggle flag chips (avoid clashing with P/X/U that set flags) |
| `Alt+6..9` | Toggle label chips |
| `Esc` in search | Clear text; second `Esc` clears all filters |
| `Ctrl+Shift+F` | Save filter; `Ctrl+Alt+F` list saved and recent |
| `\` | Toggle ghost/hide non-matching in river |
| `Alt+Left/Right` | Back/forward through recent views |

Screen reader: each chip is an accessible button with its facet, value and count.

### 3.6 Speed targets and approach

Targets (proposals, to validate with the existing 50k harness):

| Action | Target at 50k |
|---|---|
| Toggle a rating/flag/label/camera chip (cold) | under 5 ms from key to new order |
| Any chip change including facet counts refresh | under 16 ms (one frame) |
| Typing in search (per key) | under 16 ms, incremental, no DB round trip |
| Date or colour range drag | under 8 ms per move (renders at pointer rate) |
| Saved filter open | under 50 ms |

Current state: `Catalogue::query` runs SQL and returns all ids (25-51 ms at 50k, measured in P6-01/02), which is within one
frame budget only for simple cases and does not give counts. Recommended approach:

- Keep SQLite as the source of truth. Build an in-memory filter index at load (the UI already loads all 50k photo rows,
  410-860 ms in the offscreen tests): column arrays for rating, flag, label, camera id, lens id, capture time, ISO,
  aperture, shutter, focal, OKLab; a lowercase haystack per photo for search; per-value bitsets for categorical
  facets. A filter becomes bitset AND/OR/NOT plus numeric range scans over contiguous arrays, which at 50k is
  microseconds to low milliseconds. Facet counts are popcounts over the same bitsets.
- Update the index incrementally when a decision changes (single bit flips), instead of re-querying (today
  `refresh` re-runs the full query after every rating).
- Only fall back to SQL for rare fields (keywords with hierarchy, folder prefix) and cache results per chip.
- Keep sort order as a permutation array per sort key, precomputed, so changing the sort is a re-index not a re-sort.
- Run counts for non-active facets off the UI thread and show them when ready; never block key response.

## 4. GreyCard: borrow and avoid

GPL-3.0 is compatible with LUMINEXIS (see `docs/phase0/S5-greycard.md`); reuse needs a `docs/THIRD_PARTY.md` entry and
attribution. Bus factor 1 and weekly-changing schemas mean borrowing patterns and small modules, not wholesale code.

| Borrow | Source | Note |
|---|---|---|
| Filter term grammar and parser that refuses unknown fields | `crates/greycard-library/src/filter.rs` | Closest to what LX needs; port the grammar and tests. Translates to SQL and can be adapted to bitset evaluation. |
| Facet chips with live counts via GROUP BY and counts computed through the same expression as the filter | `filter.rs` `Facet`, `facet_counts` in `index.rs` | Guarantees chip count equals result. |
| Sort rule with deterministic tie-breaks and "no value goes last both ways" | `order.rs` | Directly reusable semantics. |
| Burst detection by time plus preview signature plus focus score, sharpest on top | `bursts.rs`, `score.rs` | Improves on LX time-gap-only decks; LX already has OKLab signature to use as the look. |
| RAW+JPEG companion rule | `pairs.rs` | Small, well specified. |
| Stacks UI keys and "act on top of closed stack" rule | `panel/stacks.rs` | Lightroom-compatible keys, familiar to migrating users. |
| Mixed-value multi-select metadata and keyword autocomplete | `panel/words.rs` | UX pattern. |
| Non-destructive time shift stored as a field | `panel/time_shift.rs` | Store in catalogue, not sidecar. |
| Collection references by content hash with path as hint | `collections.rs` | Survives moves; LX already has BLAKE3 identity. |
| Undo that restores a frame the filter hid, and the "hidden by the filter" message | `docs/guide/culling.md` | Matches LX `Culler` undo semantics. |
| Lightbox compare 1/2/4 with synchronized 1:1 zoom | `docs/guide/culling.md` | Pattern only; LX renders through its own wgpu viewport. |
| Hung-network-mount guard (reads on own thread with limit) | `far.rs` | Only if network libraries are supported. |

| Avoid | Why |
|---|---|
| Sidecar `.gcd` files and XMP written beside originals; collections and stacks mirrored into `.greycard/sets/` in photo folders (`carry.rs`) | Violates the LUMINEXIS rule: nothing written beside photos. Store everything in the app catalogue. |
| Move/delete frames on disk (`move_frames.rs`, `delete.rs`) | Originals are read-only. |
| Collections as one JSON file each, with 0.4 s settle at 5,000 collections (roadmap) | Use catalogue tables. |
| 7.8k-line `app.slint` and one `State` object | Keep LX's `lx-app` separation of model and view. |
| Using `ort`/ONNX downloads for similarity or faces by default | Opt-in, disclosed, local only; separate decision. |
| Lightroom-specific wording (labels, keys) in user-facing text where it names another product | Name features generically. |

## 5. darktable: borrow and avoid

| Borrow | Source |
|---|---|
| Numeric/date range selector with histogram background | `libs/filters/*.c` via `dtgtk_range_select` |
| Rule on/off toggle, pin to toolbar | `libs/filtering.c`, `libs/tools/filter.c` |
| Filter presets list (last 24 h, orientation) | `libs/filtering.c` 308-342 |
| Include-sub-hierarchies for tag/folder queries (`|%`) | `libs/collect.c` ~2646 |
| Text search across metadata fields | `libs/filters/search.c` |
| Tag tree with category and path rename, import/export | `libs/tagging.c` |
| Group collapse toggle and group-aware selection rules | `common/grouping.c`, `libs/tools/global_toolbox.c` |
| Culling fixed/dynamic N and full-preview modes | `dtgtk/culling.c` |
| Timeline with range selection by `[` `]` | `libs/tools/timeline.c` |

Avoid: ten-rule nested collection lists and legacy preset ordering (`collection.h` comment about reordering requiring a
legacy preset entry); GTK-bound popups; XMP sidecar writing; film-roll-as-import-batch as the main organisational unit
(LUMINEXIS has day/session/burst and roots); module-specific filters (module order, local copy). darktable is GPL and
already the porting oracle, so only designs, not code, are needed here; the Library is built, not ported (README section 4).

## 6. Suggested build order

1. P1 filter UI on existing engine fields plus in-memory filter index (facet counts, instant toggles, persisted state).
2. P1 multi-select, label purple, edited chip, sort UI, RAW+JPEG pairing, XMP read on import.
3. P1 colour-range filter from the Constellation and date-range drag in the River (the differentiators).
4. P1 hierarchical keywords + editor; saved and recent filters; manual stacks; compare 2/4-up.
5. P2 collections, folder tree, metadata editor, focus score, time shift, batch edit actions.
6. P3 map/geotag (store GPS now), tag import/export, similarity.

## 7. Open questions for the owner

- Ghost non-matching photos in the River by default, or hide? (Recommendation: ghost.)
- Should the Decision funnel remain a separate row (as built) or fold into the chip strip? (Recommendation: first chip group.)
- Keyboard keys for filter toggles: `Alt` combos proposed to avoid collisions with rating/flag/label keys.
- Is reading existing XMP for ratings and keywords on import acceptable under the "no sidecars" rule? (Reading is, writing is not.)

## 8. Owner decisions (2026-12-20)

- **Non-matching photos in the Time River are hidden**, not ghosted. The river closes up around the matches. This is
  the owner's choice, overriding the ghosting recommendation.
- **The decision funnel becomes the first chip group** of the unified filter strip.
- **Existing XMP files are read at import, read-only:** ratings, labels and keywords. Nothing is ever written beside
  originals.
- **Filter toggles use Alt + key** (for example Alt+1..5 for rating, Alt+P/X for flag). The plain keys stay for
  culling.

## 9. Owner requirement (2026-12-20): remove from library, and delete from disk, both batchable

- **Remove from library:** the photo's catalogue record, its decisions and its thumbnails are dropped.
  - The file on disk is untouched.
  - It is undoable within the session, and a rescan or re-import brings the photo back.
- **Delete from disk:** moves the file to the **Recycle Bin / Trash** (recoverable), then removes it from the library.
  - **Shift+Delete** offers permanent deletion behind a stronger confirmation, as Explorer does.
  - The edit history in the app's own store goes with it.
- **Batch:** both actions work on any selection. For example: filter to 1-star, select all, then remove from library
  or delete from disk. This needs the multi-select work.
- **Confirmation:**
  - one dialog naming the count and total size;
  - for disk deletion, the folders affected;
  - default focus on Cancel;
  - keyboard: Delete removes from the library, Ctrl+Delete deletes from disk (to the Bin), Shift+Delete deletes
    permanently.
- **Paired files:** RAW+JPEG pairs and duplicates/versions of the same file are listed in the dialog, with a choice
  to include them.
- **Rule exception:** this is an explicit, user-initiated exception to "originals are never touched". The app never
  deletes or alters a photo on its own. Deletion happens only on this confirmed command, and goes to the Recycle Bin
  by default.
