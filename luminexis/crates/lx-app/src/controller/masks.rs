//! Develop scope, mask tools and history transactions.

use super::{Controller, MainWindow};
use crate::{MaskParameter, MaskTreeRow};
use crate::worker::{MaskThumbnail, MaskThumbnails, PhotoFrame};
use crate::{masks, worker::Req};
use lx_mask::{Mode, Pos, Shape, Stroke};
use lx_semantic::{Grade, GradeRange, masks::{AiKind, Component, Layer, Raster, Source, tree_order}};
use slint::{Image, Model, ModelRc, Rgba8Pixel, SharedPixelBuffer, SharedString, VecModel};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

#[derive(Default)]
pub(super) struct Panel {
    selected: Option<u64>,
    component: Option<usize>,
    hovered: Option<usize>,
    hovered_row: Option<u64>,
    overlay: bool,
    adjustment_group: usize,
    move_targets: Vec<i32>,
    tool: Option<i32>,
    draft: Option<Draft>,
    live_value: bool,
    touch: Option<(f32, f32)>,
    consent: Option<(AiKind, Option<Pos>, String)>,
    pending: Option<(u64, u64, AiKind)>,
    token: u64,
    overlay_cache: Option<Overlay>,
    thumbnail_frame: Option<Arc<PhotoFrame>>,
    thumbnail_layers: Vec<Layer>,
    thumbnail_planes: Vec<Option<Arc<[f32]>>>,
    thumbnail_revision: u64,
}

struct Draft {
    points: Vec<Pos>,
    brush: Option<usize>,
}

struct Overlay {
    geometry: lx_semantic::geometry::Edit,
    id: u64,
    guide: Arc<lx_core::ImageF32>,
    layers: Vec<Layer>,
    component: Option<usize>,
}

fn local_grade(layer: &Layer, keys: [&str; 3]) -> Grade {
    let [hue, chroma, luminance] = keys.map(|key| f64::from(layer.adjustments.local_value(key)));
    Grade { hue, chroma, luminance }
}

impl Controller {
    pub(super) fn wire_masks(self: &Rc<Self>, ui: &MainWindow) {
        ui.set_local_defringe(cfg!(feature = "local-defringe"));
        ui.set_mask_wb_presets(ModelRc::new(VecModel::from(
            lx_semantic::wb::MASK_PRESETS.iter().map(|preset| SharedString::from(preset.label()))
                .collect::<Vec<_>>(),
        )));
        let c = self.clone();
        ui.on_mask_action(move |name, value| c.mask_action(&name, value));
        let c = self.clone();
        ui.on_mask_value(move |name, value, commit| c.mask_value(&name, value, commit));
        let c = self.clone();
        ui.on_mask_pointer(move |phase, x, y| c.mask_pointer(phase, [x, y]));
        let c = self.clone();
        ui.on_mask_grade_drag(move |index, x, y| {
            c.edit_mask_grade(index, false, |grade| {
                let (x, y) = (f64::from(x), f64::from(y));
                grade.chroma = x.hypot(y).min(1.0);
                if grade.chroma > 0.0 {
                    grade.hue = x.atan2(-y).to_degrees().rem_euclid(360.0);
                }
            });
        });
        let c = self.clone();
        ui.on_mask_grade_finish(move |commit| c.finish_mask_grade(commit));
        let c = self.clone();
        ui.on_mask_grade_reset(move |index| c.edit_mask_grade(index, true, |grade| *grade = Grade::default()));
        let c = self.clone();
        ui.on_mask_grade_nudge(move |index, x, y, luminance| {
            c.edit_mask_grade(index, true, |grade| {
                if luminance {
                    grade.luminance += f64::from(y) * 0.01;
                } else {
                    let angle = grade.hue.to_radians();
                    let x = grade.chroma * angle.sin() + f64::from(x) * 0.01;
                    let y = grade.chroma * angle.cos() + f64::from(y) * 0.01;
                    grade.hue = x.atan2(y).to_degrees().rem_euclid(360.0);
                    grade.chroma = x.hypot(y);
                }
            });
        });
        let c = self.clone();
        ui.on_mask_grade_value(move |index, field, text| {
            let Ok(value) = text.trim().parse::<f64>() else { return };
            if !value.is_finite() { return; }
            c.edit_mask_grade(index, true, |grade| match field {
                0 => grade.hue = value,
                1 => grade.chroma = value,
                2 => grade.luminance = value,
                _ => {}
            });
        });
    }

    fn edit_mask_grade(&self, index: i32, commit: bool, edit: impl FnOnce(&mut Grade)) {
        let Some(&keys) = masks::adjustments::WHEELS.get(index as usize) else { return };
        let Some(id) = self.masks.borrow().selected else { return };
        let mut inner = self.inner.borrow_mut();
        let Some(layer) = inner.state.mask_layers.iter_mut().find(|layer| layer.id == id) else { return };
        let mut grade = local_grade(layer, keys);
        edit(&mut grade);
        for (key, value) in keys.into_iter().zip([
            grade.hue.rem_euclid(360.0), grade.chroma.clamp(0.0, 1.0), grade.luminance.clamp(-1.0, 1.0),
        ]) {
            layer.adjustments.set_local_value(key, value as f32);
        }
        drop(inner);
        self.masks.borrow_mut().live_value = !commit;
        if commit {
            self.commit_current();
        } else {
            self.sync_render(false, Instant::now());
            self.show_masks();
        }
    }

    fn finish_mask_grade(&self, commit: bool) {
        if !std::mem::take(&mut self.masks.borrow_mut().live_value) {
            return;
        }
        if commit {
            self.commit_current();
        } else {
            let state = self.inner.borrow().history.as_ref().map(|history| history.current());
            if let Some(state) = state {
                self.inner.borrow_mut().state.mask_layers = state.mask_layers;
                self.sync_render(false, Instant::now());
                self.show_masks();
            }
        }
    }

