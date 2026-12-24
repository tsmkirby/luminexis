use super::*;
use crate::{
    LibraryState, MapState,
    map::{
        Camera, Clusters, Marker, ZOOM_MAX, ZOOM_MIN,
        data::{self, Earth, Place},
        hit,
        tiles::TileSettings,
        viewport::Viewport,
    },
};
use lx_library::{Coordinate, Facet, PhotoId, Result, Track};

#[derive(Default)]
pub(super) struct Workspace {
    camera: Camera,
    viewport: Option<Viewport>,
    places: Vec<Place>,
    found: Vec<usize>,
    index: Clusters,
    pub(super) index_revision: Option<u64>,
    markers: Vec<Marker>,
    size: [u32; 2],
    dirty: bool,
    zoom_target: Option<(f64, [f64; 2])>,
    zoom_tick: Option<Instant>,
    targets: Vec<PhotoId>,
}

impl Workspace {
    fn size(&self) -> [f64; 2] {
        self.size.map(f64::from)
    }
}

impl Controller {
    fn map_settings(&self) -> PathBuf {
        self.touch_sample_path.with_file_name("map.json")
    }

    pub(super) fn wire_map(self: &Rc<Self>, ui: &MainWindow) {
        let state = ui.global::<MapState>();
        state.set_available(true);
        let c = self.clone();
        state.on_open(move || c.open_map());
        let c = self.clone();
        state.on_close(move |destination| c.close_map(destination == 0));
        let c = self.clone();
        state.on_pan(move |dx, dy| {
            let mut map = c.map.borrow_mut();
            let size = map.size();
            if size[0].min(size[1]) < 1. || !dx.is_finite() || !dy.is_finite() {
                return;
            }
            map.camera.pan(size, f64::from(dx), f64::from(dy));
            map.dirty = true;
        });
        let c = self.clone();
        state.on_zoom(move |delta, x, y| {
            let Some(ui) = c.ui.upgrade() else {
                return;
            };
            let mut map = c.map.borrow_mut();
            let size = map.size();
            if size[0].min(size[1]) < 1. || !delta.is_finite() {
                return;
            }
            let pointer = [f64::from(x), f64::from(y)];
            if ui.get_reduce_motion() {
                map.camera.zoom_by(f64::from(delta), size, pointer);
                map.zoom_target = None;
                map.dirty = true;
            } else {
                let from = map
                    .zoom_target
                    .map_or(map.camera.zoom, |(target, _)| target);
                let target = (from + f64::from(delta)).clamp(ZOOM_MIN, ZOOM_MAX);
                map.zoom_target = Some((target, pointer));
                map.zoom_tick.get_or_insert_with(Instant::now);
            }
        });
        let c = self.clone();
        state.on_reset(move || {
            let mut map = c.map.borrow_mut();
            map.camera = Camera::default();
            map.zoom_target = None;
            map.zoom_tick = None;
            map.dirty = true;
        });
        let c = self.clone();
        state.on_pick(move |x, y| {
            let marker = hit(&c.map.borrow().markers, [f64::from(x), f64::from(y)]);
            if let Some(marker) = marker {
                c.map_filter(Some(marker.cell));
            }
        });
        let c = self.clone();
        state.on_clear(move || c.map_filter(None));
        let c = self.clone();
        state.on_drop_photos(move |x, y| {
            let position = {
                let map = c.map.borrow();
                map.camera
                    .unproject(map.size(), [f64::from(x), f64::from(y)])
            };
            if let Some(position) = position {
                c.assign_location(Some(position));
            }
        });
        let c = self.clone();
        state.on_set_coordinate(move |text| {
            let coordinate = text.split_once(',').and_then(|(latitude, longitude)| {
                Coordinate::new(
                    latitude.trim().parse().ok()?,
                    longitude.trim().parse().ok()?,
                )
            });
            if let Some(position) = coordinate {
                c.assign_location(Some(position));
            } else if let Some(ui) = c.ui.upgrade() {
                ui.global::<MapState>()
                    .set_message("Enter latitude and longitude, separated by a comma.".into());
            }
        });
        let c = self.clone();
        state.on_remove_location(move || c.assign_location(None));
        let c = self.clone();
        state.on_find_place(move |query| {
            let Some(ui) = c.ui.upgrade() else {
                return;
            };
            let state = ui.global::<MapState>();
            let mut map = c.map.borrow_mut();
            map.found = data::search(&map.places, query.as_str());
            state.set_place_index(-1);
            state.set_places(ModelRc::new(VecModel::from(
                map.found
                    .iter()
                    .map(|&i| SharedString::from(&map.places[i].name))
                    .collect::<Vec<_>>(),
            )));
        });
        let c = self.clone();
        state.on_preview_place(move |index| {
            let Some(ui) = c.ui.upgrade() else {
                return;
            };
            let mut map = c.map.borrow_mut();
            if let Some(&i) = map.found.get(index as usize) {
                map.camera = Camera {
                    centre: map.places[i].coordinate,
                    zoom: 6.,
                };
                map.zoom_target = None;
                map.zoom_tick = None;
                map.dirty = true;
                ui.global::<MapState>().set_place_index(index);
            }
        });
        let c = self.clone();
        state.on_apply_place(move || {
            let Some(ui) = c.ui.upgrade() else {
                return;
            };
            let index = ui.global::<MapState>().get_place_index() as usize;
            let coordinate = {
                let map = c.map.borrow();
                map.found.get(index).map(|&i| map.places[i].coordinate)
            };
            if let Some(coordinate) = coordinate {
                c.assign_location(Some(coordinate));
            }
        });
        let c = self.clone();
        state.on_apply_track(move |path, offset| {
            c.map_action(|model, selected| {
                let offset = if offset.trim().is_empty() {
                    None
                } else {
                    Some(
                        offset
                            .trim()
                            .parse::<chrono::FixedOffset>()?
                            .local_minus_utc()
                            / 60,
                    )
                };
                let path = Path::new(path.trim().trim_matches('"'));
                if !path.is_file() {
                    return Err("Choose a local GPX file.".into());
                }
                let gpx = std::fs::read_to_string(path)?;
                let track = Track::parse(&gpx)?;
                let updates: Vec<_> = selected
                    .iter()
                    .filter_map(|id| {
                        let metadata = &model.photos.get(id)?.file.metadata;
                        track
                            .match_photo(metadata, offset, 300_000_000)
                            .map(|coordinate| (*id, Some(coordinate)))
                    })
                    .collect();
                if !updates.is_empty() {
                    model.set_locations(&updates)?;
                }
                Ok(format!(
                    "Matched {} of {} selected photos.",
                    updates.len(),
                    selected.len()
                ))
            });
        });
        let c = self.clone();
        state.on_toggle_streets(move || {
            let Some(ui) = c.ui.upgrade() else {
                return;
            };
            let state = ui.global::<MapState>();
            let settings = TileSettings {
                opted_in: !state.get_street_opt_in(),
            };
            match settings.save(&c.map_settings()) {
                Ok(()) => state.set_street_opt_in(settings.opted_in),
                Err(error) => state.set_message(error.to_string().into()),
            }
        });
    }

