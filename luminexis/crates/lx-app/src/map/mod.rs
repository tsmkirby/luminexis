use lx_library::{Coordinate, MapCell};
use std::collections::BTreeMap;

pub(super) mod data;
pub mod tiles;
pub(super) mod viewport;

pub(crate) const ZOOM_MIN: f64 = 0.;
pub(crate) const ZOOM_MAX: f64 = 17.;
const MORPH_START: f64 = 0.55;
const MORPH_END: f64 = 2.35;

pub(crate) fn wrap(delta: f64) -> f64 {
    (delta + 0.5).rem_euclid(1.) - 0.5
}

#[derive(Clone, Copy)]
pub(crate) struct Camera {
    pub centre: Coordinate,
    pub zoom: f64,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            centre: Coordinate::new(27., 5.).unwrap(),
            zoom: 0.,
        }
    }
}

impl Camera {
    pub fn morph(self) -> f64 {
        let t = ((self.zoom - MORPH_START) / (MORPH_END - MORPH_START)).clamp(0., 1.);
        t * t * (3. - 2. * t)
    }

    pub fn scale(self, size: [f64; 2]) -> f64 {
        size[0].min(size[1]) * 2.64 * self.zoom.exp2()
    }

    pub fn zoom_by(&mut self, delta: f64, size: [f64; 2], pointer: [f64; 2]) {
        let was_flat = self.morph() == 1.;
        let anchor = was_flat.then(|| self.unproject(size, pointer)).flatten();
        self.zoom = (self.zoom + delta).clamp(ZOOM_MIN, ZOOM_MAX);
        if let Some(anchor) = anchor.filter(|_| self.morph() == 1.) {
            let [x, y] = anchor.mercator();
            let scale = self.scale(size);
            self.centre = Coordinate::from_mercator(
                x - (pointer[0] - size[0] / 2.) / scale,
                y - (pointer[1] - size[1] / 2.) / scale,
            );
        }
    }

    pub fn pan(&mut self, size: [f64; 2], dx: f64, dy: f64) {
        let scale = self.scale(size);
        let [x, y] = self.centre.mercator();
        let latitude = self.centre.latitude().to_radians();
        let longitude_scale = (latitude.cos().max(0.15) - 1.) * (1. - self.morph()) + 1.;
        self.centre = Coordinate::from_mercator(
            x - dx / (scale * longitude_scale),
            y - dy / (scale * longitude_scale),
        );
    }

    pub fn project(self, size: [f64; 2], coord: Coordinate) -> ([f64; 2], f64) {
        let [x, y] = coord.mercator();
        let [cx, cy] = self.centre.mercator();
        let (sin_lat, cos_lat) = coord.latitude().to_radians().sin_cos();
        let (sin_pitch, cos_pitch) = self.centre.latitude().to_radians().sin_cos();
        let dx = wrap(x - cx);
        let (sin_lon, cos_lon) = (dx * std::f64::consts::TAU).sin_cos();
        let tau = std::f64::consts::TAU;
        let globe_x = cos_lat * sin_lon / tau;
        let globe_y = (cos_lat * cos_lon * sin_pitch - sin_lat * cos_pitch) / tau;
        let facing = sin_lat * sin_pitch + cos_lat * cos_lon * cos_pitch;
        let morph = self.morph();
        let scale = self.scale(size);
        let xy = [
            size[0] / 2. + (globe_x + morph * (dx - globe_x)) * scale,
            size[1] / 2. + (globe_y + morph * (y - cy - globe_y)) * scale,
        ];
        (xy, facing)
    }

