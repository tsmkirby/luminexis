//! Translate the catalogue's drawn layers into public native history instances.

use super::adjustments::{CURVE, DENOISE, LOCAL_CONTRAST, WB_PRESET, WHEELS};
use lx_history::{BlendParams, History, Instance, StoredForm};
use lx_mask::{Mode, Pos};
use lx_pipe::raw_input::RawSource;
use lx_semantic::masks::{Adjustments, Layer, Source, tree_order};
use lx_semantic::{ControlId, Grade, GradeRange, NativeWrite, SemanticState, mixer, presence};
use std::collections::BTreeMap;

pub(crate) fn needed(layers: &[Layer]) -> bool {
    needs_extended(layers) || grouped_drawn(layers)
}

pub(crate) fn needs_extended(layers: &[Layer]) -> bool {
    tree_order(layers).into_iter().any(|(i, _, enabled)| {
        let layer = &layers[i];
        enabled
            && layer.opacity > 0.0
            && layer.has_coverage()
            && !layer.adjustments.local.is_empty()
    })
}

/// Keep the established raster route for groups with coverage darktable cannot
/// currently represent from a catalogue snapshot.
fn grouped_drawn(layers: &[Layer]) -> bool {
    // Keep the same checkpoint when a mask moves between a group and the top level.
    layers.iter().any(|layer| layer.group) && tree_order(layers).into_iter().any(|(index, _, enabled)| {
        let layer = &layers[index];
        enabled
            && layer.has_coverage()
            && layer.opacity > 0.0
            && (layer.adjustments.exposure != 0.0 || layer.adjustments.sharpening > 0.0)
    }) && layers.iter().all(|layer| {
        layer.refine == 0.0 && layer.components.iter().enumerate().all(|(index, component)| {
            (component.mode == Mode::Subtract || (index == 0 && component.mode == Mode::Add))
                && matches!(component.source, Source::Circle { .. } | Source::Ellipse { .. }
                    | Source::Path { .. })
        })
    })
}

pub(crate) fn can_register(source: &RawSource, history: &History) -> bool {
    // Grouped drawn GPU coverage still registers only through rawprepare.
    // Crop stays on the overlay route until that graph carries crop geometry.
    if history
        .effective(&Instance::base("crop"))
        .map(|state| state.enabled)
        .unwrap_or(true)
    {
        return false;
    }
    // The same graph has no lens warp either.
    Registration::new(source, history).is_ok_and(|registration| registration.lens.is_none() && registration.warp.is_none())
}

pub(crate) fn append(
    source: &RawSource,
    history: &mut History,
    layers: &[Layer],
) -> Result<(), String> {
    let mut registration = Registration::new(source, history)?;
    // Catalogue vectors are already on the original oriented photo.
    registration.warp = None;
    registration.user_crop = None;
    registration.orientation = source.metadata.orientation.max(0);
    let mut forms = Forms {
        next: history.active_forms().iter().map(|form| form.id).max().unwrap_or(0),
        ..Default::default()
    };
    // A duplicate is inserted immediately after the base. Reverse insertion
    // keeps same-operation instances in the catalogue's layer order.
    for (index, _, enabled) in tree_order(layers).into_iter().rev() {
        let layer = &layers[index];
        if !enabled || layer.opacity <= 0.0 || !layer.has_coverage() {
            continue;
        }
        let writes_by_module = module_writes(&layer.adjustments);
        let mut presence_edits = presence::IDS.into_iter().filter_map(|id| {
            let key = lx_semantic::spec(id).key;
            presence::edit(id, f64::from(layer.adjustments.local_value(key)))
        }).peekable();
        if writes_by_module.is_empty() && presence_edits.peek().is_none() {
            continue;
        }
        let Some(group) = forms.group(layer, layers, &registration)? else { continue };
        for edit in presence_edits {
            append_presence(history, edit, Some(layer), group, &forms.pending)?;
            forms.pending.clear();
        }
        for (module, writes) in writes_by_module {
            let base = Instance::base(module);
            let defaults = history.defaults(&base).map_err(error)?;
            let mut blend = BlendParams::from_bytes(&defaults.blend).map_err(error)?;
            blend.mask_mode = BlendParams::UNIFORM | BlendParams::DRAWN;
            blend.form_id = group;
            blend.opacity = layer.opacity * 100.0;
            blend.combine = if layer.invert {
                BlendParams::DRAWN_INVERT
            } else {
                0
            };
            let params = if module == "rgbcurve" {
                Some(curve_params(defaults.params, &layer.adjustments))
            } else {
                None
            };
            let instance = history
                .add_masked_instance(
                    module,
                    layer.name.clone(),
                    params.as_deref(),
                    &blend,
                    &forms.pending,
                )
                .map_err(error)?;
            forms.pending.clear();
            for write in writes {
                history
                    .set_instance_param(&instance, write.field, write.value)
                    .map_err(error)?;
            }
        }
    }
    Ok(())
}

pub(crate) fn append_global_presence(history: &mut History, state: &SemanticState) -> Result<(), String> {
    for edit in presence::edits(state) {
        append_presence(history, edit, None, 0, &[])?;
    }
    Ok(())
}

fn append_presence(
    history: &mut History,
    edit: presence::Edit,
    layer: Option<&Layer>,
    group: i32,
    forms: &[StoredForm],
) -> Result<(), String> {
    let defaults = history.defaults(&Instance::base(edit.operation)).map_err(error)?;
    let mut blend = BlendParams::from_bytes(&defaults.blend).map_err(error)?;
    blend.mask_mode = BlendParams::UNIFORM;
    blend.opacity = 100.0;
    if edit.luma_only {
        // Darktable's unbounded Lab L-channel blend.
        blend.mode = 0x1a;
    }
    let name = if let Some(layer) = layer {
        blend.mask_mode |= BlendParams::DRAWN;
        blend.form_id = group;
        blend.opacity = layer.opacity * 100.0;
        blend.combine = if layer.invert { BlendParams::DRAWN_INVERT } else { 0 };
        layer.name.clone()
    } else {
        String::new()
    };
    history.add_masked_instance(edit.operation, name, Some(&edit.params), &blend, forms)
        .map_err(error)?;
    Ok(())
}