    fn open_map(&self) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        let state = ui.global::<MapState>();
        state.set_message(SharedString::default());
        if let Err(error) = self.ensure_library() {
            state.set_message(error.to_string().into());
        }
        state.set_active(true);
        ui.set_settings_open(false);
        state.set_street_opt_in(TileSettings::load(&self.map_settings()).opted_in);
        let mut map = self.map.borrow_mut();
        map.found.clear();
        state.set_place_index(-1);
        state.set_places(ModelRc::default());
        if map.viewport.is_none() {
            if let Some(core) = crate::library_viewport::engine_core() {
                let mut earth = match Earth::open() {
                    Ok(earth) => earth,
                    Err(error) => {
                        state.set_data_message(error.to_string().into());
                        Earth::default()
                    }
                };
                map.places = std::mem::take(&mut earth.places);
                map.viewport = crate::library_viewport::catch_shared_gpu(|| Viewport::new(core, earth)).ok();
            } else {
                state.set_data_message("Map needs the shared wgpu renderer.".into());
            }
        }
        map.dirty = true;
        map.targets = self
            .library
            .borrow()
            .as_ref()
            .map_or_else(Vec::new, |lib| targets(&lib.model));
        drop(map);
        self.sync_map_selection(&ui);
        ui.invoke_focus_keys();
    }

    pub(super) fn close_map(&self, library: bool) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        ui.global::<MapState>().set_active(false);
        ui.set_color_mode(false);
        if ui.get_library_mode() != library {
            self.toggle_library();
        } else if library {
            if let Some(lib) = self.library.borrow_mut().as_mut() {
                lib.show(&ui, true);
            }
        }
        ui.invoke_focus_keys();
    }

    fn sync_map_selection(&self, ui: &MainWindow) {
        let state = ui.global::<MapState>();
        let lib = self.library.borrow();
        let Some(lib) = lib.as_ref() else {
            return;
        };
        let model = &lib.model;
        let map = self.map.borrow();
        let ids = &map.targets;
        let photo = (ids.len() == 1)
            .then(|| model.photos.get(&ids[0]))
            .flatten();
        let thumbnail = photo.and_then(|photo| lib.map_thumbnail(photo.id));
        state.set_drag_preview_ready(thumbnail.is_some());
        state.set_drag_preview(thumbnail.unwrap_or_default());
        let title = if let Some(photo) = photo {
            photo
                .file
                .path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        } else if ids.is_empty() {
            "No photos selected".into()
        } else {
            format!("{} selected photos", ids.len())
        };
        state.set_selected_label(title.into());
        state.set_selected_count(ids.len() as i32);
        state.set_match_count(model.order.len() as i32);
        state.set_location_filter(model.chips.iter().any(|chip| chip.facet == Facet::Location));
        state.set_coordinate(
            photo
                .and_then(|photo| photo.file.metadata.gps)
                .map(|gps| format!("{:.6}, {:.6}", gps.latitude(), gps.longitude()))
                .unwrap_or_default()
                .into(),
        );
    }

    fn map_filter(&self, cell: Option<lx_library::MapCell>) {
        self.map_action(|model, _| {
            model.map_selection(cell)?;
            if cell.is_some() {
                self.map.borrow_mut().targets = targets(model);
            }
            Ok(String::new())
        });
    }

    fn assign_location(&self, position: Option<Coordinate>) {
        self.map_action(|model, ids| {
            if ids.is_empty() {
                return Err("Select photos before changing their GPS.".into());
            }
            let updates: Vec<_> = ids.iter().map(|&id| (id, position)).collect();
            model.set_locations(&updates)?;
            let action = if position.is_some() {
                "Assigned GPS to"
            } else {
                "Removed GPS from"
            };
            Ok(format!("{action} {} photos.", updates.len()))
        });
    }

    fn map_action(
        &self,
        action: impl FnOnce(&mut crate::library::LibraryModel, &[PhotoId]) -> Result<String>,
    ) {
        let Some(ui) = self.ui.upgrade().filter(MainWindow::get_map_mode) else {
            return;
        };
        let state = ui.global::<MapState>();
        let targets = self.map.borrow().targets.clone();
        let outcome = {
            let mut library = self.library.borrow_mut();
            let Some(lib) = library.as_mut() else {
                return;
            };
            let result = action(&mut lib.model, &targets);
            ui.global::<LibraryState>()
                .set_search_text(lib.model.query_text().into());
            result
        };
        self.sync_map_selection(&ui);
        state.set_message(outcome.unwrap_or_else(|error| error.to_string()).into());
        self.map.borrow_mut().dirty = true;
    }

    pub(super) fn pump_map(&self) -> bool {
        let Some(ui) = self.ui.upgrade().filter(MainWindow::get_map_mode) else {
            return false;
        };
        let state = ui.global::<MapState>();
        let mut map = self.map.borrow_mut();
        let desired = [
            ui.get_map_stage_width() as u32,
            ui.get_map_stage_height() as u32,
        ];
        if desired[0].min(desired[1]) < 8 {
            return false;
        }
        if desired != map.size {
            map.size = desired;
            state.set_stage_width(desired[0] as f32);
            state.set_stage_height(desired[1] as f32);
            map.dirty = true;
        }
        if let Some((target, pointer)) = map.zoom_target {
            let now = Instant::now();
            let elapsed = now
                .duration_since(map.zoom_tick.unwrap_or(now))
                .as_secs_f64();
            if elapsed >= 0.008 {
                let remaining = target - map.camera.zoom;
                let delta = if remaining.abs() < 0.007 {
                    map.zoom_target = None;
                    map.zoom_tick = None;
                    remaining
                } else {
                    map.zoom_tick = Some(now);
                    remaining * (1. - (-elapsed / 0.045).exp())
                };
                let size = map.size();
                map.camera.zoom_by(delta, size, pointer);
                map.dirty = true;
            }
        }
        let mut selection = None;
        if let Some(lib) = self.library.borrow().as_ref() {
            if map.index_revision != Some(lib.model.locations_revision) {
                map.index = Clusters::build(lib.model.index.coordinates());
                map.index_revision = Some(lib.model.locations_revision);
                map.dirty = true;
            }
            selection = lib
                .model
                .chips
                .iter()
                .find(|chip| chip.facet == Facet::Location && !chip.negated)
                .and_then(lx_library::Chip::location_cell);
        }
        if !map.dirty {
            return false;
        }
        map.dirty = false;
        let camera = map.camera;
        let size = map.size;
        let Workspace {
            viewport,
            index,
            markers,
            ..
        } = &mut *map;
        index.markers(camera, size.map(f64::from), markers);
        let Some(viewport) = viewport else {
            return false;
        };
        match crate::library_viewport::catch_shared_gpu(|| viewport.render(camera, size, markers, selection))
            .map_err(|error| error)
            .and_then(|texture| Image::try_from(texture).map_err(|error| format!("{error:?}")))
        {
            Ok(image) => state.set_frame(image),
            Err(error) => {
                state.set_data_message(format!("Map viewport: {error}").into());
                return false;
            }
        }
        let label = match camera.morph() {
            0. => "Globe".into(),
            1. => format!("Map  ·  z{:.1}", camera.zoom),
            _ => "Globe → Map".into(),
        };
        state.set_scale_label(label.into());
        state.set_frame_id(state.get_frame_id().wrapping_add(1));
        true
    }
}

fn targets(model: &crate::library::LibraryModel) -> Vec<PhotoId> {
    if model.selection.ids().is_empty() {
        model.culler.selected.into_iter().collect()
    } else {
        model.selection.ids().iter().copied().collect()
    }
}