    pub(super) fn reset_masks(&self) {
        let panel = self.masks.borrow();
        let token = panel.token;
        let thumbnail_revision = panel.thumbnail_revision.wrapping_add(1);
        drop(panel);
        *self.masks.borrow_mut() = Panel {
            token,
            thumbnail_revision,
            ..Panel::default()
        };
        if let Some(ui) = self.ui.upgrade() {
            ui.set_mask_license("".into());
            ui.set_mask_message("".into());
            ui.set_mask_overlay_visible(false);
            ui.set_mask_thumbnails(ModelRc::default());
        }
        self.show_masks();
    }

    pub(super) fn show_masks(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let inner = self.inner.borrow();
        let layers = &inner.state.mask_layers;
        let mut panel = self.masks.borrow_mut();
        let selected = panel
            .selected
            .and_then(|id| layers.iter().position(|layer| layer.id == id));
        let layer = selected.and_then(|i| layers.get(i));
        if selected.is_none() {
            panel.selected = None;
            panel.component = None;
            panel.hovered = None;
            panel.tool = None;
            panel.draft = None;
            panel.touch = None;
            panel.live_value = false;
        }
        if panel
            .pending
            .is_some_and(|(_, id, _)| !layers.iter().any(|layer| layer.id == id))
        {
            panel.pending = None;
        }
        let component =
            layer.and_then(|layer| panel.component.and_then(|i| layer.components.get(i)));
        ui.set_mask_layer(selected.map_or(-1, |i| i as i32));
        ui.set_mask_group_selected(layer.is_some_and(|layer| layer.group));
        ui.set_mask_component(component.map_or(-1, |_| panel.component.unwrap_or_default() as i32));
        ui.set_mask_scope(
            layer.map_or_else(|| "Global".into(), |layer| layer.name.as_str().into()),
        );
        ui.set_mask_enabled(layer.is_some_and(|layer| layer.enabled));
        ui.set_mask_inverted(layer.is_some_and(|layer| layer.invert));
        ui.set_mask_component_inverted(component.is_some_and(|c| c.invert));
        ui.set_mask_operation(component.map_or(0, |c| match c.mode {
            Mode::Add => 0,
            Mode::Subtract => 1,
            Mode::Intersect => 2,
        }));
        ui.set_mask_opacity(layer.map_or(1.0, |layer| layer.opacity));
        ui.set_mask_refine(layer.map_or(0.0, |layer| layer.refine));
        ui.set_mask_exposure(layer.map_or(0.0, |layer| layer.adjustments.exposure));
        ui.set_mask_sharpening(layer.map_or(0.0, |layer| layer.adjustments.sharpening));
        let feather = component.and_then(|c| feather(&c.source));
        ui.set_mask_has_feather(feather.is_some());
        ui.set_mask_feather(feather.unwrap_or_default());
        ui.set_mask_defringe(layer.map_or(0.0, |layer| layer.adjustments.defringe));
        ui.set_mask_adjustment_group(panel.adjustment_group as i32);
        ui.set_mask_wb_preset(layer.map_or(0, |layer| {
            layer.adjustments.local_value(masks::adjustments::WB_PRESET) as i32
        }));
        ui.set_mask_overlay_on(panel.overlay);
        ui.set_mask_drawing(panel.tool.is_some());
        sync_names(
            ui.get_mask_layers(),
            layers
                .iter()
                .map(|layer| SharedString::from(layer.name.as_str())),
            |model| ui.set_mask_layers(model),
        );
        let tree = tree_order(layers);
        let rows: Vec<_> = tree.iter().map(|&(index, depth, enabled)| {
            let layer = &layers[index];
            MaskTreeRow {
                index: index as i32, depth: depth as i32, group: layer.group, enabled,
                name: layer.name.as_str().into(),
            }
        }).collect();
        if !ui.get_mask_tree().iter().eq(rows.iter().cloned()) {
            ui.set_mask_tree(ModelRc::new(VecModel::from(rows)));
        }
        let targets: Vec<_> = std::iter::once(-1).chain(tree.iter().filter_map(|&(index, _, _)| {
            let target = &layers[index];
            let layer = layer?;
            (target.group && target.id != layer.id && !descends_from(layers, target.id, layer.id))
                .then_some(index as i32)
        })).collect();
        let current = layer.and_then(|layer| layer.parent);
        sync_names(ui.get_mask_targets(), targets.iter().map(|&index| {
            layers.get(index as usize).map_or_else(|| "Top level".into(), |layer| layer.name.as_str().into())
        }), |model| ui.set_mask_targets(model));
        ui.set_mask_move_target(targets.iter().position(|&index| {
            layers.get(index as usize).map(|target| target.id) == current
        }).unwrap_or_default() as i32);
        panel.move_targets = targets;
        let names = layer
            .into_iter()
            .flat_map(|layer| &layer.components)
            .map(|component| SharedString::from(label(&component.source)));
        sync_names(ui.get_mask_components(), names, |model| {
            ui.set_mask_components(model)
        });
        let range = component.map_or_else(Vec::new, |component| range_controls(&component.source));
        if !ui
            .get_mask_range_parameters()
            .iter()
            .eq(range.iter().cloned())
        {
            ui.set_mask_range_parameters(ModelRc::new(VecModel::from(range)));
        }
        let adjustments = layer.map_or_else(Vec::new, |layer| {
            masks::adjustments::controls(panel.adjustment_group)
                .into_iter()
                .map(|control| MaskParameter {
                    name: control.label.into(),
                    key: control.key.into(),
                    value: match control.key {
                        "basic.exposure" => layer.adjustments.exposure,
                        "sharpening" => layer.adjustments.sharpening,
                        key => layer.adjustments.local_value(key),
                    },
                    minimum: control.min,
                    maximum: control.max,
                    step: control.step,
                })
                .collect()
        });
        if !ui.get_mask_adjustment_parameters().iter().eq(adjustments.iter().cloned()) {
            ui.set_mask_adjustment_parameters(ModelRc::new(VecModel::from(adjustments)));
        }
        if panel.adjustment_group == 4 {
            let handles = layer.map_or_else(Vec::new, |layer| {
                GradeRange::ALL.into_iter().zip(masks::adjustments::WHEELS)
                    .map(|(range, keys)| super::v2::format_grade_handle(range, local_grade(layer, keys)))
                    .collect()
            });
            // Keep the TouchArea that owns the pointer alive throughout a drag.
            let model = ui.get_mask_grade_handles();
            if model.row_count() != handles.len() {
                ui.set_mask_grade_handles(ModelRc::new(VecModel::from(handles)));
            } else {
                for (index, handle) in handles.into_iter().enumerate() {
                    if model.row_data(index).as_ref() != Some(&handle) {
                        model.set_row_data(index, handle);
                    }
                }
            }
        }
        drop(panel);
        drop(inner);
        self.show_mask_overlay();
        self.request_mask_thumbnails();
    }