fn module_writes(adjustments: &Adjustments) -> BTreeMap<&'static str, Vec<NativeWrite>> {
    let value = |key| f64::from(adjustments.local_value(key));
    let mut state = SemanticState::default();
    // The global reference already adapted the working image to D50. Compose
    // the local correction relative to that white, with no camera exposure.
    state.baseline.exposure = 0.0;
    if let Some(preset) = lx_semantic::wb::MASK_PRESETS.get(value(WB_PRESET) as usize) {
        state.set_preset(preset.clone());
    }
    state.set(ControlId::Exposure, f64::from(adjustments.exposure));
    for spec in lx_semantic::SPECS.iter().filter(|spec| {
        !matches!(
            spec.id,
            ControlId::Exposure | ControlId::Shadows | ControlId::Highlights
        ) && !presence::IDS.contains(&spec.id)
    }) {
        state.set(spec.id, value(spec.key));
    }
    for id in mixer::IDS {
        state.set_mixer(id, value(mixer::spec(id).key));
    }
    let wheels = WHEELS.map(|keys| {
        let [hue, chroma, luminance] = keys.map(value);
        Grade {
            hue,
            chroma,
            luminance,
        }
    });
    if wheels
        .iter()
        .any(|wheel| wheel.chroma != 0.0 || wheel.luminance != 0.0)
    {
        for (range, grade) in GradeRange::ALL
            .into_iter()
            .zip(lx_semantic::wheel_map::solve(wheels, None).native)
        {
            state.set_grade(range, grade);
        }
    }
    let mut modules: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for write in state.compose() {
        modules.entry(write.module).or_default().push(write);
    }
    let wb = modules.contains_key("channelmixerrgb");
    let mut add = |module, field, value| {
        modules.entry(module).or_default().push(NativeWrite {
            module,
            field,
            value,
        });
    };
    for (key, field) in [
        ("basic.shadows", "shadows"),
        ("basic.highlights", "highlights"),
    ] {
        if value("basic.shadows") != 0.0 || value("basic.highlights") != 0.0 {
            add("shadhi", field, value(key));
        }
    }
    if wb {
        add("channelmixerrgb", "adaptation", 1.0); // CAT16
        add("channelmixerrgb", "clip", 0.0);
        add("channelmixerrgb", "gamut", 0.0);
    }
    if value(DENOISE) > 0.0 {
        add("denoiseprofile", "strength", value(DENOISE) / 100.0);
    }
    if value(LOCAL_CONTRAST) > 0.0 {
        add("bilat", "detail", value(LOCAL_CONTRAST) / 100.0);
    }
    if adjustments.sharpening > 0.0 {
        add(
            "sharpen",
            "amount",
            f64::from(adjustments.sharpening) / 100.0,
        );
    }
    if CURVE.iter().any(|&key| value(key) != 0.0) {
        modules.entry("rgbcurve").or_default();
    }
    modules
}

fn curve_params(mut params: Vec<u8>, adjustments: &Adjustments) -> Vec<u8> {
    let nodes = [0.0, 0.25, 0.5, 0.75, 1.0];
    let [shadows, midtones, highlights] = CURVE.map(|key| adjustments.local_value(key) / 100.0);
    let offsets = [0.0, shadows, midtones, highlights, 0.0];
    for (index, (x, offset)) in nodes.into_iter().zip(offsets).enumerate() {
        params[index * 8..index * 8 + 8].copy_from_slice(&floats([x, x + offset]));
    }
    // rgbcurve v1 uses 20 points per channel, followed by three node counts.
    params[480..484].copy_from_slice(&5_u32.to_le_bytes());
    params
}

pub(crate) struct Registration {
    sensor: [f32; 2],
    prepared: [f32; 2],
    warp: Option<lx_pipe::raw_prefix::Warp>,
    crop_offset: [f32; 2],
    orientation: i32,
    /// User crop edges on the oriented frame: left, top, right, bottom.
    user_crop: Option<[f32; 4]>,
    lens: Option<lx_pipe::raw_prefix::LensGeometry>,
}

impl Registration {
    pub(crate) fn new(source: &RawSource, history: &History) -> Result<Self, String> {
        for module in ["rotatepixels"] {
            if history
                .effective(&Instance::base(module))
                .map_err(error)?
                .enabled
            {
                return Err(format!(
                    "Native adjustment masks require registration through {module}"
                ));
            }
        }
        let raw = &source.input;
        let [left, top, right, bottom] = raw.crop;
        let flip = history.effective(&Instance::base("flip")).map_err(error)?;
        let mut orientation = i32::from_le_bytes(flip.params[..4].try_into().map_err(error)?);
        if !flip.enabled {
            orientation = 0;
        } else if orientation == -1 {
            orientation = source.metadata.orientation.max(0);
        }
        let crop = history.effective(&Instance::base("crop")).map_err(error)?;
        let user_crop = if crop.enabled {
            let edge = |offset: usize| {
                crop.params
                    .get(offset..offset + 4)
                    .and_then(|bytes| bytes.try_into().ok())
                    .map(f32::from_le_bytes)
                    .ok_or("invalid crop parameters")
            };
            Some([edge(0)?, edge(4)?, edge(8)?, edge(12)?])
        } else {
            None
        };
        Ok(Self {
            warp: lx_pipe::raw_prefix::committed_warp(source,history)?,
            sensor: [raw.width as f32, raw.height as f32],
            prepared: [
                (raw.width - left - right) as f32,
                (raw.height - top - bottom) as f32,
            ],
            crop_offset: [left as f32, top as f32],
            orientation,
            user_crop,
            lens: lx_pipe::raw_prefix::LensGeometry::new(
                source,
                history,
                [(raw.width - left - right) as i32, (raw.height - top - bottom) as i32],
            )?,
        })
    }