    pub fn unproject(self, size: [f64; 2], pixel: [f64; 2]) -> Option<Coordinate> {
        if size.iter().any(|&side| side < 1.)
            || pixel
                .iter()
                .zip(size)
                .any(|(&value, edge)| !(0. ..=edge).contains(&value))
        {
            return None;
        }
        let scale = self.scale(size);
        let dx = (pixel[0] - size[0] / 2.) / scale;
        let dy = (pixel[1] - size[1] / 2.) / scale;
        let [cx, cy] = self.centre.mercator();
        if self.morph() == 1. {
            return (0. ..=1.)
                .contains(&(cy + dy))
                .then(|| Coordinate::from_mercator(cx + dx, cy + dy));
        }
        let [gx, gy] = [dx, -dy].map(|value| value * std::f64::consts::TAU);
        let squared = gx * gx + gy * gy;
        if self.morph() == 0. && squared > 1. {
            return None;
        }
        let (sin_pitch, cos_pitch) = self.centre.latitude().to_radians().sin_cos();
        let z = (1. - squared).max(0.).sqrt();
        let globe_lat = (gy * cos_pitch + z * sin_pitch).clamp(-1., 1.).asin();
        let globe_lon = gx.atan2(z * cos_pitch - gy * sin_pitch);
        if self.morph() == 0. {
            let longitude = (cx + globe_lon / std::f64::consts::TAU).rem_euclid(1.) * 360. - 180.;
            return Coordinate::new(globe_lat.to_degrees(), longitude);
        }
        // Newton inversion of the same blended projection. The visible centre
        // remains locally invertible throughout the transition.
        let mut x = cx + dx;
        let mut y = cy + dy;
        let eps = 1e-6;
        for _ in 0..12 {
            let coordinate = Coordinate::from_mercator(x, y);
            let (p, face) = self.project(size, coordinate);
            let error = [pixel[0] - p[0], pixel[1] - p[1]];
            if error[0].hypot(error[1]) < 0.05 {
                return (visibility(self.morph(), face) > 0.5).then_some(coordinate);
            }
            let (px, _) = self.project(size, Coordinate::from_mercator(x + eps, y));
            let (py, _) = self.project(size, Coordinate::from_mercator(x, y + eps));
            let [a, b, c, d] = [px[0] - p[0], py[0] - p[0], px[1] - p[1], py[1] - p[1]];
            let determinant = a * d - b * c;
            if determinant.abs() < 1e-12 {
                break;
            }
            x += eps * (error[0] * d - error[1] * b) / determinant;
            y += eps * (error[1] * a - error[0] * c) / determinant;
        }
        None
    }
}

fn visibility(morph: f64, depth: f64) -> f64 {
    if morph == 1. {
        return 1.;
    }
    let edge = ((depth + morph * morph * 1.08) / 0.08).clamp(0., 1.);
    edge * edge * (3. - 2. * edge)
}

#[derive(Clone, Copy)]
struct Cluster {
    cell: MapCell,
    gps: Coordinate,
    count: u32,
}

#[derive(Clone, Copy)]
pub(crate) struct Marker {
    pub cell: MapCell,
    pub xy: [f64; 2],
    pub count: u32,
    pub alpha: f64,
    pub radius: f64,
}

#[derive(Default)]
pub(crate) struct Clusters {
    levels: Vec<Vec<Cluster>>,
}

impl Clusters {
    pub fn build(photos: impl IntoIterator<Item = Coordinate>) -> Self {
        let photos: Vec<_> = photos
            .into_iter()
            .map(|gps| (gps, MapCell::at(MapCell::MAX_ZOOM, gps)))
            .collect();
        let levels = (0..=MapCell::MAX_ZOOM)
            .map(|zoom| {
                let mut cells = BTreeMap::<(u32, u32), (u32, f64, f64)>::new();
                let shift = MapCell::MAX_ZOOM - zoom;
                for &(gps, finest) in &photos {
                    let totals = cells
                        .entry((finest.y >> shift, finest.x >> shift))
                        .or_default();
                    totals.0 += 1;
                    totals.1 += gps.latitude();
                    totals.2 += gps.longitude();
                }
                cells
                    .into_iter()
                    .map(|((y, x), (count, lat, lon))| Cluster {
                        cell: MapCell { zoom, x, y },
                        gps: Coordinate::new(lat / f64::from(count), lon / f64::from(count))
                            .unwrap(),
                        count,
                    })
                    .collect()
            })
            .collect();
        Self { levels }
    }

