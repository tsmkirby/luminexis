//! Translate the catalogue's drawn layers into public native history instances.

use super::adjustments::{CURVE, DENOISE, LOCAL_CONTRAST, WB_PRESET, WHEELS};
use lx_history::{BlendParams, History, Instance, StoredForm};
use lx_mask::{Mode, Pos};
use lx_pipe::raw_input::RawSource;
use lx_semantic::masks::{Adjustments, Layer, Source};
use lx_semantic::{ControlId, Grade, GradeRange, NativeWrite, SemanticState, mixer, presence};
use std::collections::BTreeMap;

pub(crate) fn needed(layers: &[Layer]) -> bool {
    layers.iter().any(|layer| {
        layer.enabled
            && layer.opacity > 0.0
            && !layer.components.is_empty()
            && !layer.adjustments.local.is_empty()
    })
}

pub(crate) fn append(
    source: &RawSource,
    history: &mut History,
    layers: &[Layer],
) -> Result<(), String> {
    let registration = Registration::new(source, history)?;
    let mut forms = Forms::default();
    // A duplicate is inserted immediately after the base. Reverse insertion
    // keeps same-operation instances in the catalogue's layer order.
    for layer in layers.iter().rev().filter(|layer| {
        layer.enabled
            && layer.opacity > 0.0
            && !layer.components.is_empty()
            && (!layer.adjustments.local.is_empty()
                || layer.adjustments.exposure != 0.0
                || layer.adjustments.sharpening != 0.0)
    }) {
        let group = forms.group(layer, layers, &registration)?;
        for id in presence::IDS {
            let key = lx_semantic::spec(id).key;
            if let Some(edit) = presence::edit(id, f64::from(layer.adjustments.local_value(key))) {
                append_presence(history, edit, Some(layer), group, &forms.pending)?;
                forms.pending.clear();
            }
        }
        for (module, writes) in module_writes(&layer.adjustments) {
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
    if let Some(&preset) = lx_semantic::wb::PRESETS.get(value(WB_PRESET) as usize) {
        state.set_preset(preset);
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

struct Registration {
    sensor: [f32; 2],
    prepared: [f32; 2],
    crop_offset: [f32; 2],
    orientation: i32,
}

impl Registration {
    fn new(source: &RawSource, history: &History) -> Result<Self, String> {
        for module in ["lens", "rotatepixels", "crop"] {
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
        Ok(Self {
            sensor: [raw.width as f32, raw.height as f32],
            prepared: [
                (raw.width - left - right) as f32,
                (raw.height - top - bottom) as f32,
            ],
            crop_offset: [left as f32, top as f32],
            orientation,
        })
    }

    fn swapped(&self) -> bool {
        self.orientation & 4 != 0
    }

    fn point(&self, mut point: Pos) -> Pos {
        if self.swapped() {
            point.swap(0, 1);
        }
        if self.orientation & 2 != 0 {
            point[0] = 1.0 - point[0];
        }
        if self.orientation & 1 != 0 {
            point[1] = 1.0 - point[1];
        }
        std::array::from_fn(|i| {
            (point[i] * self.prepared[i] + self.crop_offset[i]) / self.sensor[i]
        })
    }

    fn length(&self, length: f32) -> f32 {
        length * self.prepared[0].min(self.prepared[1]) / self.sensor[0].min(self.sensor[1])
    }
}

#[derive(Default)]
struct Forms {
    next: i32,
    pending: Vec<StoredForm>,
    groups: BTreeMap<u64, i32>,
}

impl Forms {
    fn id(&mut self) -> i32 {
        self.next += 1;
        self.next
    }

    fn push(&mut self, id: i32, kind: u32, count: usize, points: Vec<u8>) {
        self.pending.push(StoredForm {
            id,
            kind,
            name: String::new(),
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
    ) -> Result<i32, String> {
        if let Some(&id) = self.groups.get(&layer.id) {
            return Ok(id);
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
                        .find(|candidate| candidate.id == *previous)
                        .ok_or("Missing reused mask layer")?;
                    (
                        self.group(earlier, &layers[..index], reg)?,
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
            children.extend(child.to_le_bytes());
            children.extend(id.to_le_bytes());
            children.extend((state as u32).to_le_bytes());
            children.extend(opacity.to_le_bytes());
        }
        self.push(id, 4, layer.components.len(), children);
        self.groups.insert(layer.id, id);
        Ok(id)
    }

    fn shape(&mut self, source: &Source, reg: &Registration) -> Result<i32, String> {
        let (kind, count, bytes) = match source {
            Source::Circle {
                center,
                radius,
                feather,
            } => {
                let [x, y] = reg.point(*center);
                (
                    1,
                    1,
                    floats([x, y, reg.length(*radius), reg.length(*feather)]),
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
                    reg.length(a),
                    reg.length(b),
                    0.0,
                    reg.length(*feather),
                ]);
                bytes.extend(0_u32.to_le_bytes());
                (32, 1, bytes)
            }
            Source::Path { points, feather } if points.len() >= 3 => {
                let mut bytes = Vec::new();
                for &point in points {
                    let [x, y] = reg.point(point);
                    let border = reg.length(*feather);
                    bytes.extend(floats([x, y, x, y, x, y, border, border]));
                    bytes.extend(1_u32.to_le_bytes());
                }
                (2, points.len(), bytes)
            }
            _ => return Err("Native adjustments require a circle, ellipse or path mask".into()),
        };
        let id = self.id();
        self.push(id, kind, count, bytes);
        Ok(id)
    }
}

fn floats<const N: usize>(values: [f32; N]) -> Vec<u8> {
    values.into_iter().flat_map(f32::to_le_bytes).collect()
}

fn error(error: impl std::fmt::Display) -> String {
    error.to_string()
}