    fn swapped(&self) -> bool {
        self.orientation & 4 != 0
    }

    pub(crate) fn repair_point(&self, display: Pos) -> Pos {
        let mut p = self.corrected(display);
        if let Some(lens) = &self.lens { p = lens.uncorrected(p); }
        p.map(|x| x / self.prepared[0])
    }

    pub(crate) fn repair_display(&self, point: Pos, delta: Pos) -> Pos {
        let mut p = point.map(|x| x * self.prepared[0]);
        if let Some(lens) = &self.lens { p = lens.corrected(p); }
        for i in 0..2 { p[i] += delta[i] * self.prepared[0]; }
        if let Some(warp) = self.warp {
            warp.distort_transform(std::slice::from_mut(&mut p));
            let out = warp.output();
            p = [p[0] / out.width as f32, p[1] / out.height as f32];
        } else {
            p = [p[0] / self.prepared[0], p[1] / self.prepared[1]];
        }
        if self.orientation & 2 != 0 { p[0] = 1. - p[0]; }
        if self.orientation & 1 != 0 { p[1] = 1. - p[1]; }
        if self.swapped() { p.swap(0, 1); }
        if let Some([x,y,r,b]) = self.user_crop { p = [(p[0]-x)/(r-x), (p[1]-y)/(b-y)]; }
        p
    }

    pub(crate) fn original(&self, point: Pos, camera: i32) -> Pos {
        let [x,y]=self.corrected(point);
        let mut p=[x/self.prepared[0],y/self.prepared[1]];
        let o=camera.max(0);
        if o&2!=0 { p[0]=1.-p[0]; }
        if o&1!=0 { p[1]=1.-p[1]; }
        if o&4!=0 { p.swap(0,1); }
        p
    }

    pub(crate) fn visible(&self, point: Pos) -> bool {
        let p=self.corrected(point);
        (0..2).all(|i| p[i]>=0. && p[i]<self.prepared[i])
    }

    pub(crate) fn point(&self, point: Pos) -> Pos {
        let mut point = self.corrected(point);
        if let Some(lens) = &self.lens {
            point = lens.uncorrected(point);
        }
        std::array::from_fn(|i| (point[i] + self.crop_offset[i]) / self.sensor[i])
    }

    /// Pixels of the picture after the lens and before rotation and crop.
    fn corrected(&self, mut point: Pos) -> Pos {
        if let Some([cx, cy, cw, ch]) = self.user_crop {
            point[0] = cx + point[0] * (cw - cx);
            point[1] = cy + point[1] * (ch - cy);
        }
        if self.swapped() {
            point.swap(0, 1);
        }
        if self.orientation & 2 != 0 {
            point[0] = 1.0 - point[0];
        }
        if self.orientation & 1 != 0 {
            point[1] = 1.0 - point[1];
        }
        if let Some(warp) = self.warp {
            let out = warp.output();
            let mut p = [[point[0]*out.width as f32,point[1]*out.height as f32]];
            warp.distort_backtransform(&mut p);
            return p[0];
        }
        std::array::from_fn(|i| point[i] * self.prepared[i])
    }

    /// A radius or feather of a shape at `at`.
    fn length(&self, at: Pos, length: f32) -> f32 {
        let display = if let Some([cx, cy, cw, ch]) = self.user_crop {
            let (width, height) = if self.swapped() {
                (self.prepared[1], self.prepared[0])
            } else {
                (self.prepared[0], self.prepared[1])
            };
            ((cw - cx) * width).min((ch - cy) * height)
        } else {
            self.prepared[0].min(self.prepared[1])
        };
        let mut pixels = length * display;
        if let Some(lens) = &self.lens && pixels > 0.0 {
            // The correction magnifies this part of the picture a little.
            let [x, y] = self.corrected(at);
            let across = |a: Pos, b: Pos| {
                let ([ax, ay], [bx, by]) = (lens.uncorrected(a), lens.uncorrected(b));
                (ax - bx).hypot(ay - by)
            };
            let r = pixels;
            pixels = (across([x - r, y], [x + r, y]) + across([x, y - r], [x, y + r])) / 4.0;
        }
        pixels / self.sensor[0].min(self.sensor[1])
    }
}

#[derive(Default)]
struct Forms {
    next: i32,
    pending: Vec<StoredForm>,
    groups: BTreeMap<u64, Option<i32>>,
}

impl Forms {
    fn id(&mut self) -> i32 {
        self.next += 1;
        self.next
    }

    fn push(&mut self, id: i32, kind: u32, name: &str, count: usize, points: Vec<u8>) {
        self.pending.push(StoredForm {
            id,
            kind,
            name: name.into(),
            version: 6,
            point_count: count,
            points,
            source: [0; 8],
        });
    }