    pub(super) fn request_mask_thumbnails(&self) {
        let Some(ui) = self.ui.upgrade().filter(|ui| ui.get_masks_open()) else { return };
        let inner = self.inner.borrow();
        if !inner.gate.settled() {
            return;
        }
        let Some(frame) = &inner.last_float else { return };
        let layers = &inner.state.mask_layers;
        // Do not force a full linear readback for the thumbnail strip during
        // a global drag. The commit supplies its editable guide as usual.
        if !inner.last_full && inner.last_frame_info.linear_snapshot_bytes != 0
            && masks::DeviceCoverage::supports(&inner.state) { return; }
        let mut panel = self.masks.borrow_mut();
        if panel.thumbnail_frame.as_ref().is_some_and(|old| Arc::ptr_eq(old, frame))
            && panel.thumbnail_layers.len() == layers.len()
            && panel.thumbnail_layers.iter().zip(layers).all(|(a, b)| masks::same_mask(a, b))
        {
            return;
        }
        if !panel.thumbnail_layers.iter().map(|layer| layer.id).eq(layers.iter().map(|layer| layer.id)) {
            ui.set_mask_thumbnails(ModelRc::default());
        }
        panel.thumbnail_frame = Some(frame.clone());
        panel.thumbnail_layers = layers.clone();
        panel.thumbnail_planes.clear();
        panel.thumbnail_revision = panel.thumbnail_revision.wrapping_add(1);
        if !layers.is_empty() {
            let _ = self.worker.tx.send(Req::MaskThumbnails {
                revision: panel.thumbnail_revision,
                frame: frame.clone(),
                layers: layers.clone(),
            });
        }
    }

    pub(super) fn receive_mask_thumbnails(&self, revision: u64, thumbnails: MaskThumbnails) {
        let mut panel = self.masks.borrow_mut();
        if panel.thumbnail_revision != revision {
            return;
        }
        panel.thumbnail_planes = thumbnails.planes;
        drop(panel);
        if let Some(ui) = self.ui.upgrade() {
            let images = thumbnails.images.into_iter().map(|image| match image {
                MaskThumbnail::Texture(texture) => Image::try_from(texture).expect("shared mask thumbnail"),
                MaskThumbnail::Pixels(pixels) => Image::from_rgba8(pixels),
            }).collect::<Vec<_>>();
            ui.set_mask_thumbnails(ModelRc::new(VecModel::from(images)));
        }
    }

    pub(super) fn show_mask_overlay(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let (id, component) = {
            let panel = self.masks.borrow();
            if let Some(id) = panel.hovered_row {
                (id, None)
            } else {
                let Some(id) = panel
                .selected
                .filter(|_| panel.overlay || panel.hovered.is_some())
                else {
                    ui.set_mask_overlay_visible(false);
                    return;
                };
                (id, panel.hovered.or(panel.component))
            }
        };
        let inner = self.inner.borrow();
        let layers = &inner.state.mask_layers;
        let Some(index) = layers.iter().position(|layer| layer.id == id) else {
            ui.set_mask_overlay_visible(false);
            return;
        };
        let Some(frame) = inner.last_float.as_ref() else {
            return;
        };
        if let Some(overlay) = frame.brush_overlays.iter().find(|overlay| {
            overlay.layer == id && Some(overlay.component) == component
                && layers[index].components.get(overlay.component) == Some(&overlay.source)
        }) {
            self.masks.borrow_mut().overlay_cache = None;
            ui.set_mask_overlay(Image::try_from(overlay.texture.clone()).expect("shared brush texture"));
            ui.set_mask_overlay_visible(true);
            return;
        }
        if !inner.gate.settled()
            && crate::library_viewport::has_shared_device()
            && component.and_then(|n| layers[index].components.get(n)).is_some_and(|component| {
                matches!(component.source, Source::Geometry { shape: Shape::Brush { .. } })
            })
        {
            return;
        }
        let start = Instant::now();
        let relevant = if layers[index].group { layers.as_slice() } else { &layers[..=index] };
        let mut panel = self.masks.borrow_mut();
        if panel.overlay_cache.as_ref().is_some_and(|cached| {
            cached.id == id
                && cached.geometry == inner.state.geometry()
                && (cached.guide.w, cached.guide.h) == (frame.w, frame.h)
                && (masks::fixed_coverage(layers) || Arc::ptr_eq(&frame.mask_guide(), &cached.guide))
                && cached.component == component
                && cached.layers.len() == relevant.len()
                && cached
                    .layers
                    .iter()
                    .zip(relevant)
                    .all(|(a, b)| masks::same_mask(a, b))
        }) {
            ui.set_mask_overlay_visible(true);
            return;
        }
        let image = frame.mask_guide();
        let cached = panel.thumbnail_frame.as_ref().filter(|previous| Arc::ptr_eq(previous, frame))
            .filter(|_| panel.thumbnail_layers.len() == layers.len()
                && panel.thumbnail_layers.iter().zip(layers).all(|(a, b)| masks::same_mask(a, b)))
            .and_then(|_| panel.thumbnail_planes.get(index)).and_then(Option::as_ref);
        let projected = self.auto_wb.sensor.borrow().upgrade()
            .and_then(|source| crate::worker::geometry::projected(&source, &inner.state, &image).ok());
        let layers = projected.as_deref().map_or(layers, |s| &s.mask_layers);
        let weights =
            if let Some(part) = component.and_then(|n| layers[index].components.get(n)) {
                masks::Coverage::new(&image).component(&layers[..index], part).map(Into::into)
            } else if let Some(weights) = cached {
                Ok(weights.clone())
            } else {
                masks::Coverage::new(&image).layer(layers, id)
            };
        if let Ok(weights) = weights {
            let mut pixels = SharedPixelBuffer::<Rgba8Pixel>::new(image.w, image.h);
            lx_par::par_bands_mut(pixels.make_mut_slice(), 1, 4096, |start, band| {
                for (pixel, weight) in band.iter_mut().zip(&weights[start..]) {
                    *pixel = Rgba8Pixel {
                        r: 239, g: 72, b: 101, a: (weight * 154.0).round() as u8,
                    };
                }
            });
            ui.set_mask_overlay(Image::from_rgba8(pixels));
            ui.set_mask_overlay_visible(true);
            panel.overlay_cache = Some(Overlay {
                geometry: inner.state.geometry(),
                id,
                guide: image,
                layers: relevant.to_vec(),
                component,
            });
        } else {
            ui.set_mask_overlay_visible(false);
        }
        if std::env::var_os("LX_MASK_TIMING").is_some() {
            eprintln!("Fit mask CPU overlay {:.2} ms", start.elapsed().as_secs_f64() * 1e3);
        }
    }

