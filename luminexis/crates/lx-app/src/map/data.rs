use bytemuck::{Pod, Zeroable};
use lx_library::{Coordinate, Result};
use std::{collections::BTreeMap, path::PathBuf};

#[derive(Clone)]
pub(crate) struct Place {
    pub name: String,
    key: String,
    pub coordinate: Coordinate,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct Vertex {
    pub lon_lat: [f32; 2],
    pub anchor: f32,
}

#[derive(Default)]
pub(crate) struct Geometry {
    pub vertices: Vec<Vertex>,
    pub batches: Vec<([i32; 2], std::ops::Range<u32>)>,
}

#[derive(Default)]
pub(crate) struct Earth {
    pub land: [Geometry; 2],
    pub lines: [[Geometry; 3]; 3],
    pub places: Vec<Place>,
}

fn data_path() -> Result<PathBuf> {
    if let Some(path) = std::env::var_os("LX_MAP_DATA") {
        return Ok(path.into());
    }
    let installed = std::env::current_exe()?.with_file_name("natural-earth.lxmap");
    if installed.is_file() {
        return Ok(installed);
    }
    Ok(PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../bench/work/map-review/natural-earth.lxmap"))
}

impl Earth {
    pub fn open() -> Result<Self> {
        let path = data_path()?;
        let bytes = std::fs::read(&path)
            .map_err(|err| format!("Offline map data at {}: {err}", path.display()))?;
        let Some(bytes) = bytes.strip_prefix(b"LXMAP03\0") else {
            return Err("Unsupported offline map data. Rebuild with map_prep.".into());
        };
        let mut input = Reader(bytes);
        let land = [input.geometry(true)?, input.geometry(true)?];
        let mut lines: [[Geometry; 3]; 3] = Default::default();
        for scale in &mut lines {
            for category in scale {
                *category = input.geometry(false)?;
            }
        }
        let mut places = Vec::new();
        for _ in 0..input.u32()? {
            let [lon, lat] = input.point()?;
            let coordinate = Coordinate::new(lat, lon).ok_or("Map place out of range")?;
            let city = input.text()?;
            let region = input.text()?;
            let country = input.text()?;
            let mut names = vec![city];
            if !region.is_empty() && region != country && region != names[0] {
                names.push(region);
            }
            if !country.is_empty() && country != names[0] {
                names.push(country);
            }
            let name = names.join(", ");
            places.push(Place {
                key: name.to_lowercase(),
                name,
                coordinate,
            });
        }
        if !input.0.is_empty() {
            return Err("Unexpected trailing map data".into());
        }
        Ok(Self {
            land,
            lines,
            places,
        })
    }
}

pub(crate) fn search(places: &[Place], query: &str) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return Vec::new();
    }
    let words: Vec<_> = query
        .split(|ch: char| ch.is_whitespace() || ch == ',')
        .filter(|word| !word.is_empty())
        .collect();
    if words.is_empty() {
        return Vec::new();
    }
    let mut hits: Vec<_> = places
        .iter()
        .enumerate()
        .filter_map(|(i, place)| {
            words
                .iter()
                .all(|word| place.key.contains(word))
                .then_some((!place.key.starts_with(&query), i))
        })
        .collect();
    hits.sort_unstable();
    hits.into_iter().take(6).map(|(_, i)| i).collect()
}

struct Reader<'a>(&'a [u8]);
impl<'a> Reader<'a> {
    fn read(&mut self, n: usize) -> Result<&'a [u8]> {
        let (value, rest) = self.0.split_at_checked(n).ok_or("Truncated map data")?;
        self.0 = rest;
        Ok(value)
    }
    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.read(4)?.try_into()?))
    }
    fn text(&mut self) -> Result<String> {
        let size = self.u32()? as usize;
        Ok(std::str::from_utf8(self.read(size)?)?.to_owned())
    }
    fn point(&mut self) -> Result<[f64; 2]> {
        Ok([
            f64::from(self.u32()? as i32) / 100_000.,
            f64::from(self.u32()? as i32) / 100_000.,
        ])
    }
    fn varint(&mut self) -> Result<u32> {
        let mut value = 0;
        for shift in (0..=28).step_by(7) {
            let byte = self.read(1)?[0];
            if shift == 28 && byte > 15 {
                break;
            }
            value |= u32::from(byte & 127) << shift;
            if byte < 128 {
                return Ok(value);
            }
        }
        Err("Invalid map varint".into())
    }

    fn geometry(&mut self, land: bool) -> Result<Geometry> {
        let mut cells = BTreeMap::<[i32; 2], Vec<Vertex>>::new();
        let paths = self.u32()?;
        let mut points = Vec::new();
        for _ in 0..paths {
            let n = self.varint()? as usize;
            if n < 2 || n > self.0.len() / 2 || (land && n != 4) {
                return Err("Invalid map geometry".into());
            }
            points.clear();
            let mut last = [0i32; 2];
            for _ in 0..n {
                for value in &mut last {
                    let delta = self.varint()?;
                    *value = value
                        .checked_add(((delta >> 1) as i32) ^ -((delta & 1) as i32))
                        .ok_or("Map coordinate overflow")?;
                }
                points.push(last.map(|angle| f64::from(angle) / 100_000.));
            }
            if land {
                emit(
                    &mut cells,
                    &[
                        points[0], points[1], points[2], points[1], points[3], points[2],
                    ],
                );
            } else {
                for pair in points.windows(2) {
                    let a = pair[0];
                    let b = pair[1];
                    let d = [b[0] - a[0], b[1] - a[1]];
                    if d[0].abs() > 180. {
                        continue;
                    }
                    let steps = (d[0].abs().max(d[1].abs()) / 2.).ceil().max(1.) as u32;
                    let mut previous = a;
                    for i in 1..=steps {
                        let t = f64::from(i) / f64::from(steps);
                        let next = [a[0] + d[0] * t, a[1] + d[1] * t];
                        emit(&mut cells, &[previous, next]);
                        previous = next;
                    }
                }
            }
        }
        let mut geometry = Geometry::default();
        for (cell, vertices) in cells {
            let start = geometry.vertices.len() as u32;
            geometry.vertices.extend(vertices);
            geometry
                .batches
                .push((cell, start..geometry.vertices.len() as u32));
        }
        Ok(geometry)
    }
}

fn emit(cells: &mut BTreeMap<[i32; 2], Vec<Vertex>>, vertices: &[[f64; 2]]) {
    let lon = vertices.iter().map(|v| v[0]).sum::<f64>() / vertices.len() as f64;
    let lat = vertices.iter().map(|v| v[1]).sum::<f64>() / vertices.len() as f64;
    let key = [(lon / 10.).floor() as i32, (lat / 10.).floor() as i32];
    cells
        .entry(key)
        .or_default()
        .extend(vertices.iter().map(|v| Vertex {
            lon_lat: [(v[0] as f32).to_radians(), (v[1] as f32).to_radians()],
            anchor: (lon as f32).to_radians(),
        }));
}
