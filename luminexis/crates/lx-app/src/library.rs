//! Library navigation and viewport. Decisions are owned by lx-library.
use lx_library::{Catalogue, CullCommand, Culler, Flag, Photo, PhotoId, Result};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum View {
    #[default]
    River,
    Colour,
    Grid,
    Lanes,
}

pub struct LibraryModel {
    pub catalogue: Catalogue,
    pub culler: Culler,
    pub selection: lx_library::Selection,
    pub chips: Vec<lx_library::Chip>,
    pub sort: lx_library::Sort,
    pub index: lx_library::FilterIndex,
    pub view: View,
    pub active: bool,
    pub zoom: usize,
    pub expanded: Option<PhotoId>,
    pub order: Vec<PhotoId>,
    pub photos: HashMap<PhotoId, Photo>,
    pub centre: usize,
    pub filter: usize,
    pub summary_revision: u64,
    pub(crate) locations_revision: u64,
    hashes: HashMap<[u8; 32], Vec<PhotoId>>,
    decks: HashMap<PhotoId, Vec<PhotoId>>,
    colour_cells: std::cell::RefCell<Option<(u64, Vec<Tile>)>>,
    pan_remainder: f32,
}

#[derive(Debug, Clone)]
pub struct Tile {
    pub id: PhotoId,
    pub x: f32,
    pub y: f32,
    pub count: usize,
    pub stack: bool,
}

pub(crate) struct LibrarySnapshot {
    index: lx_library::FilterIndex,
    photos: HashMap<PhotoId, Photo>,
    hashes: HashMap<[u8; 32], Vec<PhotoId>>,
    decks: HashMap<PhotoId, Vec<PhotoId>>,
}

impl LibrarySnapshot {
    pub(crate) fn load(catalogue: &Catalogue) -> Result<Self> {
        let mut snapshot = Self {
            index: lx_library::FilterIndex::load(catalogue)?,
            photos: HashMap::new(),
            hashes: HashMap::new(),
            decks: HashMap::new(),
        };
        let photos = catalogue.photos()?;
        snapshot.photos.reserve(photos.len());
        snapshot.hashes.reserve(photos.len());
        for photo in photos {
            let id = photo.id;
            snapshot.hashes.entry(*photo.file.hash.as_bytes()).or_default().push(id);
            if let Some(burst) = photo.burst {
                snapshot.decks.entry(burst).or_default().push(id);
            }
            snapshot.photos.insert(id, photo);
        }
        Ok(snapshot)
    }
}