    fn mask_action(&self, action: &str, value: i32) {
        let Some(ui) = self.ui.upgrade() else { return };
        match action {
            "toggle" => {
                if ui.get_masks_open() {
                    self.cancel_mask_drawing();
                    if ui.get_gesture_live() { ui.invoke_canvas_release(false); }
                    ui.set_masks_open(false);
                    self.mask_action("scope", -1);
                } else if ui.get_has_image() {
                    self.close_repairs();
                    if ui.get_geometry_open() { self.toggle_geometry(); }
                    ui.set_focus_mode(false);
                    ui.set_masks_open(true);
                    self.request_mask_thumbnails();
                }
                return;
            }
            "escape" => {
                if self.cancel_mask_drawing() { return; }
                if !ui.get_mask_license().is_empty() {
                    self.mask_action("license", 0);
                } else if self.masks.borrow().selected.is_some() {
                    self.mask_action("scope", -1);
                } else {
                    ui.set_masks_open(false);
                    ui.set_mask_overlay_visible(false);
                }
                return;
            }
            _ => {}
        }
        if !ui.get_has_image() {
            return;
        }
        match action {
            "adjustments" => self.masks.borrow_mut().adjustment_group = value.max(0) as usize,
            "scope" => {
                self.cancel_mask_drawing();
                let id = self
                    .inner
                    .borrow()
                    .state
                    .mask_layers
                    .get(value as usize)
                    .map(|layer| layer.id);
                let mut panel = self.masks.borrow_mut();
                panel.selected = id;
                panel.component = None;
                panel.hovered = None;
                panel.hovered_row = None;
                panel.tool = None;
                panel.consent = None;
                panel.live_value = false;
                ui.set_mask_license("".into());
                ui.set_mask_message("".into());
            }
            "new" | "new-group" | "add-mask" | "duplicate" => {
                if !ui.get_mask_license().is_empty() { return; }
                self.cancel_mask_drawing();
                let mut inner = self.inner.borrow_mut();
                let layers = &mut inner.state.mask_layers;
                let id = layers.iter().map(|layer| layer.id).max().unwrap_or(0) + 1;
                let mut layer = if action == "new-group" { Layer::group(id) } else { Layer::new(id) };
                let mut panel = self.masks.borrow_mut();
                let selected = layers.iter().find(|layer| Some(layer.id) == panel.selected);
                if action == "add-mask" {
                    let Some(group) = selected.filter(|layer| layer.group) else { return };
                    layer.parent = Some(group.id);
                }
                if action == "duplicate" {
                    let Some(original) = selected.filter(|layer| !layer.group) else {
                        return;
                    };
                    layer.parent = original.parent;
                    layer
                        .components
                        .push(Component::new(Source::Reuse { layer: original.id }));
                }
                layers.push(layer);
                panel.selected = Some(id);
                panel.component = None;
                panel.hovered = None;
                panel.tool = None;
                drop(panel);
                drop(inner);
                self.commit_current();
                return;
            }
            "move-target" => {
                let target = self.masks.borrow().move_targets.get(value as usize).copied();
                if let Some(target) = target { self.mask_action("move", target); }
                return;
            }
            "move" => {
                self.cancel_mask_drawing();
                let Some(id) = self.masks.borrow().selected else { return };
                let mut inner = self.inner.borrow_mut();
                let layers = &mut inner.state.mask_layers;
                let parent = if value == -1 { None } else {
                    let Some(group) = layers.get(value as usize).filter(|layer| layer.group) else { return };
                    if group.id == id || descends_from(layers, group.id, id) { return; }
                    Some(group.id)
                };
                let Some(layer) = layers.iter_mut().find(|layer| layer.id == id) else { return };
                if layer.parent == parent { return; }
                layer.parent = parent;
                drop(inner);
                self.commit_current();
                return;
            }
            "delete-layer" => {
                self.cancel_mask_drawing();
                let mut panel = self.masks.borrow_mut();
                let Some(id) = panel.selected else { return };
                let mut inner = self.inner.borrow_mut();
                let layers = &mut inner.state.mask_layers;
                if layers.iter().any(|layer| {
                    layer
                        .components
                        .iter()
                        .any(|c| matches!(c.source, Source::Reuse { layer } if layer == id))
                }) {
                    ui.set_mask_message(
                        "Remove the reused mask components before deleting this layer.".into(),
                    );
                    return;
                }
                let parent = layers.iter().find(|layer| layer.id == id).and_then(|layer| layer.parent);
                layers.retain(|layer| layer.id != id);
                for child in layers.iter_mut().filter(|layer| layer.parent == Some(id)) {
                    child.parent = parent;
                }
                panel.selected = None;
                panel.pending = None;
                panel.hovered_row = None;
                drop(inner);
                drop(panel);
                self.commit_current();
                return;
            }
            "component" => {
                let mut panel = self.masks.borrow_mut();
                panel.component = (value >= 0)
                    .then_some(value as usize)
                    .filter(|index| Some(*index) != panel.component);
            }
            "hover" => {
                self.masks.borrow_mut().hovered = (value >= 0).then_some(value as usize);
                self.show_mask_overlay();
                return;
            }
            "row-enter" | "row-leave" => {
                let id = self.inner.borrow().state.mask_layers.get(value as usize).map(|layer| layer.id);
                let mut panel = self.masks.borrow_mut();
                if action == "row-enter" { panel.hovered_row = id; }
                else if panel.hovered_row == id { panel.hovered_row = None; }
                drop(panel);
                self.show_mask_overlay();
                return;
            }
            "overlay" => {
                let mut panel = self.masks.borrow_mut();
                panel.overlay = !panel.overlay;
            }
            "add" => {
                if self.masks.borrow().selected.is_none() || ui.get_mask_group_selected() {
                    return;
                }
                match value {
                    0..=5 | 14 => {
                        self.masks.borrow_mut().tool = Some(value);
                        ui.set_mask_message(
                            if value == 14 {
                                "Click inside the object."
                            } else if value == 3 {
                                "Drag around the area to close a path."
                            } else {
                                "Drag on the photo to place the mask."
                            }
                            .into(),
                        );
                    }
                    6..=9 => self.add_mask_source(range(value)),
                    10..=13 | 15 => {
                        let kind = match value {
                            10 => AiKind::Subject,
                            11 => AiKind::Sky,
                            12 => AiKind::Background,
                            13 => AiKind::People,
                            _ => AiKind::Depth,
                        };
                        self.choose_mask_ai(kind, None);
                    }
                    _ => {}
                }
            }
            "license" => {
                let consent = self.masks.borrow_mut().consent.take();
                ui.set_mask_license("".into());
                if let Some((kind, point, notice)) = consent.filter(|_| value == 1) {
                    self.start_mask_ai(kind, point, Some(notice));
                }
            }
            "enable" | "invert" | "delete-component" | "combine" | "invert-component" => {
                let mut panel = self.masks.borrow_mut();
                let Some(id) = panel.selected else { return };
                let mut inner = self.inner.borrow_mut();
                let Some(layer) = inner
                    .state
                    .mask_layers
                    .iter_mut()
                    .find(|layer| layer.id == id)
                else {
                    return;
                };
                match action {
                    "enable" => layer.enabled = !layer.enabled,
                    "invert" => layer.invert = !layer.invert,
                    _ => {
                        let Some(index) = panel.component.filter(|&i| i < layer.components.len())
                        else {
                            return;
                        };
                        let component = &mut layer.components[index];
                        match action {
                            "delete-component" => {
                                layer.components.remove(index);
                                panel.component = None;
                                panel.hovered = None;
                            }
                            "invert-component" => component.invert = !component.invert,
                            _ => {
                                component.mode = match value {
                                    1 => Mode::Subtract,
                                    2 => Mode::Intersect,
                                    _ => Mode::Add,
                                }
                            }
                        }
                    }
                }
                drop(inner);
                drop(panel);
                self.commit_current();
                return;
            }
            _ => return,
        }
        self.show_masks();
    }

