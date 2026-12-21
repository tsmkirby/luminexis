use super::*;
use std::collections::{BTreeMap, HashMap};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Facet {
    Rating,
    Flag,
    Label,
    Camera,
    Lens,
    Date,
    Iso,
    Aperture,
    Shutter,
    Focal,
    Kind,
    Edited,
    Keyword,
    Folder,
    Location,
    Text,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Comparison {
    Equal,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Chip {
    pub facet: Facet,
    pub comparison: Comparison,
    pub value: String,
    pub negated: bool,
}
impl Facet {
    fn numeric(self) -> bool {
        matches!(
            self,
            Self::Rating | Self::Date | Self::Iso | Self::Aperture | Self::Shutter | Self::Focal
        )
    }
}
impl Chip {
    pub fn term(&self) -> String {
        let value = if self.value.contains(char::is_whitespace) {
            format!("\"{}\"", self.value)
        } else {
            self.value.clone()
        };
        let prefix = if self.negated { "!" } else { "" };
        if self.facet == Facet::Text {
            return format!("{prefix}{value}");
        }
        let field = format!("{:?}", self.facet).to_lowercase();
        let op = match self.comparison {
            Comparison::Equal => ":",
            Comparison::Less => "<",
            Comparison::LessEqual => "<=",
            Comparison::Greater => ">",
            Comparison::GreaterEqual => ">=",
        };
        format!("{prefix}{field}{op}{value}")
    }
    pub fn parse(query: &str) -> Result<Vec<Self>> {
        let mut tokens = Vec::new();
        let mut token = String::new();
        let mut quoted = false;
        for ch in query.chars() {
            match ch {
                '"' => quoted = !quoted,
                c if c.is_whitespace() && !quoted => {
                    if !token.is_empty() {
                        tokens.push(std::mem::take(&mut token));
                    }
                }
                c => token.push(c),
            }
        }
        if quoted {
            return Err("Unclosed quote".into());
        }
        if !token.is_empty() {
            tokens.push(token);
        }
        tokens
            .into_iter()
            .map(|term| {
                let (negated, term) = match term.strip_prefix('!') {
                    Some(term) => (true, term),
                    None => (false, term.as_str()),
                };
                let Some(pos) = term.find([':', '=', '<', '>', '!']) else {
                    return Ok(Self {
                        facet: Facet::Text,
                        comparison: Comparison::Equal,
                        value: term.to_lowercase(),
                        negated,
                    });
                };
                let facet = match term[..pos].to_ascii_lowercase().as_str() {
                    "rating" => Facet::Rating,
                    "flag" => Facet::Flag,
                    "label" => Facet::Label,
                    "camera" => Facet::Camera,
                    "lens" => Facet::Lens,
                    "date" => Facet::Date,
                    "iso" => Facet::Iso,
                    "aperture" => Facet::Aperture,
                    "shutter" => Facet::Shutter,
                    "focal" | "focal_length" => Facet::Focal,
                    "kind" => Facet::Kind,
                    "edited" => Facet::Edited,
                    "keyword" => Facet::Keyword,
                    "folder" => Facet::Folder,
                    "location" => Facet::Location,
                    name => return Err(format!("Unknown filter field: {name}").into()),
                };
                let operator = &term[pos..];
                let (comparison, length) = if operator.starts_with(">=") {
                    (Comparison::GreaterEqual, 2)
                } else if operator.starts_with("<=") {
                    (Comparison::LessEqual, 2)
                } else if operator.starts_with("!=") {
                    (Comparison::Equal, 2)
                } else if operator.starts_with('>') {
                    (Comparison::Greater, 1)
                } else if operator.starts_with('<') {
                    (Comparison::Less, 1)
                } else if operator.starts_with([':', '=']) {
                    (Comparison::Equal, 1)
                } else {
                    return Err("Invalid filter operator".into());
                };
                let value = operator[length..].to_lowercase();
                if value.is_empty() {
                    return Err("Missing filter value".into());
                }
                if facet.numeric() && facet != Facet::Date {
                    if let Some((a, b)) = value.split_once("..") {
                        number(a)?;
                        number(b)?;
                    } else {
                        number(&value)?;
                    }
                }
                if facet == Facet::Date {
                    if let Some((a, b)) = value.split_once("..") {
                        date_bounds(a)?;
                        date_bounds(b)?;
                    } else {
                        date_bounds(&value)?;
                    }
                }
                if !facet.numeric() && comparison != Comparison::Equal {
                    return Err("This field requires equality".into());
                }
                if facet == Facet::Location {
                    MapCell::parse(&value)?;
                }
                Ok(Self {
                    facet,
                    comparison,
                    value,
                    negated: negated ^ operator.starts_with("!="),
                })
            })
            .collect()
    }
}
fn number(value: &str) -> Result<f64> {
    let result = if let Some((a, b)) = value.split_once('/') {
        a.parse::<f64>()? / b.parse::<f64>()?
    } else {
        value.parse()?
    };
    if !result.is_finite() {
        return Err("Invalid numeric value".into());
    }
    Ok(result)
}
fn date_bounds(value: &str) -> Result<(f64, f64)> {
    use chrono::{Days, Months, NaiveDate};
    let (date, end) = if value.len() == 7 {
        let date = NaiveDate::parse_from_str(&format!("{value}-01"), "%Y-%m-%d")?;
        (date, date.checked_add_months(Months::new(1)))
    } else {
        let date = NaiveDate::parse_from_str(value, "%Y-%m-%d")?;
        (date, date.checked_add_days(Days::new(1)))
    };
    let stamp = |d: NaiveDate| d.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp_micros() as f64;
    Ok((stamp(date), stamp(end.ok_or("Date out of range")?)))
}

type Bits = Vec<u64>;
fn set(bits: &mut Bits, index: usize) {
    bits[index / 64] |= 1 << (index % 64);
}
fn has(bits: &[u64], index: usize) -> bool {
    bits[index / 64] & (1 << (index % 64)) != 0
}
fn intersect(a: &mut Bits, b: &[u64]) {
    for (a, b) in a.iter_mut().zip(b) {
        *a &= b;
    }
}
fn union(a: &mut Bits, b: &[u64]) {
    for (a, b) in a.iter_mut().zip(b) {
        *a |= b;
    }
}

/// A snapshot of the present catalogue in capture order. Numeric columns are contiguous;
/// categorical values have membership bitsets.
#[derive(Default)]
pub struct FilterIndex {
    ids: Vec<PhotoId>,
    positions: HashMap<PhotoId, usize>,
    all: Bits,
    categories: BTreeMap<Facet, BTreeMap<String, Bits>>,
    numbers: BTreeMap<Facet, Vec<Option<f64>>>,
    text: Vec<String>,
    locations: Vec<Option<Coordinate>>,
    path_order: Vec<usize>,
    newest_order: Vec<usize>,
    pending_colour: Bits,
    mask_cache: std::cell::RefCell<Vec<(Chip, Bits)>>,
}
impl FilterIndex {
    pub fn coordinates(&self) -> impl Iterator<Item = Coordinate> + '_ {
        self.locations.iter().flatten().copied()
    }

    pub fn load(catalogue: &Catalogue) -> Result<Self> {
        let mut stmt = catalogue.db.prepare("SELECT id,rating,flag,label,camera,lens,capture_us,iso,aperture,exposure,focal_length,path,
            EXISTS(SELECT 1 FROM edits WHERE photo_id=photos.id)
              OR EXISTS(SELECT 1 FROM edit_heads WHERE photo_id=photos.id AND cursor>0),
            (SELECT group_concat(tag,' ') FROM tags WHERE photo_id=photos.id), l IS NULL,
            latitude,longitude
            FROM photos WHERE present=1 ORDER BY capture_us IS NULL,capture_us,id")?;
        let mut rows = stmt.query([])?;
        let mut index = Self {
            ids: Vec::new(),
            positions: HashMap::new(),
            all: Vec::new(),
            categories: BTreeMap::new(),
            numbers: BTreeMap::new(),
            text: Vec::new(),
            locations: Vec::new(),
            path_order: Vec::new(),
            newest_order: Vec::new(),
            pending_colour: Vec::new(),
            mask_cache: Default::default(),
        };
        let mut categorical = Vec::new();
        let mut paths = Vec::new();
        let mut pending = Vec::new();
        while let Some(row) = rows.next()? {
            let id = row.get(0)?;
            index.positions.insert(id, index.ids.len());
            index.ids.push(id);
            let rating: u8 = row.get(1)?;
            let flag: u8 = row.get(2)?;
            let label: Option<String> = row.get(3)?;
            let camera: String = row.get(4)?;
            let lens: String = row.get(5)?;
            let path: String = row.get(11)?;
            paths.push(path.clone());
            let edited: bool = row.get(12)?;
            let tags: Option<String> = row.get(13)?;
            index.locations.push(geography::read_coordinate(row, 15)?);
            if row.get::<_, bool>(14)? {
                pending.push(index.ids.len() - 1);
            }
            let kind = match Path::new(&path)
                .extension()
                .and_then(|p| p.to_str())
                .unwrap_or("")
                .to_ascii_lowercase()
                .as_str()
            {
                "jpg" | "jpeg" => "jpeg",
                "tif" | "tiff" => "tiff",
                _ => "raw",
            };
            index.text.push(
                format!("{path} {camera} {lens} {}", tags.unwrap_or_default()).to_lowercase(),
            );
            categorical.push([
                (Facet::Rating, rating.to_string()),
                (
                    Facet::Flag,
                    ["none", "pick", "reject"][flag as usize].into(),
                ),
                (Facet::Label, label.unwrap_or_else(|| "none".into())),
                (Facet::Camera, camera),
                (Facet::Lens, lens),
                (Facet::Kind, kind.into()),
                (
                    Facet::Folder,
                    Path::new(&path)
                        .parent()
                        .map(|p| p.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                ),
                (Facet::Edited, if edited { "yes" } else { "no" }.into()),
            ]);
            for (facet, col) in [
                (Facet::Date, 6),
                (Facet::Iso, 7),
                (Facet::Aperture, 8),
                (Facet::Shutter, 9),
                (Facet::Focal, 10),
            ] {
                index.numbers.entry(facet).or_default().push(row.get(col)?);
            }
            index
                .numbers
                .entry(Facet::Rating)
                .or_default()
                .push(Some(rating.into()));
        }
        index.all = vec![0; index.ids.len().div_ceil(64)];
        index.pending_colour = vec![0; index.all.len()];
        for i in pending {
            set(&mut index.pending_colour, i);
        }
        for (i, values) in categorical.into_iter().enumerate() {
            set(&mut index.all, i);
            for (facet, value) in values {
                let bits = index
                    .categories
                    .entry(facet)
                    .or_default()
                    .entry(value.to_lowercase())
                    .or_insert_with(|| vec![0; index.all.len()]);
                set(bits, i);
            }
        }
        let mut tags = catalogue.db.prepare("SELECT photo_id,tag FROM tags")?;
        for tag in tags.query_map([], |r| {
            Ok((r.get::<_, PhotoId>(0)?, r.get::<_, String>(1)?))
        })? {
            let (id, value) = tag?;
            if let Some(&i) = index.positions.get(&id) {
                set(
                    index
                        .categories
                        .entry(Facet::Keyword)
                        .or_default()
                        .entry(value.to_lowercase())
                        .or_insert_with(|| vec![0; index.all.len()]),
                    i,
                );
            }
        }
        index.path_order = (0..index.ids.len()).collect();
        index.path_order.sort_by(|a, b| {
            paths[*a]
                .cmp(&paths[*b])
                .then(index.ids[*a].cmp(&index.ids[*b]))
        });
        index.newest_order = (0..index.ids.len()).collect();
        if let Some(dates) = index.numbers.get(&Facet::Date) {
            index.newest_order.sort_by(|a, b| {
                match (dates[*a], dates[*b]) {
                    (Some(a), Some(b)) => b.total_cmp(&a),
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    _ => std::cmp::Ordering::Equal,
                }
                .then(index.ids[*a].cmp(&index.ids[*b]))
            });
        }
        // Exact values for typical settings; group high-cardinality columns into
        // ordered density bins covering every present value.
        for facet in [
            Facet::Date,
            Facet::Iso,
            Facet::Aperture,
            Facet::Shutter,
            Facet::Focal,
        ] {
            let mut values = BTreeMap::<String, Bits>::new();
            if let Some(column) = index.numbers.get(&facet) {
                let mut ordered: Vec<_> = column
                    .iter()
                    .enumerate()
                    .filter_map(|(i, n)| n.filter(|n| n.is_finite()).map(|n| (n, i)))
                    .collect();
                ordered.sort_by(|(a, _), (b, _)| a.total_cmp(b));
                let mut groups: Vec<(String, Vec<usize>)> = Vec::new();
                for (n, i) in ordered {
                    let value = if facet == Facet::Date {
                        chrono::DateTime::from_timestamp_micros(n as i64)
                            .map(|d| d.format("%Y-%m").to_string())
                            .unwrap_or_default()
                    } else {
                        n.to_string()
                    };
                    if value.is_empty() {
                        continue;
                    }
                    if let Some((previous, members)) = groups.last_mut() {
                        if previous == &value {
                            members.push(i);
                            continue;
                        }
                    }
                    groups.push((value, vec![i]));
                }
                let width = if groups.len() > 128 {
                    groups.len().div_ceil(32)
                } else {
                    1
                };
                for group in groups.chunks(width) {
                    let name = if group.len() == 1 {
                        group[0].0.clone()
                    } else {
                        format!("{}..{}", group[0].0, group.last().unwrap().0)
                    };
                    let mut bits = vec![0; index.all.len()];
                    for (_, members) in group {
                        for &i in members {
                            set(&mut bits, i);
                        }
                    }
                    values.insert(name, bits);
                }
            }
            index.categories.insert(facet, values);
        }
        Ok(index)
    }
    fn mask(&self, chip: &Chip) -> Result<Bits> {
        let mut key = chip.clone();
        key.negated = false;
        if let Some((_, bits)) = self
            .mask_cache
            .borrow()
            .iter()
            .find(|(cached, _)| cached == &key)
        {
            return Ok(bits.clone());
        }
        let bits = self.compute_mask(&key)?;
        let mut cache = self.mask_cache.borrow_mut();
        if cache.len() == 32 {
            cache.remove(0);
        }
        cache.push((key, bits.clone()));
        Ok(bits)
    }
    fn compute_mask(&self, chip: &Chip) -> Result<Bits> {
        let mut bits = vec![0; self.all.len()];
        if chip.comparison == Comparison::Equal {
            if let Some(found) = self
                .categories
                .get(&chip.facet)
                .and_then(|values| values.get(&chip.value))
            {
                return Ok(found.clone());
            }
        }
        if chip.facet.numeric() {
            let range = chip.value.split_once("..");
            let (low, high) = if let Some((a, b)) = range {
                if chip.facet == Facet::Date {
                    (date_bounds(a)?.0, date_bounds(b)?.1)
                } else {
                    (number(a)?, number(b)?)
                }
            } else if chip.facet == Facet::Date {
                date_bounds(&chip.value)?
            } else {
                let n = number(&chip.value)?;
                (n, n)
            };
            if let Some(column) = self.numbers.get(&chip.facet) {
                for (i, value) in column.iter().enumerate() {
                    if value.is_some_and(|n| match chip.comparison {
                        Comparison::Equal if range.is_some() && chip.facet != Facet::Date => {
                            n >= low && n <= high
                        }
                        Comparison::Equal if chip.facet == Facet::Date => n >= low && n < high,
                        Comparison::Equal => n == low,
                        Comparison::Less => n < low,
                        Comparison::LessEqual => n <= low,
                        Comparison::Greater => n > low,
                        Comparison::GreaterEqual => n >= low,
                    }) {
                        set(&mut bits, i);
                    }
                }
            }
        } else if chip.facet == Facet::Location {
            let cell = MapCell::parse(&chip.value)?;
            for (i, coordinate) in self.locations.iter().enumerate() {
                if coordinate.is_some_and(|coordinate| MapCell::at(cell.zoom, coordinate) == cell) {
                    set(&mut bits, i);
                }
            }
        } else if chip.facet == Facet::Text {
            for (i, text) in self.text.iter().enumerate() {
                if text.contains(&chip.value) {
                    set(&mut bits, i);
                }
            }
        } else if let Some(found) = self
            .categories
            .get(&chip.facet)
            .and_then(|values| values.get(&chip.value))
        {
            bits.clone_from(found);
        }
        Ok(bits)
    }
    fn groups(&self, chips: &[Chip]) -> Result<BTreeMap<Facet, Bits>> {
        let mut groups: BTreeMap<Facet, (Option<Bits>, Bits)> = BTreeMap::new();
        for chip in chips {
            let mask = self.mask(chip)?;
            let (positive, negative) = groups
                .entry(chip.facet)
                .or_insert_with(|| (None, vec![0; self.all.len()]));
            if chip.negated {
                union(negative, &mask);
            } else if chip.facet == Facet::Text {
                intersect(positive.get_or_insert_with(|| self.all.clone()), &mask);
            } else {
                union(
                    positive.get_or_insert_with(|| vec![0; self.all.len()]),
                    &mask,
                );
            }
        }
        Ok(groups
            .into_iter()
            .map(|(facet, (positive, negative))| {
                let mut mask = positive.unwrap_or_else(|| self.all.clone());
                for (word, exclusion) in mask.iter_mut().zip(negative) {
                    *word &= !exclusion;
                }
                (facet, mask)
            })
            .collect())
    }
    fn base_mask(&self, base: &[Chip]) -> Result<Bits> {
        let mut mask = self.all.clone();
        for group in self.groups(base)?.values() {
            intersect(&mut mask, group);
        }
        Ok(mask)
    }
    pub fn count(&self, chips: &[Chip], base: &[Chip]) -> Result<usize> {
        let mut mask = self.base_mask(base)?;
        for group in self.groups(chips)?.values() {
            intersect(&mut mask, group);
        }
        Ok(mask.iter().map(|word| word.count_ones() as usize).sum())
    }
    pub fn matching(&self, chips: &[Chip]) -> Result<Vec<PhotoId>> {
        Ok(self.order(chips, &[], Sort::Capture)?.0)
    }
    pub fn order(
        &self,
        chips: &[Chip],
        base: &[Chip],
        sort: Sort,
    ) -> Result<(Vec<PhotoId>, Vec<usize>)> {
        let mut mask = self.base_mask(base)?;
        for group in self.groups(chips)?.values() {
            intersect(&mut mask, group);
        }
        let mut ids = Vec::new();
        let mut unrated = Vec::new();
        let ratings = self.numbers.get(&Facet::Rating);
        let mut push = |i: usize| {
            if has(&mask, i) {
                if ratings.is_some_and(|r| r[i] == Some(0.)) {
                    unrated.push(ids.len());
                }
                ids.push(self.ids[i]);
            }
        };
        match sort {
            Sort::Capture => (0..self.ids.len()).for_each(&mut push),
            Sort::Newest => self.newest_order.iter().copied().for_each(&mut push),
            Sort::Path => self.path_order.iter().copied().for_each(&mut push),
            Sort::Rating => {
                if let Some(ratings) = ratings {
                    for rating in (0..=5).rev() {
                        for (i, n) in ratings.iter().enumerate() {
                            if *n == Some(rating as f64) {
                                push(i);
                            }
                        }
                    }
                }
            }
        }
        Ok((ids, unrated))
    }
    /// Counts reflect the other active facets and the independent decision funnel.
    pub fn counts(&self, chips: &[Chip]) -> Result<BTreeMap<Facet, BTreeMap<String, usize>>> {
        self.counts_with_base(chips, &[])
    }
    pub fn counts_with_base(
        &self,
        chips: &[Chip],
        base: &[Chip],
    ) -> Result<BTreeMap<Facet, BTreeMap<String, usize>>> {
        let groups = self.groups(chips)?;
        let base = self.base_mask(base)?;
        Ok(self
            .categories
            .iter()
            .map(|(facet, values)| {
                let mut mask = base.clone();
                for (other, group) in &groups {
                    if other != facet {
                        intersect(&mut mask, group);
                    }
                }
                (
                    *facet,
                    values
                        .iter()
                        .map(|(value, bits)| {
                            (
                                value.clone(),
                                bits.iter()
                                    .zip(&mask)
                                    .map(|(a, b)| (a & b).count_ones() as usize)
                                    .sum(),
                            )
                        })
                        .collect(),
                )
            })
            .collect())
    }
    pub fn pending_colour_count(&self, chips: &[Chip], base: &[Chip]) -> Result<usize> {
        let mut mask = self.base_mask(base)?;
        for group in self.groups(chips)?.values() {
            intersect(&mut mask, group);
        }
        intersect(&mut mask, &self.pending_colour);
        Ok(mask.iter().map(|word| word.count_ones() as usize).sum())
    }
    pub fn colour_known(&mut self, id: PhotoId) {
        if let Some(&i) = self.positions.get(&id) {
            self.pending_colour[i / 64] &= !(1 << (i % 64));
        }
    }
    pub fn update_location(&mut self, id: PhotoId, coordinate: Option<Coordinate>) {
        if let Some(&i) = self.positions.get(&id) {
            self.locations[i] = coordinate;
            self.mask_cache.get_mut().retain(|(chip, _)| chip.facet != Facet::Location);
        }
    }
    pub fn update_edited(&mut self, id: PhotoId, edited: bool) {
        let Some(&i) = self.positions.get(&id) else { return; };
        self.mask_cache.get_mut().retain(|(chip, _)| chip.facet != Facet::Edited);
        let values = self.categories.entry(Facet::Edited).or_default();
        let (selected, cleared) = if edited { ("yes", "no") } else { ("no", "yes") };
        if let Some(bits) = values.get_mut(cleared) {
            bits[i / 64] &= !(1 << (i % 64));
        }
        set(values.entry(selected.into()).or_insert_with(|| vec![0; self.all.len()]), i);
    }
    pub fn update_decision(&mut self, id: PhotoId, decision: &Decision) {
        self.mask_cache
            .get_mut()
            .retain(|(chip, _)| !matches!(chip.facet, Facet::Rating | Facet::Flag | Facet::Label));

        let Some(&i) = self.positions.get(&id) else {
            return;
        };
        self.numbers.get_mut(&Facet::Rating).unwrap()[i] = Some(decision.rating.into());
        for (facet, value) in [
            (Facet::Rating, decision.rating.to_string()),
            (
                Facet::Flag,
                ["none", "pick", "reject"][decision.flag as usize].into(),
            ),
            (
                Facet::Label,
                decision.label.as_deref().unwrap_or("none").to_lowercase(),
            ),
        ] {
            let values = self.categories.entry(facet).or_default();
            for bits in values.values_mut() {
                bits[i / 64] &= !(1 << (i % 64));
            }
            set(
                values
                    .entry(value)
                    .or_insert_with(|| vec![0; self.all.len()]),
                i,
            );
        }
    }
}
