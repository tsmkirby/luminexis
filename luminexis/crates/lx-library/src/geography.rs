use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Coordinate {
    latitude: f64,
    longitude: f64,
}

impl Coordinate {
    pub const MERCATOR_LIMIT: f64 = 85.051_128_779_806_6;

    pub fn new(latitude: f64, longitude: f64) -> Option<Self> {
        if !(-90.0..=90.).contains(&latitude) || !(-180.0..=180.).contains(&longitude) {
            return None;
        }
        Some(Self {
            latitude,
            longitude: if longitude == 180. { -180. } else { longitude },
        })
    }

    pub fn latitude(self) -> f64 {
        self.latitude
    }
    pub fn longitude(self) -> f64 {
        self.longitude
    }

    /// Normalized Web Mercator with y increasing southward.
    pub fn mercator(self) -> [f64; 2] {
        let lat = self
            .latitude
            .clamp(-Self::MERCATOR_LIMIT, Self::MERCATOR_LIMIT)
            .to_radians();
        [
            (self.longitude + 180.) / 360.,
            (0.5 - lat.tan().asinh() / std::f64::consts::TAU).clamp(0., 1.),
        ]
    }

    pub fn from_mercator(x: f64, y: f64) -> Self {
        Self {
            latitude: ((0.5 - y.clamp(0., 1.)) * std::f64::consts::TAU)
                .sinh()
                .atan()
                .to_degrees(),
            longitude: x.rem_euclid(1.) * 360. - 180.,
        }
    }
}

pub(crate) fn read_coordinate(
    row: &rusqlite::Row<'_>,
    col: usize,
) -> rusqlite::Result<Option<Coordinate>> {
    let latitude: Option<f64> = row.get(col)?;
    let longitude: Option<f64> = row.get(col + 1)?;
    Ok(latitude
        .zip(longitude)
        .and_then(|(lat, lon)| Coordinate::new(lat, lon)))
}

/// A stable geographic filter, shared by the cluster index and Library.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MapCell {
    pub zoom: u8,
    pub x: u32,
    pub y: u32,
}

impl MapCell {
    pub const MAX_ZOOM: u8 = 22;

    pub fn at(zoom: u8, coordinate: Coordinate) -> Self {
        let zoom = zoom.min(Self::MAX_ZOOM);
        let edge = 1u32 << zoom;
        let [x, y] = coordinate
            .mercator()
            .map(|n| ((n * f64::from(edge)) as u32).min(edge - 1));
        Self { zoom, x, y }
    }

    pub fn chip(self) -> Chip {
        Chip {
            facet: Facet::Location,
            comparison: Comparison::Equal,
            value: format!("{}/{}/{}", self.zoom, self.x, self.y),
            negated: false,
        }
    }

    pub(crate) fn parse(value: &str) -> Result<Self> {
        let (z, rest) = value.split_once('/').ok_or("Expected location:zoom/x/y")?;
        let (x, y) = rest.split_once('/').ok_or("Expected location:zoom/x/y")?;
        let cell = Self {
            zoom: z.parse()?,
            x: x.parse()?,
            y: y.parse()?,
        };
        if cell.zoom > Self::MAX_ZOOM || cell.x >= 1 << cell.zoom || cell.y >= 1 << cell.zoom {
            return Err("Location cell out of range".into());
        }
        Ok(cell)
    }
}

impl Chip {
    pub fn location_cell(&self) -> Option<MapCell> {
        (self.facet == Facet::Location)
            .then(|| MapCell::parse(&self.value).ok())
            .flatten()
    }
}

impl Catalogue {
    pub fn set_locations(&mut self, updates: &[(PhotoId, Option<Coordinate>)]) -> Result<()> {
        self.require_writable()?;
        let tx = self.db.transaction()?;
        {
            let mut update = tx.prepare(
                "UPDATE photos SET latitude=?,longitude=?,gps_override=1 WHERE id=? AND present=1",
            )?;
            for &(id, gps) in updates {
                if update.execute(params![
                    gps.map(Coordinate::latitude),
                    gps.map(Coordinate::longitude),
                    id
                ])? != 1
                {
                    return Err(format!("Photo {id} is not in the catalogue").into());
                }
            }
        }
        tx.commit()?;
        Ok(())
    }
}

pub struct Track {
    segments: Vec<Vec<(i64, Coordinate)>>,
}