    fn cancel_mask_drawing(&self) -> bool {
        let (tool, point) = {
            let panel = self.masks.borrow();
            (panel.tool, panel.draft.as_ref().and_then(|draft| draft.points.last().copied()))
        };
        if tool.is_none() { return false; }
        if let Some(point) = point { self.mask_pointer(3, point); }
        self.masks.borrow_mut().tool = None;
        if let Some(ui) = self.ui.upgrade() {
            ui.set_gesture_live(false);
            ui.set_mask_message("".into());
        }
        self.show_masks();
        true
    }

    fn mask_value(&self, name: &str, value: f32, commit: bool) {
        if !value.is_finite() {
            return;
        }
        let panel = self.masks.borrow();
        let Some(id) = panel.selected else { return };
        let component = panel.component;
        drop(panel);
        let mut inner = self.inner.borrow_mut();
        let Some(layer) = inner
            .state
            .mask_layers
            .iter_mut()
            .find(|layer| layer.id == id)
        else {
            return;
        };
        match name {
            "opacity" => layer.opacity = value.clamp(0.0, 1.0),
            "refine" => layer.refine = value.clamp(0.0, 1.0),
            "exposure" | "basic.exposure" => layer.adjustments.exposure = value.clamp(-5.0, 5.0),
            "sharpening" => layer.adjustments.sharpening = value.clamp(0.0, 150.0),
            masks::adjustments::WB_PRESET => {
                let index = value as usize;
                if lx_semantic::wb::PRESETS.get(index).is_none() {
                    return;
                }
                layer.adjustments.set_local_value(name, index as f32);
            }
            "feather" => {
                let Some(component) = component.and_then(|i| layer.components.get_mut(i)) else {
                    return;
                };
                let amount = value.clamp(0.0, 1.0);
                match &mut component.source {
                    Source::Geometry {
                        shape: Shape::Brush { strokes },
                    } => {
                        for stroke in strokes {
                            stroke.feather = amount;
                        }
                    }
                    Source::Geometry {
                        shape: Shape::Radial { feather, .. },
                    } => *feather = amount,
                    Source::Circle { feather, .. }
                    | Source::Ellipse { feather, .. }
                    | Source::Path { feather, .. } => *feather = (amount * 0.25).max(0.0001),
                    _ => return,
                }
            }
            "defringe" if cfg!(feature = "local-defringe") => {
                layer.adjustments.defringe = value.clamp(-100.0, 100.0)
            }
            _ => {
                if !masks::adjustments::set(&mut layer.adjustments, name, value) {
                    let Some(component) = component.and_then(|i| layer.components.get_mut(i)) else {
                        return;
                    };
                    if !set_range(&mut component.source, name, value) {
                        return;
                    }
                }
            }
        }
        drop(inner);
        self.masks.borrow_mut().live_value = !commit;
        if commit {
            self.commit_current();
        } else {
            if let Some(ui) = self.ui.upgrade() {
                match name {
                    "opacity" => ui.set_mask_opacity(value),
                    "refine" => ui.set_mask_refine(value),
                    "exposure" | "basic.exposure" => ui.set_mask_exposure(value),
                    "sharpening" => ui.set_mask_sharpening(value),
                    "feather" => ui.set_mask_feather(value),
                    "defringe" => ui.set_mask_defringe(value),
                    _ if name.starts_with("range-") => {
                        let model = ui.get_mask_range_parameters();
                        if let Some(index) =
                            model.iter().position(|parameter| parameter.key == name)
                        {
                            if let Some(mut parameter) = model.row_data(index) {
                                parameter.value = value;
                                model.set_row_data(index, parameter);
                            }
                        }
                    }
                    _ => {}
                }
                let key = if name == "exposure" { "basic.exposure" } else { name };
                let model = ui.get_mask_adjustment_parameters();
                if let Some(index) = model.iter().position(|row| row.key == key) {
                    if let Some(mut row) = model.row_data(index) {
                        row.value = value.clamp(row.minimum, row.maximum);
                        model.set_row_data(index, row);
                    }
                }
            }
            self.sync_render(false, Instant::now());
        }
    }