    pub fn markers(&self, camera: Camera, size: [f64; 2], out: &mut Vec<Marker>) {
        out.clear();
        let scale = camera.scale(size);
        let morph = camera.morph();
        let spacing = 104. + (52. - 104.) * morph;
        let level = (scale / spacing)
            .log2()
            .clamp(0., f64::from(MapCell::MAX_ZOOM));
        let lo = level.floor() as usize;
        let t = ((level.fract() - 0.7) / 0.3).clamp(0., 1.);
        let crossfade = t * t * (3. - 2. * t);
        for (i, opacity) in [(lo, 1. - crossfade), (lo + 1, crossfade)] {
            let Some(level) = self.levels.get(i).filter(|_| opacity > 0.) else {
                continue;
            };
            let visible = if morph == 1. {
                let [_, y] = camera.centre.mercator();
                let radius = (size[1] / 2. + 24.) / scale;
                let n = (1u32 << i) as f64;
                let lo = ((y - radius) * n).floor();
                let hi = ((y + radius) * n).floor();
                &level[level.partition_point(|c| f64::from(c.cell.y) < lo)
                    ..level.partition_point(|c| f64::from(c.cell.y) <= hi)]
            } else {
                level
            };
            for &cluster in visible {
                let (xy, facing) = camera.project(size, cluster.gps);
                let alpha = opacity * visibility(morph, facing);
                if alpha <= 0.
                    || xy
                        .iter()
                        .zip(size)
                        .any(|(&p, edge)| p < -24. || p > edge + 24.)
                {
                    continue;
                }
                let radius = if cluster.count == 1 {
                    5.
                } else {
                    (7. + 1.65 * f64::from(cluster.count).ln()).min(19.)
                };
                out.push(Marker {
                    cell: cluster.cell,
                    count: cluster.count,
                    xy,
                    alpha,
                    radius,
                });
            }
        }
    }
}

pub(crate) fn hit(markers: &[Marker], xy: [f64; 2]) -> Option<Marker> {
    markers
        .iter()
        .copied()
        .filter_map(|marker| {
            let d = (xy[0] - marker.xy[0]).hypot(xy[1] - marker.xy[1]);
            (d <= marker.radius + 4. && marker.alpha >= 0.45).then_some((marker, d / marker.alpha))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(marker, _)| marker)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clusters_split_and_visible_members_preserve_the_total() {
        let photos = [-0.9, -0.6, 0.4, 0.7].map(|lon| Coordinate::new(25., 5. + lon).unwrap());
        let index = Clusters::build(photos);
        let size = [1500., 950.];
        let mut markers = Vec::new();
        index.markers(Camera::default(), size, &mut markers);
        assert_eq!(markers.len(), 1);
        assert_eq!(markers[0].count, 4);
        assert_eq!(hit(&markers, markers[0].xy).unwrap().count, 4);
        index.markers(
            Camera {
                centre: Coordinate::new(25., 5.).unwrap(),
                zoom: 5.,
            },
            size,
            &mut markers,
        );
        assert!(markers.len() > 1);
        assert!(
            (markers
                .iter()
                .map(|m| f64::from(m.count) * m.alpha)
                .sum::<f64>()
                - 4.)
                .abs()
                < 1e-12
        );
    }

    #[test]
    fn morph_position_and_velocity_are_continuous_at_both_boundaries() {
        let size = [1500., 950.];
        let centre = Coordinate::new(35., 177.).unwrap();
        let point = Coordinate::new(36., -179.).unwrap();
        let screen = |zoom| Camera { centre, zoom }.project(size, point).0;
        for edge in [MORPH_START, MORPH_END] {
            let eps = 1e-5;
            let [before, at, after] = [screen(edge - eps), screen(edge), screen(edge + eps)];
            for axis in 0..2 {
                assert!((after[axis] - before[axis]).abs() < 0.01);
                assert!(((after[axis] - at[axis]) - (at[axis] - before[axis])).abs() < 1e-6);
            }
        }
        let mut last: Option<[f64; 2]> = None;
        for i in 0..=480 {
            let camera = Camera {
                centre,
                zoom: f64::from(i) / 160.,
            };
            let (current, _) = camera.project(size, point);
            if let Some(last) = last {
                assert!((current[0] - last[0]).hypot(current[1] - last[1]) < 3.);
            }
            let inverse = camera.unproject(size, current).unwrap();
            let (reprojected, _) = camera.project(size, inverse);
            assert!((current[0] - reprojected[0]).hypot(current[1] - reprojected[1]) < 0.05);
            last = Some(current);
        }
    }
}