impl LibraryModel {
    pub fn new(catalogue: Catalogue) -> Result<Self> {
        let mut model = Self {
            catalogue,
            culler: Culler::default(),
            selection: Default::default(),
            chips: Vec::new(),
            sort: Default::default(),
            index: Default::default(),
            view: View::River,
            active: false,
            zoom: 48,
            expanded: None,
            order: Vec::new(),
            photos: HashMap::new(),
            centre: 0,
            filter: 0,
            summary_revision: 0,
            locations_revision: 0,
            hashes: HashMap::new(),
            decks: HashMap::new(),
            colour_cells: Default::default(),
            pan_remainder: 0.,
        };
        model.reload()?;
        if let Some(filter) = model.catalogue.recent_filters()?.first().cloned() {
            model.apply_saved(&filter)?;
        }
        Ok(model)
    }
    pub fn reload(&mut self) -> Result<()> {
        self.apply_snapshot(LibrarySnapshot::load(&self.catalogue)?)
    }
    pub(crate) fn apply_snapshot(&mut self, snapshot: LibrarySnapshot) -> Result<()> {
        self.index = snapshot.index;
        self.photos = snapshot.photos;
        self.hashes = snapshot.hashes;
        self.decks = snapshot.decks;
        self.culler
            .discard_missing(|id| self.photos.contains_key(&id));
        self.locations_revision += 1;
        self.refresh()
    }
    pub(crate) fn refresh(&mut self) -> Result<()> {
        let (order, unrated) = self
            .index
            .order(&self.chips, &self.base_chips()?, self.sort)?;
        self.culler.replace_order(order.clone(), unrated);
        self.order = order;
        self.selection.retain_matching(&self.order);
        self.summary_revision += 1;
        self.frame_selection();
        Ok(())
    }
    pub fn frame_selection(&mut self) {
        if let Some(index) = self
            .order
            .iter()
            .position(|id| Some(*id) == self.culler.selected)
        {
            self.centre = index;
        } else {
            self.centre = 0;
        }
        if self.expanded.is_some()
            && (self.selected().and_then(|photo| photo.burst) != self.expanded
                || self.filtered_deck_count() < 2)
        {
            self.expanded = None;
        }
    }
    pub fn select(&mut self, id: PhotoId) {
        self.select_modified(id, false, false);
    }
    pub fn select_modified(&mut self, id: PhotoId, shift: bool, control: bool) {
        self.select_modified_framed(id, shift, control, true);
    }
    /// Pointer selection keeps the current Library window so the tile stays
    /// under the cursor for a double-click.
    pub fn select_pointer(&mut self, id: PhotoId, shift: bool, control: bool) {
        self.select_modified_framed(id, shift, control, false);
    }
    fn select_modified_framed(&mut self, id: PhotoId, shift: bool, control: bool, frame: bool) {
        if shift && self.selection.ids().is_empty() {
            if let Some(anchor) = self.culler.selected {
                self.selection.click(&self.order, anchor, false, false);
            }
        }
        self.selection.click(&self.order, id, shift, control);
        if self.order.contains(&id) {
            self.culler.selected = if self.selection.contains(id) {
                Some(id)
            } else {
                self.order
                    .iter()
                    .find(|id| self.selection.contains(**id))
                    .copied()
            };
            if frame {
                self.frame_selection();
            }
        }
    }
    pub fn scrub(&mut self, fraction: f32) {
        let index =
            (fraction.clamp(0., 1.) * self.order.len().saturating_sub(1) as f32).round() as usize;
        if let Some(id) = self.order.get(index) {
            self.selection.click(&self.order, *id, false, false);
            self.culler.selected = Some(*id);
            self.centre = index;
            if self.expanded.is_some() {
                self.frame_selection();
            }
        }
    }
    pub fn pan(&mut self, fraction: f32) {
        let span = if self.view == View::River {
            self.zoom
        } else {
            30
        };
        self.pan_remainder += fraction * span as f32;
        let step = self.pan_remainder.trunc();
        self.pan_remainder -= step;
        let index = (self.centre as f32 + step).max(0.) as usize;
        if let Some(id) = self
            .order
            .get(index.min(self.order.len().saturating_sub(1)))
        {
            self.select(*id);
        }
    }
    pub fn base_chips(&self) -> Result<Vec<lx_library::Chip>> {
        lx_library::Chip::parse(match self.filter {
            1 => "rating:0 flag:none",
            2 => "flag:pick",
            3 => "rating>=3",
            4 => "flag:reject",
            _ => "",
        })
    }
    pub fn set_filter(&mut self, filter: usize) -> Result<()> {
        self.filter = filter;
        self.refresh()?;
        self.remember_filter()
    }
    pub fn query_text(&self) -> String {
        self.chips
            .iter()
            .map(lx_library::Chip::term)
            .collect::<Vec<_>>()
            .join(" ")
    }
    pub fn snapshot_filter(&self) -> lx_library::SavedFilter {
        lx_library::SavedFilter {
            query: self.query_text(),
            decision: self.filter as u8,
            sort: format!("{:?}", self.sort).to_lowercase(),
            view: Some(format!("{:?}", self.view).to_lowercase()),
        }
    }
    pub fn remember_filter(&self) -> Result<()> {
        self.catalogue.remember_filter(&self.snapshot_filter())
    }
    pub fn apply_saved(&mut self, state: &lx_library::SavedFilter) -> Result<()> {
        self.chips = lx_library::Chip::parse(&state.query)?;
        self.filter = state.decision as usize;
        self.sort = match state.sort.as_str() {
            "newest" => lx_library::Sort::Newest,
            "rating" => lx_library::Sort::Rating,
            "path" => lx_library::Sort::Path,
            _ => lx_library::Sort::Capture,
        };
        self.view = match state.view.as_deref() {
            Some("colour") => View::Colour,
            Some("grid") => View::Grid,
            Some("lanes") => View::Lanes,
            _ => View::River,
        };
        self.refresh()
    }
    pub fn preview_search(&mut self, text: &str) -> Result<()> {
        self.chips = lx_library::Chip::parse(text)?;
        self.refresh()
    }
    pub fn search(&mut self, text: &str) -> Result<()> {
        self.preview_search(text)?;
        self.remember_filter()
    }
    pub fn toggle_chip(&mut self, term: &str, negated: bool) -> Result<()> {
        let mut chip = lx_library::Chip::parse(term)?
            .into_iter()
            .next()
            .ok_or("Missing filter term")?;
        chip.negated = negated;
        if let Some(i) = self.chips.iter().position(|c| {
            c.facet == chip.facet && c.comparison == chip.comparison && c.value == chip.value
        }) {
            if self.chips[i].negated == negated {
                self.chips.remove(i);
            } else {
                self.chips[i].negated = negated;
            }
        } else {
            self.chips.push(chip);
        }
        self.refresh()?;
        self.remember_filter()
    }
    pub fn date_range(&mut self, a: f32, b: f32) -> Result<()> {
        let date = |fraction: f32| -> Option<String> {
            let i = (fraction.clamp(0., 1.) * self.order.len().saturating_sub(1) as f32).round()
                as usize;
            let us = self
                .photos
                .get(self.order.get(i)?)?
                .file
                .metadata
                .capture_us?;
            Some(
                chrono::DateTime::from_timestamp_micros(us)?
                    .format("%Y-%m-%d")
                    .to_string(),
            )
        };
        let (Some(a), Some(b)) = (date(a.min(b)), date(a.max(b))) else {
            return Ok(());
        };
        let (start, end) = if a <= b { (a, b) } else { (b, a) };
        let mut chips = lx_library::Chip::parse(&format!("date:{start}..{end}"))?;
        self.chips.retain(|c| c.facet != lx_library::Facet::Date);
        self.chips.append(&mut chips);
        self.refresh()?;
        self.remember_filter()
    }
    #[cfg(feature = "map-workspace")]
    pub(crate) fn map_selection(&mut self, cell: Option<lx_library::MapCell>) -> Result<()> {
        self.chips.retain(|chip| chip.facet != lx_library::Facet::Location);
        self.chips.extend(cell.map(lx_library::MapCell::chip));
        self.refresh()?;
        if cell.is_some() {
            self.selection.all(&self.order);
        }
        self.remember_filter()
    }
    #[cfg(feature = "map-workspace")]
    pub(crate) fn set_locations(&mut self, updates: &[(PhotoId, Option<lx_library::Coordinate>)]) -> Result<()> {
        self.catalogue.set_locations(updates)?;
        for &(id, gps) in updates {
            if let Some(photo) = self.photos.get_mut(&id) {
                photo.file.metadata.gps = gps;
                photo.gps_override = true;
            }
            self.index.update_location(id, gps);
        }
        self.locations_revision += 1;
        self.refresh()
    }
    pub fn sort_by(&mut self, index: i32) -> Result<()> {
        self.sort = match index {
            1 => lx_library::Sort::Newest,
            2 => lx_library::Sort::Path,
            3 => lx_library::Sort::Rating,
            _ => lx_library::Sort::Capture,
        };
        self.refresh()?;
        self.remember_filter()
    }
    pub fn selected(&self) -> Option<&Photo> {
        self.culler.selected.and_then(|id| self.photos.get(&id))
    }