    fn add_mask_source(&self, source: Source) {
        let mut panel = self.masks.borrow_mut();
        let Some(id) = panel.selected else { return };
        let mut inner = self.inner.borrow_mut();
        let Some(layer) = inner
            .state
            .mask_layers
            .iter_mut()
            .find(|layer| layer.id == id)
        else {
            return;
        };
        panel.component = Some(layer.components.len());
        panel.overlay = true;
        layer.components.push(Component::new(source));
        drop(inner);
        drop(panel);
        self.commit_current();
    }

    fn mask_pointer(&self, phase: i32, point: Pos) {
        if point.iter().any(|p| !p.is_finite()) {
            return;
        }
        let mut point = point.map(|p| p.clamp(0.0, 1.0));
        let edit = self.inner.borrow().state.geometry();
        if edit.warped() {
            let Some(source) = self.auto_wb.sensor.borrow().upgrade() else { return };
            let Ok(map) = crate::worker::pick_registration(&source, &self.inner.borrow().state) else { return };
            point = map.original(point, source.metadata.orientation);
            if !point.iter().all(|v| v.is_finite()) { return; }
        } else if edit.changes_pixels() {
            point = masks::original_point(edit, point);
        }
        let mut panel = self.masks.borrow_mut();
        let (Some(tool), Some(id)) = (panel.tool, panel.selected) else {
            return;
        };
        if phase == 0 {
            let mut draft = Draft {
                points: vec![point],
                brush: None,
            };
            if tool == 0 {
                let mut inner = self.inner.borrow_mut();
                let Some(layer) = inner
                    .state
                    .mask_layers
                    .iter_mut()
                    .find(|layer| layer.id == id)
                else {
                    return;
                };
                let index = layer.components.len();
                layer
                    .components
                    .push(Component::new(brush(draft.points.clone())));
                draft.brush = Some(index);
                panel.component = Some(index);
                panel.overlay = true;
            }
            panel.draft = Some(draft);
            drop(panel);
            if tool == 0 {
                self.sync_render(false, Instant::now());
            }
            return;
        }
        let Some(draft) = panel.draft.as_mut() else {
            return;
        };
        let changed = draft.points.last() != Some(&point);
        if changed {
            draft.points.push(point);
        }
        if let Some(index) = draft.brush {
            let mut inner = self.inner.borrow_mut();
            let Some(layer) = inner
                .state
                .mask_layers
                .iter_mut()
                .find(|layer| layer.id == id)
            else {
                return;
            };
            if phase == 3 {
                layer.components.remove(index);
                panel.component = None;
            } else if changed {
                layer.components[index].source = brush(draft.points.clone());
            }
        }
        if phase == 1 {
            drop(panel);
            if tool == 0 && changed {
                self.sync_render(false, Instant::now());
            }
            return;
        }
        let points = panel
            .draft
            .take()
            .map_or_else(Vec::new, |draft| draft.points);
        panel.tool = None;
        drop(panel);
        if let Some(ui) = self.ui.upgrade() {
            ui.set_mask_drawing(false);
            ui.set_mask_message("".into());
        }
        if tool == 0 {
            if phase == 2 {
                self.commit_current();
            } else {
                self.sync_render(false, Instant::now());
                self.show_masks();
            }
        } else if phase != 2 {
            return;
        } else if tool == 14 {
            self.choose_mask_ai(AiKind::Object, Some(points[0]));
        } else if let Some(source) = geometry(tool, points) {
            self.add_mask_source(source);
        }
    }