    fn group(
        &mut self,
        layer: &Layer,
        layers: &[Layer],
        reg: &Registration,
    ) -> Result<Option<i32>, String> {
        if let Some(&id) = self.groups.get(&layer.id) {
            return Ok(id);
        }
        if layer.group {
            let id = self.id();
            let mut children = Vec::new();
            for child in layers.iter().filter(|child| child.parent == Some(layer.id) && child.enabled && child.opacity > 0.0) {
                if let Some(form) = self.group(child, layers, reg)? {
                    // Darktable seeds the destination with the first child.
                    // Later UNION operations read the destination in place.
                    let union = u32::from(!children.is_empty()) << 3;
                    let state = 3 | union | (u32::from(child.invert) << 2);
                    append_child(&mut children, form, id, state, (child.opacity * 100.0 * 0.01).min(1.0));
                }
            }
            let count = children.len() / 16;
            let group = (count > 0).then_some(id);
            if count > 0 {
                self.push(id, 4, &layer.name, count, children);
            }
            self.groups.insert(layer.id, group);
            return Ok(group);
        }
        if layer.components.is_empty() {
            return Ok(None);
        }
        if layer.refine > 0.0 {
            return Err("Native adjustments require a drawn mask without Refine edge".into());
        }
        let id = self.id();
        let mut children = Vec::new();
        for (index, component) in layer.components.iter().enumerate() {
            if component.mode == Mode::Intersect || (component.mode == Mode::Add && index != 0) {
                return Err("Native adjustments support one drawn component with optional subtract components".into());
            }
            let (child, invert, opacity) = match &component.source {
                Source::Reuse { layer: previous } => {
                    let index = layers
                        .iter()
                        .position(|candidate| candidate.id == layer.id)
                        .ok_or("Missing mask layer")?;
                    let earlier = layers[..index]
                        .iter()
                        .find(|candidate| candidate.id == *previous && !candidate.group)
                        .ok_or("Missing reused mask layer")?;
                    (
                        self.group(earlier, &layers[..index], reg)?.ok_or("Empty reused mask")?,
                        earlier.invert,
                        earlier.opacity,
                    )
                }
                source => (self.shape(source, reg)?, false, 1.0),
            };
            if matches!(component.source, Source::Reuse { .. })
                && component.invert
                && opacity != 1.0
            {
                return Err(
                    "Native adjustments cannot invert a reused mask with partial opacity".into(),
                );
            }
            let state = 3
                | if invert ^ component.invert { 1 << 2 } else { 0 }
                | if component.mode == Mode::Subtract {
                    1 << 5
                } else {
                    0
                };
            append_child(&mut children, child, id, state, opacity);
        }
        self.push(id, 4, &layer.name, layer.components.len(), children);
        self.groups.insert(layer.id, Some(id));
        Ok(Some(id))
    }

    fn shape(&mut self, source: &Source, reg: &Registration) -> Result<i32, String> {
        let (kind, name, count, bytes) = match source {
            Source::Circle {
                center,
                radius,
                feather,
            } => {
                let [x, y] = reg.point(*center);
                (
                    1,
                    "Circle",
                    1,
                    floats([x, y, reg.length(*center, *radius), reg.length(*center, *feather)]),
                )
            }
            Source::Ellipse {
                center,
                radii,
                feather,
            } => {
                let [x, y] = reg.point(*center);
                // Darktable uses the first radius along the perpendicular
                // axis. A transpose exchanges the ellipse's radii.
                let [a, b] = if reg.swapped() {
                    [radii[1], radii[0]]
                } else {
                    *radii
                };
                let mut bytes = floats([
                    x,
                    y,
                    reg.length(*center, a),
                    reg.length(*center, b),
                    0.0,
                    reg.length(*center, *feather),
                ]);
                bytes.extend(0_u32.to_le_bytes());
                (32, "Ellipse", 1, bytes)
            }
            Source::Path { points, feather } if points.len() >= 3 => {
                let mut bytes = Vec::new();
                for &point in points {
                    let [x, y] = reg.point(point);
                    let border = reg.length(point, *feather);
                    bytes.extend(floats([x, y, x, y, x, y, border, border]));
                    bytes.extend(1_u32.to_le_bytes());
                }
                (2, "Path", points.len(), bytes)
            }
            _ => return Err("Native adjustments require a circle, ellipse or path mask".into()),
        };
        let id = self.id();
        self.push(id, kind, name, count, bytes);
        Ok(id)
    }
}

fn append_child(bytes: &mut Vec<u8>, child: i32, parent: i32, state: u32, opacity: f32) {
    bytes.extend(child.to_le_bytes());
    bytes.extend(parent.to_le_bytes());
    bytes.extend(state.to_le_bytes());
    bytes.extend(opacity.to_le_bytes());
}

fn floats<const N: usize>(values: [f32; N]) -> Vec<u8> {
    values.into_iter().flat_map(f32::to_le_bytes).collect()
}