    /// Read the same indexed signatures used by Color Constellation, in
    /// capture order and independently of the Library's current filters.
    pub(crate) fn color_session(&self, path: &std::path::Path) -> Vec<&Photo> {
        let Some(session) = self.photos.values().find(|p| p.file.path == path)
            .and_then(|p| p.session)
        else {
            return Vec::new();
        };
        let mut photos: Vec<_> = self.photos.values()
            .filter(|p| p.present && p.session == Some(session))
            .collect();
        photos.sort_by_key(|p| (p.file.metadata.capture_us, p.id));
        photos
    }
    pub fn deck(&self) -> Vec<PhotoId> {
        self.selected()
            .and_then(|photo| photo.burst)
            .map(|burst| self.deck_members(burst).to_vec())
            .unwrap_or_default()
    }
    pub fn deck_members(&self, burst: PhotoId) -> &[PhotoId] {
        self.decks
            .get(&burst)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }
    pub fn filtered_deck_count(&self) -> usize {
        let Some(burst) = self.selected().and_then(|p| p.burst) else {
            return 0;
        };
        if !matches!(
            self.sort,
            lx_library::Sort::Capture | lx_library::Sort::Newest
        ) {
            return self
                .deck_members(burst)
                .iter()
                .filter(|id| self.order.contains(id))
                .count();
        }
        // The catalogue's capture order makes a burst contiguous after filtering.
        let same = |id: &&PhotoId| self.photos[*id].burst == Some(burst);
        1 + self.order[..self.centre]
            .iter()
            .rev()
            .take_while(same)
            .count()
            + self.order[self.centre.saturating_add(1).min(self.order.len())..]
                .iter()
                .take_while(same)
                .count()
    }
    pub fn toggle_deck(&mut self) {
        let burst = self.selected().and_then(|p| p.burst);
        self.expanded = if self.expanded == burst || self.filtered_deck_count() < 2 {
            None
        } else {
            burst
        };
        if self.expanded.is_some() {
            self.view = View::River;
        }
    }
    pub fn key(&mut self, key: &str) -> Result<bool> {
        let key = key.to_ascii_lowercase();
        if let Some(key) = key.strip_prefix("alt:") {
            let term = match key {
                "1" | "2" | "3" | "4" | "5" => format!("rating>={key}"),
                "p" => "flag:pick".into(),
                "x" => "flag:reject".into(),
                "u" => "flag:none".into(),
                "6" => "label:red".into(),
                "7" => "label:yellow".into(),
                "8" => "label:green".into(),
                "9" => "label:blue".into(),
                _ => return Ok(false),
            };
            self.toggle_chip(&term, false)?;
            return Ok(true);
        }
        if key == "select-all" {
            self.selection.all(&self.order);
            return Ok(true);
        }
        if matches!(key.as_str(), "range-next" | "range-previous") {
            let index = if key == "range-next" {
                self.centre.saturating_add(1)
            } else {
                self.centre.saturating_sub(1)
            };
            if let Some(id) = self.order.get(index).copied() {
                self.select_modified(id, true, false);
            }
            return Ok(true);
        }
        let command = match key.as_str() {
            "0" | "1" | "2" | "3" | "4" | "5" => CullCommand::Rate(key.parse().unwrap()),
            "p" => CullCommand::Flag(Flag::Pick),
            "x" => CullCommand::Flag(Flag::Reject),
            "u" => CullCommand::Flag(Flag::None),
            "6" | "7" | "8" | "9" => CullCommand::Label(Some(
                ["red", "yellow", "green", "blue"][key.parse::<usize>().unwrap() - 6].into(),
            )),
            ";" => CullCommand::Label(None),
            "v" => CullCommand::Label(Some("purple".into())),
            "next" => CullCommand::Next,
            "previous" => CullCommand::Previous,
            "n" => CullCommand::NextUnrated,
            "[" => CullCommand::Undo,
            "]" => CullCommand::Redo,
            _ => {
                match key.as_str() {
                    "r" => self.view = View::River,
                    "c" | "g" | "l" => {
                        self.expanded = None;
                        self.view = match key.as_str() {
                            "c" => View::Colour,
                            "g" => View::Grid,
                            _ => View::Lanes,
                        };
                    }
                    " " => self.toggle_deck(),
                    "escape" => self.expanded = None,
                    "+" | "=" => self.zoom = (self.zoom / 2).max(6),
                    "-" => self.zoom = (self.zoom * 2).min(self.order.len().max(6)),
                    "z" => self.zoom = self.order.len().max(6),
                    "home" => self.scrub(0.),
                    "end" => self.scrub(1.),
                    "next-session" | "previous-session" => {
                        let session = self.selected().and_then(|p| p.session);
                        let candidate = if key == "next-session" {
                            self.order
                                .iter()
                                .skip(self.centre + 1)
                                .find(|id| self.photos[id].session != session)
                        } else {
                            self.order
                                .iter()
                                .take(self.centre)
                                .rev()
                                .find(|id| self.photos[id].session != session)
                        }
                        .copied();
                        if let Some(id) = candidate {
                            self.select(id);
                        }
                    }
                    _ => return Ok(false),
                }
                return Ok(true);
            }
        };
        let navigation = matches!(
            command,
            CullCommand::Next | CullCommand::Previous | CullCommand::NextUnrated
        );
        let batch = !navigation
            && !matches!(command, CullCommand::Undo | CullCommand::Redo)
            && self.selection.ids().len() > 1;
        if batch {
            let mut ids: Vec<_> = self.selection.ids().iter().copied().collect();
            ids.sort_unstable();
            self.culler.execute_batch(&self.catalogue, &ids, &command)?;
        } else {
            self.culler
                .execute_indexed(&self.catalogue, command, false)?;
        }
        if navigation {
            self.selection.clear();
            if let Some(id) = self.culler.selected {
                self.selection.click(&self.order, id, false, false);
            }
        }
        if !navigation {
            for &id in self.culler.changed_ids() {
                if let Some(photo) = self.photos.get_mut(&id) {
                    photo.decision = self.catalogue.decision(id)?;
                    self.index.update_decision(id, &photo.decision);
                }
            }
            self.refresh()?;
        }
        self.frame_selection();
        Ok(true)
    }
    pub(crate) fn apply_signature(&mut self, thumbnail: &lx_library::Thumbnail) {
        if let Some(ids) = self.hashes.get(thumbnail.hash.as_bytes()) {
            for id in ids {
                if let Some(photo) = self.photos.get_mut(id) {
                    if photo.colour != Some(thumbnail.colour) {
                        photo.colour = Some(thumbnail.colour);
                        self.index.colour_known(*id);
                        self.summary_revision += 1;
                    }
                }
            }
        }
    }
    /// Bounded visible representatives, with counts for zoomed-out clusters.
    pub fn tiles(&self) -> Vec<Tile> {
        let len = self.order.len();
        if self.view == View::Colour {
            let mut cache = self.colour_cells.borrow_mut();
            if cache.as_ref().map(|(revision, _)| *revision) != Some(self.summary_revision) {
                let mut cells = std::collections::BTreeMap::<(i32, i32), (PhotoId, usize)>::new();
                for id in &self.order {
                    let entry = cells
                        .entry(colour_cell(&self.photos[id]))
                        .or_insert((*id, 0));
                    entry.1 += 1;
                }
                let tiles = cells
                    .into_iter()
                    .map(|((x, y), (id, count))| Tile {
                        id,
                        x: (x as f32 + 0.25) / 12.,
                        y: (y as f32 + 0.25) / 6.,
                        count,
                        stack: false,
                    })
                    .collect();
                *cache = Some((self.summary_revision, tiles));
            }
            let mut tiles = cache.as_ref().unwrap().1.clone();
            if let Some(selected) = self.culler.selected {
                let cell = colour_cell(&self.photos[&selected]);
                if let Some(tile) = tiles
                    .iter_mut()
                    .find(|tile| colour_cell(&self.photos[&tile.id]) == cell)
                {
                    tile.id = selected;
                }
            }
            return tiles;
        }
        if self.view == View::River && self.expanded.is_some() {
            let mut begin = self.centre;
            while begin > 0 && self.photos[&self.order[begin - 1]].burst == self.expanded {
                begin -= 1;
            }
            let mut end = self.centre;
            while end < self.order.len() && self.photos[&self.order[end]].burst == self.expanded {
                end += 1;
            }
            let deck = &self.order[begin..end];
            if self.selected().and_then(|p| p.burst) == self.expanded && deck.len() > 1 {
                let start = deck
                    .iter()
                    .position(|id| Some(*id) == self.culler.selected)
                    .unwrap_or(0)
                    .saturating_sub(4)
                    .min(deck.len().saturating_sub(8));
                let count = deck.len().min(8);
                return deck
                    .iter()
                    .skip(start)
                    .take(count)
                    .enumerate()
                    .map(|(index, id)| Tile {
                        id: *id,
                        x: (index as f32 + 0.5) / count as f32,
                        y: 0.33,
                        count: 1,
                        stack: false,
                    })
                    .collect();
            }
        }
        let span = match self.view {
            View::River => self.zoom,
            _ => 30,
        }
        .min(len);
        let start = self
            .centre
            .saturating_sub(span / 2)
            .min(len.saturating_sub(span));
        let end = start + span;
        let stride = if self.view == View::River {
            span.div_ceil(28).max(1)
        } else {
            1
        };
        let mut tiles = Vec::new();
        let mut lane_positions = [0usize; 3];
        let mut cursor = start;
        while cursor < end {
            let mut next = (cursor + stride).min(end);
            let mut id = self.order[cursor];
            let photo = &self.photos[&id];
            let mut stack = false;
            if self.view == View::River
                && span <= 56
                && photo.burst.is_some()
                && photo.burst != self.expanded
            {
                next = cursor + 1;
                while next < end && self.photos[&self.order[next]].burst == photo.burst {
                    next += 1;
                }
                stack = next - cursor > 1;
            }
            if let Some(selected) = self.culler.selected {
                if self.order[cursor..next].contains(&selected) {
                    id = selected;
                }
            }
            let photo = &self.photos[&id];
            let position = tiles.len();
            let (x, y) = match self.view {
                View::River => {
                    let bank = photo.session.unwrap_or(0).rem_euclid(2) as f32;
                    let lift = photo.decision.rating as f32 * 0.075
                        + match photo.decision.flag {
                            Flag::Pick => 0.08,
                            Flag::Reject => -0.16,
                            _ => 0.,
                        };
                    (
                        (cursor - start) as f32 / span.max(1) as f32,
                        0.52 + bank * 0.08 - lift * 0.75,
                    )
                }
                View::Colour => unreachable!(),
                View::Grid => ((position % 6) as f32 / 6., (position / 6) as f32 / 5.),
                View::Lanes => {
                    let lane = if photo.decision.flag == Flag::Reject {
                        2
                    } else if photo.decision.flag == Flag::Pick || photo.decision.rating > 0 {
                        1
                    } else {
                        0
                    };
                    let lane_position = lane_positions[lane];
                    lane_positions[lane] += 1;
                    (
                        (lane_position % 10) as f32 / 10.,
                        0.08 + lane as f32 * 0.29 + (lane_position / 10) as f32 * 0.085,
                    )
                }
            };
            tiles.push(Tile {
                id,
                x,
                y,
                count: next - cursor,
                stack,
            });
            cursor = next;
        }
        tiles
    }
}

fn colour_cell(photo: &Photo) -> (i32, i32) {
    if let Some([l, a, b]) = photo.colour {
        let x = (0.5 + a * 3.2).clamp(0., 0.999);
        let y = (0.45 - b * 2.8 - (l - 0.5) * 0.6).clamp(0., 0.999);
        ((x * 12.) as i32, (y * 5.) as i32)
    } else {
        (photo.id.rem_euclid(12) as i32, 5)
    }
}
