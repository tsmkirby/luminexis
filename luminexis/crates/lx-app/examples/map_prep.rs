//! Offline shapefile/DBF converter. Also builds directly with rustc.
use std::{
    env, fs,
    io::{self, Write},
    path::Path,
};

type Point = [f64; 2];
type Paths = Vec<Vec<Point>>;
type Error = Box<dyn std::error::Error>;
type Result<T> = std::result::Result<T, Error>;

fn le32(bytes: &[u8], at: usize) -> Result<usize> {
    Ok(u32::from_le_bytes(
        bytes
            .get(at..at + 4)
            .ok_or("Truncated shapefile")?
            .try_into()?,
    ) as usize)
}

fn xy(bytes: &[u8]) -> Result<Point> {
    let number = |offset| -> Result<f64> {
        Ok(f64::from_le_bytes(
            bytes
                .get(offset..offset + 8)
                .ok_or("Truncated coordinate")?
                .try_into()?,
        ))
    };
    let point = [number(0)?, number(8)?];
    if !(-180.001..=180.001).contains(&point[0]) || !(-90.001..=90.001).contains(&point[1]) {
        return Err("Expected WGS84 shapefile coordinates".into());
    }
    Ok(point)
}

fn records(bytes: &[u8]) -> Result<Vec<&[u8]>> {
    if bytes.get(..4) != Some(&9994u32.to_be_bytes()) {
        return Err("Invalid shapefile header".into());
    }
    let mut bytes = bytes.get(100..).ok_or("Truncated shapefile header")?;
    let mut rows = Vec::new();
    while !bytes.is_empty() {
        let length = u32::from_be_bytes(
            bytes
                .get(4..8)
                .ok_or("Truncated shapefile record")?
                .try_into()?,
        ) as usize
            * 2;
        rows.push(
            bytes
                .get(8..8 + length)
                .ok_or("Truncated record contents")?,
        );
        bytes = &bytes[8 + length..];
    }
    Ok(rows)
}

fn layer(root: &Path, scale: &str, name: &str, extension: &str) -> Result<Vec<u8>> {
    Ok(fs::read(
        root.join(scale)
            .join(name)
            .join(format!("ne_{scale}_{name}.{extension}")),
    )?)
}

fn paths(bytes: &[u8]) -> Result<Paths> {
    let mut output = Vec::new();
    for row in records(bytes)? {
        let shape = le32(row, 0)?;
        if shape == 0 {
            continue;
        }
        if !matches!(shape, 3 | 5) {
            return Err("Expected a polyline or polygon layer".into());
        }
        let n = le32(row, 36)?;
        let total = le32(row, 40)?;
        let data_start = 44 + 4 * n;
        if data_start + 16 * total > row.len() {
            return Err("Truncated polyline".into());
        }
        for part in 0..n {
            let start = le32(row, 44 + 4 * part)?;
            let end = if part + 1 == n {
                total
            } else {
                le32(row, 48 + 4 * part)?
            };
            if start > end || end > total {
                return Err("Invalid shapefile part".into());
            }
            let mut points = Vec::with_capacity(end - start);
            for i in start..end {
                points.push(xy(&row[data_start + 16 * i..])?);
            }
            output.push(points);
        }
    }
    Ok(output)
}

fn u32_le(out: &mut impl Write, n: usize) -> io::Result<()> {
    out.write_all(&(n as u32).to_le_bytes())
}

fn point(out: &mut impl Write, xy: Point) -> io::Result<()> {
    for angle in xy {
        out.write_all(&((angle * 100_000.).round() as i32).to_le_bytes())?;
    }
    Ok(())
}

fn varint(out: &mut impl Write, mut value: u32) -> io::Result<()> {
    while value >= 128 {
        out.write_all(&[(value as u8 & 127) | 128])?;
        value >>= 7;
    }
    out.write_all(&[value as u8])
}

fn polylines(out: &mut impl Write, paths: Paths) -> io::Result<()> {
    let paths: Paths = paths.into_iter().filter(|part| part.len() >= 2).collect();
    u32_le(out, paths.len())?;
    for path in paths {
        varint(out, path.len() as u32)?;
        let mut previous = [0; 2];
        for xy in path {
            for (angle, old) in xy.into_iter().zip(&mut previous) {
                let value = (angle * 100_000.).round() as i32;
                let delta = value - *old;
                varint(out, ((delta << 1) ^ (delta >> 31)) as u32)?;
                *old = value;
            }
        }
    }
    Ok(())
}