fn error(error: impl std::fmt::Display) -> String {
    error.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use lx_dtbridge::{Engine, RenderSize};
    use lx_semantic::masks::Component;
    use std::{fmt::Write, path::Path, time::Instant};

    fn hex(bytes: &[u8]) -> String {
        let mut encoded = String::with_capacity(bytes.len() * 2);
        for byte in bytes {
            write!(encoded, "{byte:02x}").unwrap();
        }
        encoded
    }

    /// Export the real app-generated instances and forms for the S4 test replay.
    /// This fixture uses ASCII names and starts from the source defaults.
    fn grouped_xmp(history: &History) -> String {
        let order = history.order().entries().iter().map(|id| format!("{},{}", id.operation, id.priority))
            .collect::<Vec<_>>().join(",");
        let rows: Vec<_> = history.order().entries().iter().filter(|id| id.priority != 0)
            .map(|id| history.active_rows().iter().rev().find(|row| &row.instance == id).unwrap()).collect();
        let mut xml = format!(
            r#"<x:xmpmeta xmlns:x="adobe:ns:meta/">
            <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
            <rdf:Description rdf:about="" xmlns:darktable="http://darktable.sf.net/"
            darktable:xmp_version="5" darktable:iop_order_version="4" darktable:history_end="{}"
            darktable:iop_order_list="{order}" darktable:auto_presets_applied="0">
            <darktable:history><rdf:Seq>"#, rows.len(),
        );
        for (num, row) in rows.iter().enumerate() {
            write!(xml, r#"<rdf:li darktable:num="{num}" darktable:operation="{}"
                darktable:multi_priority="{}" darktable:modversion="{}" darktable:enabled="1"
                darktable:params="{}" darktable:blendop_version="14" darktable:blendop_params="{}"
                darktable:multi_name="{}" darktable:multi_name_hand_edited="1"/>"#,
                row.instance.operation, row.instance.priority, row.version, hex(&row.params),
                hex(&row.blend), row.instance_name,
            ).unwrap();
        }
        xml.push_str("</rdf:Seq></darktable:history><darktable:masks_history><rdf:Seq>");
        for form in history.active_forms() {
            write!(xml, r#"<rdf:li darktable:mask_num="0" darktable:mask_id="{}"
                darktable:mask_type="{}" darktable:mask_version="{}" darktable:mask_nb="{}"
                darktable:mask_name="{}" darktable:mask_src="{}" darktable:mask_points="{}"/>"#,
                form.id, form.kind, form.version, form.point_count, form.name, hex(&form.source), hex(&form.points),
            ).unwrap();
        }
        xml.push_str("</rdf:Seq></darktable:masks_history></rdf:Description></rdf:RDF></x:xmpmeta>");
        xml
    }

    #[test]
    fn three_group_levels_replay_in_darktable() {
        let _quiet = crate::heavy_test();
        if crate::test_support::run_isolated() { return; }
        let directory = crate::test_support::scratch("grouped-oracle-");
        let original = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../bench/work/fullcorpus/rawspeed/panasonic/Panasonic_-_DMC-LX7_-_16_9.RW2");
        let before = lx_library::hash_file(&original).unwrap();
        let photo = directory.path().join("Grouped replay.rw2");
        std::fs::copy(&original, &photo).unwrap();
        let source = lx_pipe::raw_input::open(&photo, lx_par::threads()).unwrap();
        let mut history = source.history(Default::default()).unwrap();
        let baseline = history.clone();
        let layers = grouped_exposure_fixture();
        assert!(needed(&layers));
        append(&source, &mut history, &layers).unwrap();
        assert_eq!(history.active_forms().iter().filter(|form| form.kind == 4).count(), 5);
        let names: Vec<_> = history.order().entries().iter()
            .filter(|id| id.operation == "exposure" && id.priority > 0)
            .map(|id| history.active_rows().iter().rev().find(|row| &row.instance == id).unwrap().instance_name.as_str())
            .collect();
        assert_eq!(names, ["Group 1", "Group 3", "Mask 4"]);
        let xmp = directory.path().join("grouped.xmp");
        std::fs::write(&xmp, grouped_xmp(&history)).unwrap();
        if let Some(output) = std::env::var_os("LX_MASK_GROUPS_ORACLE_XMP") {
            std::fs::copy(&xmp, output).unwrap();
        }
        let engine = Engine::start(crate::default_paths().runtime,
            directory.path().join("config"), directory.path().join("cache")).unwrap();
        let id = engine.load(&photo).unwrap();
        let stock = engine.preview_render(id, RenderSize::Fit(640, 640)).unwrap();
        let native_stock = lx_pipe::raw_prefix::render_stock(&source, &baseline, Some([640, 640])).unwrap();
        let hash = |frame: &lx_core::ImageF32| blake3::hash(bytemuck::cast_slice(&frame.data));
        eprintln!("Stock Fit darktable {}, native {}", hash(&stock), hash(&native_stock));
        engine.preview_close(id).unwrap();
        engine.apply_xmp(id, &xmp).unwrap();
        let mut exact = true;
        for bounds in [Some([640, 640]), None] {
            let start = Instant::now();
            let reference = match bounds {
                Some([w, h]) => engine.preview_render(id, RenderSize::Fit(w, h)),
                None => engine.render(id, RenderSize::Full),
            }.unwrap();
            let oracle_ms = start.elapsed().as_secs_f64() * 1000.0;
            let start = Instant::now();
            let native = lx_pipe::raw_prefix::render_stock(&source, &history, bounds).unwrap();
            let native_ms = start.elapsed().as_secs_f64() * 1000.0;
            assert_eq!((reference.w, reference.h), (native.w, native.h));
            eprintln!("Grouped replay {:?}, {} lanes: darktable {:.2} ms {}, native {:.2} ms {}",
                bounds, native.data.len(), oracle_ms, hash(&reference), native_ms, hash(&native));
            if hash(&native) != hash(&reference) {
                let (mismatches, max) = native.data.iter().zip(&reference.data).fold(
                    (0, 0.0_f32), |(count, max), (a, b)| {
                        (count + usize::from(a.to_bits() != b.to_bits()), max.max((a - b).abs()))
                    },
                );
                eprintln!("Grouped replay mismatch: {mismatches} lanes, max difference {max}");
                exact = false;
            }
        }
        assert_eq!(lx_library::hash_file(&original).unwrap(), before);
        assert_eq!(lx_library::hash_file(&photo).unwrap(), before);
        assert!(exact, "darktable and native histories must replay bit-for-bit");
    }

    fn grouped_exposure_fixture() -> [Layer; 5] {
        let mut layers = [Layer::group(1), Layer::group(2), Layer::group(3), Layer::new(4), Layer::new(5)];
        layers[1].parent = Some(1);
        layers[2].parent = Some(2);
        layers[3].parent = Some(3);
        layers[4].parent = Some(1);
        for (index, center) in [(3, [0.36, 0.5]), (4, [0.66, 0.58])] {
            layers[index].components.push(Component::new(Source::Circle { center, radius: 0.16, feather: 0.08 }));
        }
        layers[4].opacity = 0.7;
        for (index, exposure) in [(0, 0.6), (2, 0.4), (3, -0.2)] {
            layers[index].adjustments.exposure = exposure;
        }
        layers
    }

    #[test]
    fn grouped_drawn_exposure_integrated_gpu_twin() {
        let _quiet = crate::heavy_test();
        use lx_pipe::gpu::{Core, GpuPipe};
        use lx_pipe::raw_prefix::{NativeGpuSourceCache, render_stock};
        let photo = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../bench/work/fullcorpus/rawspeed/panasonic/Panasonic_-_DMC-LX7_-_16_9.RW2");
        let before = lx_library::hash_file(&photo).unwrap();
        let source = lx_pipe::raw_input::open(&photo, lx_par::threads()).unwrap();
        let baseline = source.history(Default::default()).unwrap();
        let mut pipe = GpuPipe::with_core(Core::headless_vulkan().unwrap()).unwrap();
        pipe.start_native_develop_prewarm().unwrap().join().unwrap();
        let mut cache = NativeGpuSourceCache::default();
        let bounds = Some([1600, 1600]);
        cache.render_shared_drawn(&mut pipe, &source, &baseline, bounds).unwrap();
        let mut layers = grouped_exposure_fixture();
        let mut compare = |name: &str, layers: &[Layer]| {
            let mut history = baseline.clone();
            append(&source, &mut history, layers).unwrap();
            let start = Instant::now();
            let gpu = cache.render_shared_drawn(&mut pipe, &source, &history, bounds).unwrap();
            let gpu_ms = start.elapsed().as_secs_f64() * 1000.0;
            let cpu = render_stock(&source, &history, bounds).unwrap();
            assert_eq!((gpu.w, gpu.h), (cpu.w, cpu.h));
            let max = gpu.data.iter().zip(&cpu.data).map(|(a, b)| {
                assert!(a.is_finite() && b.is_finite());
                (a - b).abs()
            }).fold(0.0_f32, f32::max);
            eprintln!("Integrated GPU exposure {name}: {}x{}, {} lanes, {gpu_ms:.2} ms, max abs {max}",
                gpu.w, gpu.h, gpu.data.len());
            assert!(max <= 1e-5, "grouped GPU twin exceeded 1e-5");
        };
        for exposure in [0.6, 0.61, 0.62, 0.63, 0.64, 0.65] {
            layers[0].adjustments.exposure = exposure;
            compare(&exposure.to_string(), &layers);
        }
        layers[0].invert = true;
        layers[3].components.push(Component {
            source: Source::Path {
                points: vec![[0.33, 0.42], [0.43, 0.52], [0.34, 0.59]],
                feather: 0.015,
            },
            mode: Mode::Subtract,
            invert: false,
        });
        layers[4].components[0].source = Source::Ellipse {
            center: [0.66, 0.58], radii: [0.14, 0.18], feather: 0.05,
        };
        compare("inverted group with subtract path and ellipse", &layers);
        assert_eq!(pipe.uploads(), 1);
        assert_eq!(lx_library::hash_file(&photo).unwrap(), before);
    }

    /// Drawn masks sit on the corrected picture. Cold, from the kept corrected
    /// picture, and on the GPU.
    #[test]
    fn grouped_masks_follow_the_lens_profile() {
        let _quiet = crate::heavy_test();
        use lx_pipe::gpu::{Core, GpuPipe};
        use lx_pipe::raw_prefix::{PresencePreview, StockCache, render_stock, render_stock_cached};
        let photo = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../bench/work/fullcorpus/rawspeed/panasonic/Panasonic_-_DMC-LX7_-_16_9.RW2");
        let mut source = lx_pipe::raw_input::open(&photo, lx_par::threads()).unwrap();
        source.metadata.focal_length = 5.0;
        source.metadata.aperture = 2.0;
        let mut baseline = source.history(Default::default()).unwrap();
        let bounds = Some([1597, 1201]);
        let flat = render_stock(&source, &baseline, bounds).unwrap();
        let xml = br#"<root Lens="Synthetic" SensorFormatFactor="4.7" FocalLength="5"><PerspectiveModel FocalLengthX="0.8" ImageXCenter="0.51"
            RadialDistortParam1="-0.12" RadialDistortParam2="0.02"><VignetteModel FocalLengthX="0.8" VignetteModelParam1="-0.3"/></PerspectiveModel></root>"#;
        baseline.lens_profile = Some(([31; 32], std::sync::Arc::new(lx_profiles::parse_lcp(xml).unwrap())));
        // A small circle near a corner lands where it was drawn, in the size
        // that the same circle has without a lens.
        let centre = [0.16_f32, 0.2_f32];
        let mut no_lens = baseline.clone();
        no_lens.lens_profile = None;
        let measure = |base: &History| {
            let mut spot = Layer::new(1);
            spot.components.push(Component::new(Source::Circle { center: centre, radius: 0.05, feather: 0.001 }));
            spot.adjustments.exposure = 1.0;
            let mut history = base.clone();
            append(&source, &mut history, &[spot]).unwrap();
            let plain = render_stock(&source, base, bounds).unwrap();
            let spotted = render_stock(&source, &history, bounds).unwrap();
            let (mut n, mut sum) = (0.0f64, [0.0f64; 2]);
            for (i, (a, b)) in plain.data.chunks_exact(4).zip(spotted.data.chunks_exact(4)).enumerate() {
                if (a[1] - b[1]).abs() > 1e-3 {
                    n += 1.0;
                    sum[0] += (i % plain.w as usize) as f64 + 0.5;
                    sum[1] += (i / plain.w as usize) as f64 + 0.5;
                }
            }
            let off = [
                sum[0] / n - f64::from(centre[0]) * plain.w as f64,
                sum[1] / n - f64::from(centre[1]) * plain.h as f64,
            ];
            (off, (n / std::f64::consts::PI).sqrt())
        };
        let (off, radius) = measure(&baseline);
        let (control_off, control) = measure(&no_lens);
        let mut shading=baseline.clone();
        shading.lens_flags[0]=false;
        let (shading_off,shading_radius)=measure(&shading);
        assert!(shading_off.iter().zip(control_off).all(|(a,b)|(a-b).abs()<0.2));
        assert!((shading_radius-control).abs()<0.2);
        eprintln!("masks with a lens profile: off centre {off:?}, radius {radius:.2}; no lens {control_off:?}, {control:.2}");
        assert!(off.iter().all(|v| v.abs() < 1.5));
        assert!((radius / control - 1.0).abs() < 0.03);

        let mut pipe = GpuPipe::with_core(Core::headless_vulkan().unwrap()).unwrap();
        let mut preview = PresencePreview::default();
        let mut cache = StockCache::default();
        // That graph has no lens warp, so the app composites these layers.
        assert!(!can_register(&source, &baseline));
        let mut layers = grouped_exposure_fixture();
        for exposure in [0.6, 1.2, 0.3] {
            layers[0].adjustments.exposure = exposure;
            let mut history = baseline.clone();
            append(&source, &mut history, &layers).unwrap();
            let cold = render_stock(&source, &history, bounds).unwrap();
            let warm = render_stock_cached(&mut cache, &source, &history, bounds).unwrap();
            assert!(cold.data != flat.data);
            assert!(cold.data == warm.data, "kept picture differs at {exposure}");
        }

        // Local adjustments on the GPU. One preview outlives profile changes.
        let mut shape = grouped_exposure_fixture()[2].clone();
        shape.parent = None;
        shape.adjustments = Default::default();
        shape.adjustments.set_local_value("basic.shadows", 40.0);
        shape.adjustments.set_local_value(lx_semantic::spec(presence::IDS[0]).key, 35.0);
        let (mut pictures, mut seen) = (Vec::new(), Vec::new());
        for (name, base) in [("on", &baseline), ("off", &no_lens), ("on again", &baseline)] {
            let mut history = base.clone();
            append(&source, &mut history, &[shape.clone()]).unwrap();
            let cpu = render_stock(&source, &history, bounds).unwrap();
            let gpu = preview.render_gpu_twins(&mut pipe, &source, base, &history, bounds, |_| {}).unwrap().0;
            let max = gpu.data.iter().zip(&cpu.data).map(|(a, b)| (a - b).abs()).fold(0.0_f32, f32::max);
            eprintln!("masks with a lens profile, GPU local layer, lens {name}: max {max:e}");
            pictures.push((name, max));
            seen.push(gpu.data);
        }
        assert!(pictures.iter().all(|(_, max)| *max <= 1e-5), "{pictures:?}");
        let moved = seen[0].iter().zip(&seen[1]).filter(|(a, b)| (*a - *b).abs() > 1e-3).count();
        eprintln!("masks with a lens profile: {moved} of {} values moved by the lens", seen[0].len());
        assert!(moved > seen[0].len() / 10);
        assert!(seen[0] == seen[2]);
        let bytes=b"LUT_1D_SIZE 2\n0 0 0\n0.9 0.8 1";
        let mut looked=shading.clone();
        looked.look=Some((lx_profiles::look_hash(bytes),std::sync::Arc::new(lx_profiles::PreparedLook::parse(bytes,true).unwrap()),1.));
        let mut less=looked.clone();
        less.look.as_mut().unwrap().2=0.3;
        for base in [&looked,&less,&shading,&baseline,&looked] {
            let mut history=base.clone();
            append(&source,&mut history,&[shape.clone()]).unwrap();
            let cpu=render_stock(&source,&history,bounds).unwrap();
            let gpu=preview.render_gpu_twins(&mut pipe,&source,base,&history,bounds,|_|{}).unwrap().0;
            let max=cpu.data.iter().zip(&gpu.data).map(|(a,b)|(a-b).abs()).fold(0f32,f32::max);
            eprintln!("local mask look max {max:e}");
            assert!(max<=1e-5);
        }
    }

    #[test]
    fn grouped_presence_inherited_and_own_replays_in_darktable() {
        let _quiet = crate::heavy_test();
        if crate::test_support::run_isolated_with(|command| {
            // Haze Removal sums ambient light with an OpenMP float reduction.
            // Use its one-worker result as the oracle for every LX_THREADS value.
            command.env("OMP_NUM_THREADS", "1")
                .env("OMP_THREAD_LIMIT", "1")
                .env("OMP_DYNAMIC", "FALSE");
        }) {
            return;
        }
        let directory = crate::test_support::scratch("grouped-presence-");
        let original = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../bench/work/fullcorpus/rawspeed/panasonic/Panasonic_-_DMC-LX7_-_16_9.RW2");
        let before = lx_library::hash_file(&original).unwrap();
        let photo = directory.path().join("Grouped presence.rw2");
        std::fs::copy(&original, &photo).unwrap();
        let source = lx_pipe::raw_input::open(&photo, lx_par::threads()).unwrap();
        let baseline = source.history(Default::default()).unwrap();
        let mut layers = [Layer::group(1), Layer::group(2), Layer::new(3), Layer::new(4)];
        layers[1].parent = Some(1);
        layers[2].parent = Some(2);
        layers[3].parent = Some(1);
        for (index, center) in [(2, [0.29, 0.5]), (3, [0.71, 0.5])] {
            layers[index].components.push(Component::new(Source::Circle {
                center, radius: 0.12, feather: 0.05,
            }));
        }
        for id in presence::IDS {
            let key = lx_semantic::spec(id).key;
            layers[0].adjustments.set_local_value(key, 35.0);
            layers[2].adjustments.set_local_value(key, 60.0);
        }
        layers[2].opacity = 0.8;
        let engine = Engine::start(
            crate::default_paths().runtime, directory.path().join("config"), directory.path().join("cache"),
        ).unwrap();
        let id = engine.load(&photo).unwrap();
        let bounds = [480, 480];
        let stock = lx_pipe::raw_prefix::render_stock(&source, &baseline, Some(bounds)).unwrap();
        let mut inherited = None;
        let mut exact = true;
        for own in [false, true] {
            let mut history = baseline.clone();
            let mut layers = layers.clone();
            if !own {
                layers[2].adjustments = Adjustments::default();
            }
            assert!(needed(&layers));
            append(&source, &mut history, &layers).unwrap();
            for control in presence::IDS {
                let inherited = presence::edit(control, 35.0).unwrap();
                let own_edit = presence::edit(control, 60.0).unwrap();
                let operation = inherited.operation;
                let rows: Vec<_> = history.order().entries().iter()
                    .filter(|id| id.operation == operation && id.priority > 0)
                    .map(|id| history.active_rows().iter().rev().find(|row| &row.instance == id).unwrap())
                    .collect();
                let names: Vec<_> = rows.iter().map(|row| row.instance_name.as_str()).collect();
                assert_eq!(names, if own { &["Group 1", "Mask 3"][..] } else { &["Group 1"][..] });
                // Group and leaf instances use the same parameter bytes as global Presence.
                assert_eq!(rows[0].params, inherited.params);
                if own {
                    assert_eq!(rows[1].params, own_edit.params);
                }
                assert!(rows.iter().all(|row| {
                    history.blend_params(&row.instance).unwrap().mask_mode
                        == BlendParams::UNIFORM | BlendParams::DRAWN
                }));
            }
            let xmp = directory.path().join(if own { "own.xmp" } else { "inherited.xmp" });
            std::fs::write(&xmp, grouped_xmp(&history)).unwrap();
            engine.apply_xmp(id, &xmp).unwrap();
            let reference = engine.preview_render(id, RenderSize::Fit(bounds[0], bounds[1])).unwrap();
            engine.preview_close(id).unwrap();
            let native = lx_pipe::raw_prefix::render_stock(&source, &history, Some(bounds)).unwrap();
            assert_eq!((native.w, native.h), (reference.w, reference.h));
            let sample = |image: &lx_core::ImageF32, x: f32| {
                let i = ((image.h / 2 * image.w + (x * image.w as f32) as u32) * 4) as usize;
                [image.data[i].to_bits(), image.data[i + 1].to_bits(), image.data[i + 2].to_bits()]
            };
            for x in [0.29, 0.71] {
                assert_ne!(sample(&native, x), sample(&stock, x), "inherited Presence at {x}");
            }
            if own {
                let inherited = inherited.as_ref().unwrap();
                assert_ne!(sample(&native, 0.29), sample(inherited, 0.29));
                // Presence uses spatial filters. The child's additional adjustment can
                // change the input to a later group operation, even at the sibling.
            }
            let hash = |frame: &lx_core::ImageF32| blake3::hash(bytemuck::cast_slice(&frame.data));
            eprintln!("Grouped Presence own={own}, {} lanes: darktable {}, native {}",
                native.data.len(), hash(&reference), hash(&native));
            let (mismatches, max) = native.data.iter().zip(&reference.data).fold(
                (0, 0.0_f32), |(count, max), (a, b)| {
                    (count + usize::from(a.to_bits() != b.to_bits()), max.max((a - b).abs()))
                },
            );
            eprintln!("Grouped Presence own={own}: {mismatches} mismatches, max abs {max}");
            exact &= mismatches == 0;
            inherited = Some(native);
        }
        for control in presence::IDS {
            let mut history = baseline.clone();
            let mut layers = layers.clone();
            for layer in &mut layers {
                for id in presence::IDS.into_iter().filter(|&id| id != control) {
                    layer.adjustments.set_local_value(lx_semantic::spec(id).key, 0.0);
                }
            }
            append(&source, &mut history, &layers).unwrap();
            let operation = presence::edit(control, 35.0).unwrap().operation;
            let xmp = directory.path().join(format!("{operation}.xmp"));
            std::fs::write(&xmp, grouped_xmp(&history)).unwrap();
            engine.apply_xmp(id, &xmp).unwrap();
            let reference = engine.preview_render(id, RenderSize::Fit(bounds[0], bounds[1])).unwrap();
            engine.preview_close(id).unwrap();
            let native = lx_pipe::raw_prefix::render_stock(&source, &history, Some(bounds)).unwrap();
            assert_eq!((native.w, native.h), (reference.w, reference.h));
            let mismatches = native.data.iter().zip(&reference.data)
                .filter(|(a, b)| a.to_bits() != b.to_bits()).count();
            eprintln!("Grouped Presence {operation}: {mismatches} mismatches");
            exact &= mismatches == 0;
        }
        assert_eq!(lx_library::hash_file(&original).unwrap(), before);
        assert_eq!(lx_library::hash_file(&photo).unwrap(), before);
        assert!(exact, "grouped Presence must replay bit-for-bit");
    }
}