    pub(super) fn begin_mask_touch(&self, y: f32) -> bool {
        let mut panel = self.masks.borrow_mut();
        let Some(id) = panel.selected else {
            return false;
        };
        let inner = self.inner.borrow();
        let Some(layer) = inner.state.mask_layers.iter().find(|layer| layer.id == id) else {
            return false;
        };
        panel.touch = Some((y, layer.adjustments.exposure));
        true
    }

    pub(super) fn mask_scope_active(&self) -> bool {
        self.ui.upgrade().is_some_and(|ui| ui.get_mask_layer() >= 0)
    }

    pub(super) fn mask_interacting(&self) -> bool {
        let panel = self.masks.borrow();
        panel.draft.as_ref().is_some_and(|draft| draft.brush.is_some())
            || panel.touch.is_some()
            || panel.live_value
    }

    pub(super) fn nudge_mask_exposure(&self, delta: i32) -> bool {
        let Some(id) = self.masks.borrow().selected else {
            return false;
        };
        let value = self
            .inner
            .borrow()
            .state
            .mask_layers
            .iter()
            .find(|layer| layer.id == id)
            .map(|layer| layer.adjustments.exposure);
        let Some(value) = value else { return false };
        self.mask_value("exposure", value + delta as f32 * 0.05, true);
        true
    }

    pub(super) fn move_mask_touch(&self, y: f32, fine: bool) -> bool {
        let touch = self.masks.borrow().touch;
        let Some((start, value)) = touch else {
            return false;
        };
        self.mask_value(
            "exposure",
            value + (start - y) * if fine { 0.0025 } else { 0.01 },
            false,
        );
        true
    }

    pub(super) fn end_mask_touch(&self, commit: bool) -> bool {
        let touch = self.masks.borrow_mut().touch.take();
        let Some((_, initial)) = touch else {
            return false;
        };
        if commit {
            self.masks.borrow_mut().live_value = false;
            self.commit_current();
        } else {
            self.mask_value("exposure", initial, false);
            self.masks.borrow_mut().live_value = false;
        }
        true
    }

    fn choose_mask_ai(&self, kind: AiKind, point: Option<Pos>) {
        let Some(ui) = self.ui.upgrade() else { return };
        if self.masks.borrow().pending.is_some() {
            return;
        }
        match masks::ai::notice(kind) {
            Ok(Some(notice)) => {
                ui.set_mask_license(notice.as_str().into());
                self.masks.borrow_mut().consent = Some((kind, point, notice));
            }
            Ok(None) => self.start_mask_ai(kind, point, None),
            Err(error) => ui.set_mask_message(error.into()),
        }
    }

    fn start_mask_ai(&self, kind: AiKind, point: Option<Pos>, consent: Option<String>) {
        let mut panel = self.masks.borrow_mut();
        let Some(id) = panel.selected.filter(|_| panel.pending.is_none()) else {
            return;
        };
        panel.token += 1;
        let token = panel.token;
        panel.pending = Some((token, id, kind));
        if let Some(ui) = self.ui.upgrade() {
            ui.set_mask_message("Creating AI mask…".into());
        }
        let _ = self.worker.tx.send(Req::MaskAi {
            token,
            kind,
            point,
            consent,
        });
    }

    pub(super) fn receive_mask_ai(&self, token: u64, result: Result<Raster, String>) {
        let mut panel = self.masks.borrow_mut();
        let Some((_, id, kind)) = panel.pending.filter(|(active, _, _)| token == *active) else {
            return;
        };
        panel.pending = None;
        drop(panel);
        if let Some(ui) = self.ui.upgrade() {
            ui.set_mask_message(
                result
                    .as_ref()
                    .err()
                    .map_or("".into(), |error| error.as_str().into()),
            );
        }
        if let Ok(map) = result {
            let mut inner = self.inner.borrow_mut();
            let Some(layer) = inner
                .state
                .mask_layers
                .iter_mut()
                .find(|layer| layer.id == id)
            else {
                return;
            };
            layer.components.push(Component::new(Source::Ai {
                kind,
                map,
                depth: Default::default(),
            }));
            drop(inner);
            self.commit_current();
        }
    }
}

fn descends_from(layers: &[Layer], mut id: u64, ancestor: u64) -> bool {
    for _ in layers {
        let Some(parent) = layers.iter().find(|layer| layer.id == id).and_then(|layer| layer.parent) else {
            return false;
        };
        if parent == ancestor { return true; }
        id = parent;
    }
    false
}

fn sync_names(
    old: ModelRc<SharedString>,
    names: impl Iterator<Item = SharedString>,
    set: impl FnOnce(ModelRc<SharedString>),
) {
    let names: Vec<_> = names.collect();
    if old.row_count() != names.len() || !old.iter().eq(names.iter().cloned()) {
        set(ModelRc::new(VecModel::from(names)));
    }
}

fn geometry(tool: i32, points: Vec<Pos>) -> Option<Source> {
    let (start, end) = (*points.first()?, *points.last()?);
    let dx = (end[0] - start[0]).abs();
    let dy = (end[1] - start[1]).abs();
    let center = [(start[0] + end[0]) * 0.5, (start[1] + end[1]) * 0.5];
    Some(match tool {
        1 if start != end => Source::Geometry {
            shape: Shape::Linear {
                from: start,
                to: end,
            },
        },
        2 => Source::Geometry {
            shape: Shape::Radial {
                center,
                radius: [(dx * 0.5).max(0.01), (dy * 0.5).max(0.01)],
                angle: 0.0,
                feather: 0.5,
            },
        },
        3 if points.len() >= 3 => Source::Path {
            points,
            feather: 0.025,
        },
        4 => Source::Circle {
            center,
            radius: (dx.hypot(dy) * 0.5).max(0.01),
            feather: 0.025,
        },
        5 => Source::Ellipse {
            center,
            radii: [(dx * 0.5).max(0.01), (dy * 0.5).max(0.01)],
            feather: 0.025,
        },
        _ => return None,
    })
}