// Even-odd strips preserve islands and holes. The regional mesh uses narrow
// strips along the coast and merges fully covered cells inland.
fn land_mesh(rings: &Paths, latitude_step: f64, merge_rows: usize) -> Paths {
    const LON_STEP: f64 = 2.5;
    const COLS: i32 = 144;
    const WEST: i32 = -COLS / 2;
    let n = (90. / latitude_step) as i32;
    let mut edges = vec![Vec::new(); (2 * n) as usize];
    for edge in rings.iter().flat_map(|ring| ring.windows(2)) {
        let [a, b] = [edge[0], edge[1]];
        let south = a[1].min(b[1]);
        let north = a[1].max(b[1]);
        let strip = |latitude: f64| (latitude / latitude_step - 0.5).ceil() as i32;
        let start = (strip(south).max(-n) + n) as usize;
        let end = (strip(north).min(n) + n) as usize;
        for bucket in &mut edges[start..end] {
            bucket.push(edge);
        }
    }
    let mut strips = Vec::new();
    let mut crossings = Vec::new();
    let mut solid = [None; COLS as usize];
    for (row, edges) in edges.into_iter().enumerate() {
        let strip = row as i32 - n;
        let bottom = f64::from(strip) * latitude_step;
        let top = bottom + latitude_step;
        let middle = (bottom + top) * 0.5;
        crossings.clear();
        for edge in edges {
            let [a, b] = [edge[0], edge[1]];
            let min = a[1].min(b[1]);
            let max = a[1].max(b[1]);
            let x = |y: f64| a[0] + (b[0] - a[0]) * (y.clamp(min, max) - a[1]) / (b[1] - a[1]);
            crossings.push([x(middle), x(bottom), x(top)]);
        }
        crossings.sort_unstable_by(|a, b| a[0].total_cmp(&b[0]));
        let mut covered = [false; COLS as usize];
        for sides in crossings.chunks_exact(2) {
            let [left, right] = [sides[0], sides[1]];
            let start = ((left[1].min(left[2]) / LON_STEP).floor() as i32).max(WEST);
            let end = ((right[1].max(right[2]) / LON_STEP).ceil() as i32).min(-WEST);
            for i in start..end {
                let low = f64::from(i) * LON_STEP;
                let high = low + LON_STEP;
                let x = [left[1], right[1], left[2], right[2]]
                    .map(|longitude| longitude.clamp(low, high));
                if x == [low, high, low, high] {
                    covered[(i - WEST) as usize] = true;
                } else if x[1] > x[0] || x[3] > x[2] {
                    strips.push(vec![
                        [x[0], bottom],
                        [x[1], bottom],
                        [x[2], top],
                        [x[3], top],
                    ]);
                }
            }
        }
        for (column, (covered, solid)) in covered.into_iter().zip(&mut solid).enumerate() {
            if covered {
                solid.get_or_insert(bottom);
            }
            if !covered || (row + 1) % merge_rows == 0 {
                if let Some(start) = solid.take() {
                    let end = if covered { top } else { bottom };
                    let low = f64::from(column as i32 + WEST) * LON_STEP;
                    let high = low + LON_STEP;
                    strips.push(vec![[low, start], [high, start], [low, end], [high, end]]);
                }
            }
        }
    }
    strips
}

fn places(out: &mut impl Write, root: &Path) -> Result<()> {
    let shp = layer(root, "10m", "populated_places_simple", "shp")?;
    let dbf = layer(root, "10m", "populated_places_simple", "dbf")?;
    let rows = records(&shp)?;
    let header = u16::from_le_bytes(dbf[8..10].try_into()?) as usize;
    let stride = u16::from_le_bytes(dbf[10..12].try_into()?) as usize;
    let mut fields = Vec::new();
    let mut offset = 1;
    for entry in dbf[32..header].chunks_exact(32) {
        let name = std::str::from_utf8(&entry[..11])?.trim_matches('\0');
        let width = entry[16] as usize;
        fields.push((name, offset..offset + width));
        offset += width;
    }
    let field = |name| {
        fields
            .iter()
            .find(|(key, _)| *key == name)
            .map(|(_, range)| range.clone())
            .ok_or_else(|| format!("Missing DBF field {name}"))
    };
    let name = field("name")?;
    let country = field("adm0name")?;
    let region = field("adm1name")?;
    let rank = field("scalerank")?;
    let mut entries = Vec::new();
    for (row, entry) in rows.into_iter().zip(dbf[header..].chunks_exact(stride)) {
        if entry[0] == b'*' || le32(row, 0)? != 1 {
            continue;
        }
        let text = |range: std::ops::Range<usize>| {
            String::from_utf8_lossy(&entry[range]).trim().to_owned()
        };
        let name = text(name.clone());
        if name.is_empty() {
            continue;
        }
        entries.push((
            text(rank.clone()).parse::<u8>()?,
            name,
            text(region.clone()),
            text(country.clone()),
            xy(&row[4..])?,
        ));
    }
    entries.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
    u32_le(out, entries.len())?;
    for (_, name, region, country, xy) in entries {
        point(out, xy)?;
        for text in [name, region, country] {
            u32_le(out, text.len())?;
            out.write_all(text.as_bytes())?;
        }
    }
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args_os().collect();
    if args.len() != 3 {
        return Err("Usage: map_prep <Natural Earth directory> <output.lxmap>".into());
    }
    let input = Path::new(&args[1]);
    let output = Path::new(&args[2]);
    let mut bytes = b"LXMAP03\0".to_vec();
    for (scale, step, merge) in [("110m", 0.5, 1), ("50m", 0.03125, 4)] {
        let land = paths(&layer(input, scale, "land", "shp")?)?;
        polylines(&mut bytes, land_mesh(&land, step, merge))?;
    }
    for scale in ["110m", "50m", "10m"] {
        for name in [
            "coastline",
            "admin_0_boundary_lines_land",
            "admin_1_states_provinces_lines",
        ] {
            let lines = if scale == "110m" && name.starts_with("admin_1") {
                Vec::new()
            } else {
                paths(&layer(input, scale, name, "shp")?)?
            };
            polylines(&mut bytes, lines)?;
        }
    }
    places(&mut bytes, input)?;
    fs::write(output, &bytes)?;
    println!("{} bytes -> {}", bytes.len(), output.display());
    Ok(())
}