impl Track {
    pub fn parse(gpx: &str) -> Result<Self> {
        let xml = roxmltree::Document::parse(gpx)?;
        let root = xml.root_element();
        if !root.has_tag_name("gpx") {
            return Err("Expected a GPX document".into());
        }
        let namespace = root.tag_name().namespace();
        let is = |node: &roxmltree::Node<'_, '_>, name| {
            node.is_element()
                && node.tag_name().name() == name
                && node.tag_name().namespace() == namespace
        };
        let mut segments = Vec::new();
        for track in root.children().filter(|node| is(node, "trk")) {
            for segment in track.children().filter(|node| is(node, "trkseg")) {
                let mut points = Vec::new();
                for node in segment.children().filter(|node| is(node, "trkpt")) {
                    let Some(time) = node
                        .children()
                        .find(|node| is(node, "time"))
                        .and_then(|node| node.text())
                    else {
                        if !points.is_empty() {
                            segments.push(std::mem::take(&mut points));
                        }
                        continue;
                    };
                    let gps = Coordinate::new(
                        node.attribute("lat")
                            .ok_or("GPX latitude missing")?
                            .parse()?,
                        node.attribute("lon")
                            .ok_or("GPX longitude missing")?
                            .parse()?,
                    )
                    .ok_or("GPX coordinate out of range")?;
                    let time =
                        chrono::DateTime::parse_from_rfc3339(time.trim())?.timestamp_micros();
                    if points.last().is_some_and(|&(previous, _)| time <= previous) {
                        segments.push(std::mem::take(&mut points));
                    }
                    points.push((time, gps));
                }
                if !points.is_empty() {
                    segments.push(points);
                }
            }
        }
        if segments.is_empty() {
            return Err("GPX contains no timed track points".into());
        }
        Ok(Self { segments })
    }

    /// Interpolate only within a segment. Overlapping tracks must agree.
    pub fn position(&self, time_us: i64, max_gap_us: u64) -> Option<Coordinate> {
        let mut found = None;
        for segment in &self.segments {
            let candidate = match segment.binary_search_by_key(&time_us, |&(time, _)| time) {
                Ok(i) => segment[i].1,
                Err(i) if i > 0 && i < segment.len() => {
                    let (a, start) = segment[i - 1];
                    let (b, end) = segment[i];
                    let duration = a.abs_diff(b);
                    if duration > max_gap_us {
                        continue;
                    }
                    let t = a.abs_diff(time_us) as f64 / duration as f64;
                    let dlon = (end.longitude - start.longitude + 180.).rem_euclid(360.) - 180.;
                    Coordinate::new(
                        start.latitude + t * (end.latitude - start.latitude),
                        (start.longitude + t * dlon + 180.).rem_euclid(360.) - 180.,
                    )?
                }
                _ => continue,
            };
            if found.is_some_and(|position| position != candidate) {
                return None;
            }
            found = Some(candidate);
        }
        found
    }

    /// Naive capture times require an explicit camera offset east of UTC.
    pub fn match_photo(
        &self,
        metadata: &PhotoMetadata,
        naive_offset_minutes: Option<i32>,
        max_gap_us: u64,
    ) -> Option<Coordinate> {
        let mut time = metadata.capture_us?;
        if metadata.offset_minutes.is_none() {
            time = time.checked_sub(i64::from(naive_offset_minutes?) * 60_000_000)?;
        }
        self.position(time, max_gap_us)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn track_respects_time_zones_segments_and_gap_limit() {
        let track = Track::parse(
            r#"<gpx><trk>
            <trkseg><trkpt lat="1" lon="179"><time>2025-01-15T00:00:00Z</time></trkpt>
            <trkpt lat="5" lon="-179"><time>2025-01-15T00:00:20Z</time></trkpt></trkseg>
            <trkseg><trkpt lat="19" lon="3"><time>2025-01-15T00:00:40Z</time></trkpt></trkseg>
            </trk></gpx>"#,
        )
        .unwrap();
        let start = chrono::DateTime::parse_from_rfc3339("2025-01-15T00:00:00Z")
            .unwrap()
            .timestamp_micros();
        let ten = 10_000_000i64;
        let gap = 20_000_000u64;
        assert_eq!(
            track.position(start + ten, gap),
            Coordinate::new(3., -180.)
        );
        assert_eq!(track.position(start + ten, gap - 1), None);
        assert_eq!(track.position(start + 3 * ten, u64::MAX), None);
        assert_eq!(track.position(start + 4 * ten, 0), Coordinate::new(19., 3.));
        let metadata = PhotoMetadata {
            capture_us: Some(start + 3_600_000_000 + ten),
            ..Default::default()
        };
        assert_eq!(track.match_photo(&metadata, None, u64::MAX), None);
        assert_eq!(
            track.match_photo(&metadata, Some(60), u64::MAX),
            Coordinate::new(3., -180.)
        );
    }
}