fn brush(points: Vec<Pos>) -> Source {
    Source::Geometry {
        shape: Shape::Brush {
            strokes: vec![Stroke {
                points,
                ..Stroke::default()
            }],
        },
    }
}

fn feather(source: &Source) -> Option<f32> {
    match source {
        Source::Geometry {
            shape: Shape::Brush { strokes },
        } => strokes.first().map(|stroke| stroke.feather),
        Source::Geometry {
            shape: Shape::Radial { feather, .. },
        } => Some(*feather),
        Source::Circle { feather, .. }
        | Source::Ellipse { feather, .. }
        | Source::Path { feather, .. } => Some(*feather * 4.0),
        _ => None,
    }
}

fn range(tool: i32) -> Source {
    match tool {
        6 => Source::Geometry {
            shape: Shape::Luminance {
                low: 0.45,
                high: 1.0,
                low_feather: 0.15,
                high_feather: 0.0,
            },
        },
        7 => Source::Geometry {
            shape: Shape::Color {
                hue: 30.0,
                width: 45.0,
                hue_feather: 25.0,
                chroma: 0.025,
                chroma_feather: 0.02,
            },
        },
        8 => Source::Parametric {
            channel: 0,
            points: [0.1, 0.3, 0.7, 0.9],
        },
        _ => Source::Details { threshold: 0.35 },
    }
}

fn range_controls(source: &Source) -> Vec<MaskParameter> {
    let row = |name: &str, key: &str, value, minimum, maximum, step| MaskParameter {
        name: name.into(),
        key: key.into(),
        value,
        minimum,
        maximum,
        step,
    };
    match source {
        Source::Geometry {
            shape: Shape::Luminance { low, high, .. },
        } => vec![
            row("Low", "range-low", *low, 0.0, *high, 0.01),
            row("High", "range-high", *high, *low, 1.0, 0.01),
        ],
        Source::Geometry {
            shape: Shape::Color { hue, width, .. },
        } => vec![
            row("Hue", "range-hue", *hue, 0.0, 360.0, 1.0),
            row("Width", "range-width", *width, 1.0, 360.0, 1.0),
        ],
        Source::Parametric { channel, points } => {
            let [a, b, c, d] = *points;
            vec![
                row(
                    "Channel (0 gray, 1 red, 2 green, 3 blue)",
                    "range-channel",
                    f32::from(*channel),
                    0.0,
                    3.0,
                    1.0,
                ),
                row("Low falloff", "range-a", a, 0.0, b, 0.01),
                row("Low", "range-b", b, a, c, 0.01),
                row("High", "range-c", c, b, d, 0.01),
                row("High falloff", "range-d", d, c, 1.0, 0.01),
            ]
        }
        Source::Details { threshold } => vec![row(
            "Detail amount",
            "range-detail",
            *threshold,
            -1.0,
            1.0,
            0.01,
        )],
        Source::Ai {
            kind: AiKind::Depth,
            depth,
            ..
        } => vec![
            row("Near", "range-low", depth.near, 0.0, depth.far, 0.01),
            row("Far", "range-high", depth.far, depth.near, 1.0, 0.01),
        ],
        _ => Vec::new(),
    }
}

fn set_range(source: &mut Source, key: &str, value: f32) -> bool {
    match (source, key) {
        (
            Source::Geometry {
                shape: Shape::Luminance { low, high, .. },
            },
            "range-low",
        ) => *low = value.clamp(0.0, *high),
        (
            Source::Geometry {
                shape: Shape::Luminance { low, high, .. },
            },
            "range-high",
        ) => *high = value.clamp(*low, 1.0),
        (
            Source::Geometry {
                shape: Shape::Color { hue, .. },
            },
            "range-hue",
        ) => *hue = value.clamp(0.0, 360.0),
        (
            Source::Geometry {
                shape: Shape::Color { width, .. },
            },
            "range-width",
        ) => *width = value.clamp(1.0, 360.0),
        (Source::Parametric { channel, .. }, "range-channel") => {
            *channel = value.round().clamp(0.0, 3.0) as u8
        }
        (Source::Parametric { points, .. }, "range-a") => points[0] = value.clamp(0.0, points[1]),
        (Source::Parametric { points, .. }, "range-b") => {
            points[1] = value.clamp(points[0], points[2])
        }
        (Source::Parametric { points, .. }, "range-c") => {
            points[2] = value.clamp(points[1], points[3])
        }
        (Source::Parametric { points, .. }, "range-d") => points[3] = value.clamp(points[2], 1.0),
        (Source::Details { threshold }, "range-detail") => *threshold = value.clamp(-1.0, 1.0),
        (
            Source::Ai {
                kind: AiKind::Depth,
                depth,
                ..
            },
            "range-low",
        ) => depth.near = value.clamp(0.0, depth.far),
        (
            Source::Ai {
                kind: AiKind::Depth,
                depth,
                ..
            },
            "range-high",
        ) => depth.far = value.clamp(depth.near, 1.0),
        _ => return false,
    }
    true
}

fn label(source: &Source) -> &'static str {
    match source {
        Source::Geometry { shape } => match shape {
            Shape::Brush { .. } => "Brush",
            Shape::Linear { .. } => "Linear gradient",
            Shape::Radial { .. } => "Radial gradient",
            Shape::Luminance { .. } => "Luminance range",
            Shape::Color { .. } => "Colour range",
            _ => "Mask component",
        },
        Source::Circle { .. } => "Circle",
        Source::Ellipse { .. } => "Ellipse",
        Source::Path { .. } => "Path",
        Source::Parametric { .. } => "Parametric range",
        Source::Details { .. } => "Details",
        Source::Ai { kind, .. } => match kind {
            AiKind::Subject => "AI subject",
            AiKind::Background => "AI background",
            AiKind::Sky => "AI sky",
            AiKind::People => "AI people",
            AiKind::Object => "AI object",
            AiKind::Depth => "AI depth range",
        },
        Source::Reuse { .. } => "Reused mask",
    }
}
