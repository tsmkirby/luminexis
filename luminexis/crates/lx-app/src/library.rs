//! Library navigation and viewport. Decisions are owned by lx-library.
use lx_library::{Catalogue, CullCommand, Culler, Filter, Flag, Photo, PhotoId, Result};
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
    pub view: View,
    pub active: bool,
    pub zoom: usize,
    pub expanded: Option<PhotoId>,
    pub order: Vec<PhotoId>,
    pub photos: HashMap<PhotoId, Photo>,
    pub centre: usize,
    pub filter: usize,
    pub summary_revision: u64,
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

impl LibraryModel {
    pub fn new(catalogue: Catalogue) -> Result<Self> {
        let mut model = Self {
            catalogue,
            culler: Culler::default(),
            view: View::River,
            active: false,
            zoom: 48,
            expanded: None,
            order: Vec::new(),
            photos: HashMap::new(),
            centre: 0,
            filter: 0,
            summary_revision: 0,
            hashes: HashMap::new(),
            decks: HashMap::new(),
            colour_cells: Default::default(),
            pan_remainder: 0.,
        };
        model.reload()?;
        Ok(model)
    }
    pub fn reload(&mut self) -> Result<()> {
        self.photos.clear();
        self.hashes.clear();
        self.decks.clear();
        for id in self.catalogue.query(&Filter::default())? {
            if let Some(photo) = self.catalogue.photo(id)? {
                self.hashes
                    .entry(*photo.file.hash.as_bytes())
                    .or_default()
                    .push(id);
                if let Some(burst) = photo.burst {
                    self.decks.entry(burst).or_default().push(id);
                }
                self.photos.insert(id, photo);
            }
        }
        self.refresh()
    }
    fn refresh(&mut self) -> Result<()> {
        self.culler.refresh(&self.catalogue)?;
        self.order = self.catalogue.query(&self.culler.filter)?;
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
        if self.order.contains(&id) {
            self.culler.selected = Some(id);
            self.frame_selection();
        }
    }
    pub fn scrub(&mut self, fraction: f32) {
        let index =
            (fraction.clamp(0., 1.) * self.order.len().saturating_sub(1) as f32).round() as usize;
        if let Some(id) = self.order.get(index) {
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
    pub fn set_filter(&mut self, filter: usize) -> Result<()> {
        let search = self.culler.filter.path_contains.clone();
        self.filter = filter;
        self.culler.filter = match filter {
            1 => Filter {
                max_rating: Some(0),
                flag: Some(Flag::None),
                ..Default::default()
            },
            2 => Filter {
                flag: Some(Flag::Pick),
                ..Default::default()
            },
            3 => Filter {
                min_rating: Some(3),
                ..Default::default()
            },
            4 => Filter {
                flag: Some(Flag::Reject),
                ..Default::default()
            },
            _ => Filter::default(),
        };
        self.culler.filter.path_contains = search;
        self.refresh()
    }
    pub fn search(&mut self, text: &str) -> Result<()> {
        self.culler.filter.path_contains =
            (!text.trim().is_empty()).then(|| text.trim().to_owned());
        self.refresh()
    }
    pub fn selected(&self) -> Option<&Photo> {
        self.culler.selected.and_then(|id| self.photos.get(&id))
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
        let command = match key.as_str() {
            "0" | "1" | "2" | "3" | "4" | "5" => CullCommand::Rate(key.parse().unwrap()),
            "p" => CullCommand::Flag(Flag::Pick),
            "x" => CullCommand::Flag(Flag::Reject),
            "u" => CullCommand::Flag(Flag::None),
            "6" | "7" | "8" | "9" => CullCommand::Label(Some(
                ["red", "yellow", "green", "blue"][key.parse::<usize>().unwrap() - 6].into(),
            )),
            ";" => CullCommand::Label(None),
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
        self.culler.execute(&self.catalogue, command)?;
        if !navigation {
            if let Some(id) = self.culler.last_changed() {
                if let Some(photo) = self.photos.get_mut(&id) {
                    photo.decision = self.catalogue.decision(id)?;
                }
            }
            self.order = self.catalogue.query(&self.culler.filter)?;
            self.summary_revision += 1;
        }
        self.frame_selection();
        Ok(true)
    }
    pub fn signature(&mut self, thumbnail: &lx_library::Thumbnail) -> Result<()> {
        self.catalogue.save_signature(thumbnail)?;
        if let Some(ids) = self.hashes.get(thumbnail.hash.as_bytes()) {
            for id in ids {
                if let Some(photo) = self.photos.get_mut(id) {
                    if photo.colour != Some(thumbnail.colour) {
                        photo.colour = Some(thumbnail.colour);
                        self.summary_revision += 1;
                    }
                }
            }
        }
        Ok(())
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
