//! Resolve stored blend settings at native CPU processing stages.

use std::{collections::HashMap, sync::Arc};

use lx_blend::{
    BlendError, BlendMode, ColorSpace, MaskPlane, Roi,
    drawn::{self, GroupChild, PointTransform, RasterError},
    ranges::Parameters,
    refinement::{self, FeatherGuide, PostRefinement, RefinementImages},
    rgb_mask::{MaskSettings, RgbMaskSpace},
};
use lx_history::{BlendParams, History, HistoryError, Instance, StoredForm, modules};

use super::{MaskInstance, MaskRender, MaskStage, MaskTransportError, prepare_raster};

const BLEND_RASTER_ID: i32 = 0;

#[derive(Debug)]
pub enum HistoryMaskError {
    History(HistoryError),
    Blend(BlendError),
    Transport(MaskTransportError),
    InvalidForm(i32),
    UnsupportedForm { id: i32, kind: u32, version: i32 },
    Drawn { id: i32, source: RasterError },
    UnsupportedColorSpace(i32),
    StageOrder,
}

impl std::fmt::Display for HistoryMaskError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for HistoryMaskError {}

impl From<BlendError> for HistoryMaskError {
    fn from(error: BlendError) -> Self {
        Self::Blend(error)
    }
}

impl From<MaskTransportError> for HistoryMaskError {
    fn from(error: MaskTransportError) -> Self {
        Self::Transport(error)
    }
}

struct Binding {
    raster_key: MaskInstance,
    active: bool,
    drawn_allowed: bool,
    params: BlendParams,
    input: Roi,
    output: Roi,
}

/// One tile's history-driven mask state. Recreate it after a cursor or stage change.
pub struct HistoryMasks<'a> {
    bindings: HashMap<Instance, Binding>,
    raster: MaskRender<'a>,
    forms: Forms<'a>,
}

/// Colorspace needed after the module processes its native input.
#[derive(Clone, Copy, Debug)]
pub enum HistoryBlendSpace {
    Raw,
    Color(ColorSpace),
}

/// Live module buffers must already be in the history-selected blend space.
pub struct BlendStage<'a> {
    pub input: &'a [f32],
    pub output: &'a mut [f32],
    pub input_scale: f32,
    pub scene: RgbMaskSpace<'a>,
    pub display: RgbMaskSpace<'a>,
    /// Thresholded, filtered detail coverage transported to this stage.
    pub details: Option<MaskPlane<'a>>,
}

impl<'a> HistoryMasks<'a> {
    /// Bind each native stage to its darktable operation and multi-instance priority.
    /// Include upstream geometry stages even if they do not blend. The native
    /// scheduler processes these instances in the same order for this tile.
    pub fn new(
        history: &'a History,
        image_size: [u32; 2],
        stages: &'a [MaskStage<'a>],
        instances: &[Instance],
    ) -> Result<Self, HistoryMaskError> {
        if stages.len() != instances.len() {
            return Err(MaskTransportError::Registration.into());
        }
        let raster = MaskRender::new(stages)?;
        let mut bindings = HashMap::with_capacity(stages.len());
        let mut previous = None;
        for (stage, instance) in stages.iter().zip(instances) {
            if let Some(position) = history.order().position(instance) {
                if previous.is_some_and(|previous| position < previous) {
                    return Err(HistoryMaskError::StageOrder);
                }
                previous = Some(position);
            }
            let effective = history
                .effective(instance)
                .map_err(HistoryMaskError::History)?;
            let module = &modules()[instance.operation.as_str()];
            let binding = Binding {
                raster_key: stage.instance,
                active: stage.active && effective.enabled && module.flags & (1 << 1) != 0,
                drawn_allowed: module.flags & (1 << 10) == 0,
                params: history
                    .blend_params(instance)
                    .map_err(HistoryMaskError::History)?,
                input: stage.input,
                output: stage.output,
            };
            if bindings.insert(instance.clone(), binding).is_some() {
                return Err(MaskTransportError::DuplicateInstance.into());
            }
        }
        Ok(Self {
            bindings,
            raster,
            forms: Forms::new(history, image_size),
        })
    }

    /// Query whether both module buffers need conversion before [Self::apply].
    /// A stage that does not blend returns None.
    pub fn blend_space(
        &self,
        instance: &Instance,
    ) -> Result<Option<HistoryBlendSpace>, HistoryMaskError> {
        self.bindings
            .get(instance)
            .ok_or(MaskTransportError::UnknownInstance)?
            .blend_space()
    }

    /// Run one scheduled module, then blend against its preserved input.
    /// The scheduler resolves enablement. Use this when the module already
    /// processes in its blend space, or call [Self::apply] after conversion.
    pub fn process(
        &mut self,
        instance: &Instance,
        buffers: BlendStage<'_>,
        process: impl FnOnce(&[f32], &mut [f32]),
    ) -> Result<bool, HistoryMaskError> {
        self.blend_space(instance)?;
        process(buffers.input, buffers.output);
        self.apply(instance, buffers)
    }

    /// Blend a freshly processed stage and publish its final weights for subsequent stages.
    pub fn apply(
        &mut self,
        instance: &Instance,
        buffers: BlendStage<'_>,
    ) -> Result<bool, HistoryMaskError> {
        let binding = self
            .bindings
            .get(instance)
            .ok_or(MaskTransportError::UnknownInstance)?;
        let p = &binding.params;
        let space = match binding.blend_space()? {
            None => return Ok(false),
            Some(HistoryBlendSpace::Raw) => None,
            Some(HistoryBlendSpace::Color(space)) => Some(space),
        };
        let ro = binding.output;
        let ri = binding.input;
        let area = ro
            .width
            .checked_mul(ro.height)
            .ok_or(BlendError::BufferSize)?;
        let mut weights = vec![0.0; area];
        let opacity = (p.opacity * 0.01).clamp(0.0, 1.0);
        if p.mask_mode == BlendParams::UNIFORM {
            weights.fill(opacity);
        } else {
            if p.mask_mode & BlendParams::RASTER != 0 {
                let source = p
                    .raster_source
                    .as_ref()
                    .and_then(|id| self.bindings.get(id));
                let raster = match source {
                    Some(source) => {
                        self.raster
                            .raster(source.raster_key, p.raster_id, binding.raster_key)?
                    }
                    None => None,
                };
                prepare_raster(
                    &mut weights,
                    ro,
                    raster.as_ref().map(super::RasterMask::plane),
                    p.opacity,
                    p.raster_invert,
                )?;
                if raster.is_some() {
                    apply_details(&mut weights, ro, buffers.details, p.details)?;
                }
            } else {
                let inclusive = p.combine & BlendParams::INCLUSIVE != 0;
                let draw_invert = p.combine & BlendParams::DRAWN_INVERT != 0;
                if p.mask_mode & BlendParams::DRAWN != 0 && binding.drawn_allowed {
                    let points = self.raster.points_through(binding.raster_key)?;
                    if self.forms.rasterize(p.form_id, &points, ro, &mut weights)? {
                        if draw_invert {
                            for weight in &mut weights {
                                *weight = 1.0 - *weight;
                            }
                        }
                    } else {
                        weights.fill(if draw_invert { 0.0 } else { 1.0 });
                    }
                } else {
                    weights.fill(if inclusive { 0.0 } else { 1.0 });
                }
                apply_details(&mut weights, ro, buffers.details, p.details)?;
                let settings = MaskSettings {
                    opacity_percent: p.opacity,
                    conditional: p.mask_mode & BlendParams::PARAMETRIC != 0,
                    inclusive,
                    invert: p.combine & BlendParams::INVERT != 0,
                };
                let ranges = Parameters {
                    flags: p.channel_flags,
                    points: p.ranges,
                    boosts: p.boosts,
                };
                match space {
                    Some(ColorSpace::Lab) => lx_blend::lab::make_parametric_mask(
                        buffers.input,
                        ri,
                        buffers.output,
                        ro,
                        &mut weights,
                        &ranges,
                        settings,
                    )?,
                    Some(space) => lx_blend::rgb_mask::make_parametric_mask(
                        buffers.input,
                        ri,
                        buffers.output,
                        ro,
                        &mut weights,
                        &ranges,
                        settings,
                        match space {
                            ColorSpace::SceneRgb => buffers.scene,
                            _ => buffers.display,
                        },
                    )?,
                    None => lx_blend::raw::prepare_mask(&mut weights, p.opacity, settings.invert),
                }
            }
            let post = PostRefinement {
                opacity_percent: p.opacity,
                feather_radius: p.feather_radius,
                feather_guide: match p.feather_guide {
                    1 => FeatherGuide::InputBeforeBlur,
                    2 => FeatherGuide::OutputBeforeBlur,
                    6 => FeatherGuide::OutputAfterBlur,
                    _ => FeatherGuide::InputAfterBlur,
                },
                feather_version: p.feather_version,
                blur_radius: p.blur_radius,
                contrast: p.contrast,
                brightness: p.brightness,
            };
            let images = space.map(|space| RefinementImages {
                input: buffers.input,
                input_roi: ri,
                output: buffers.output,
                channels: 4,
                space,
            });
            post.apply(&mut weights, ro, buffers.input_scale, images)?;
        }
        let plane = MaskPlane::new(ro, &weights)?;
        let mode = BlendMode::from_bits(p.mode);
        match space {
            None => {
                lx_blend::raw::blend(buffers.input, ri, buffers.output, ro, plane, mode, false)?
            }
            Some(ColorSpace::Lab) => {
                lx_blend::lab::blend(buffers.input, ri, buffers.output, ro, plane, mode, false)?
            }
            Some(ColorSpace::DisplayRgb) => {
                lx_blend::display::blend(buffers.input, ri, buffers.output, ro, plane, mode, false)?
            }
            Some(ColorSpace::SceneRgb) => lx_blend::scene::blend(
                buffers.input,
                ri,
                buffers.output,
                ro,
                plane,
                lx_blend::scene::Settings {
                    mode,
                    exposure: p.parameter,
                    inherit_mask_display: false,
                },
            )?,
        }
        if self.bindings.values().any(|consumer| {
            consumer.active
                && consumer.params.mask_mode & BlendParams::UNIFORM != 0
                && consumer.params.raster_id == BLEND_RASTER_ID
                && consumer.params.raster_source.as_ref() == Some(instance)
        }) {
            self.raster
                .publish(binding.raster_key, BLEND_RASTER_ID, ro, Arc::from(weights))?;
        }
        Ok(true)
    }

    /// Native operations can publish their own raster planes into the same render.
    pub fn publish(
        &mut self,
        instance: &Instance,
        id: i32,
        plane: MaskPlane<'_>,
    ) -> Result<(), HistoryMaskError> {
        let binding = self
            .bindings
            .get(instance)
            .ok_or(MaskTransportError::UnknownInstance)?;
        self.raster.publish(
            binding.raster_key,
            id,
            plane.roi(),
            Arc::from(plane.weights()),
        )?;
        Ok(())
    }
}

impl Binding {
    fn blend_space(&self) -> Result<Option<HistoryBlendSpace>, HistoryMaskError> {
        if !self.active
            || self.params.mask_mode & BlendParams::UNIFORM == 0
            || !self.input.contains(self.output)
        {
            return Ok(None);
        }
        let space = match self.params.space {
            1 => HistoryBlendSpace::Raw,
            2 => HistoryBlendSpace::Color(ColorSpace::Lab),
            3 => HistoryBlendSpace::Color(ColorSpace::DisplayRgb),
            4 => HistoryBlendSpace::Color(ColorSpace::SceneRgb),
            other => return Err(HistoryMaskError::UnsupportedColorSpace(other)),
        };
        Ok(Some(space))
    }
}

fn apply_details(
    weights: &mut [f32],
    roi: Roi,
    detail: Option<MaskPlane<'_>>,
    level: f32,
) -> Result<(), BlendError> {
    if level.abs() > 1e-6
        && let Some(detail) = detail
    {
        refinement::apply_detail(weights, roi, detail)?;
    }
    Ok(())
}

pub(crate) struct Forms<'a> {
    forms: HashMap<i32, &'a StoredForm>,
    image_size: [u32; 2],
}

impl<'a> Forms<'a> {
    pub(crate) fn new(history: &'a History, image_size: [u32; 2]) -> Self {
        let mut forms = HashMap::new();
        for form in history.active_forms() {
            forms.entry(form.id).or_insert(form);
        }
        Self { forms, image_size }
    }

    /// Returns false only for an absent root form.
    pub(crate) fn rasterize(
        &self,
        id: i32,
        transform: &impl PointTransform,
        roi: Roi,
        output: &mut [f32],
    ) -> Result<bool, HistoryMaskError> {
        if !self.forms.contains_key(&id) {
            return Ok(false);
        }
        self.render(id, transform, roi, output, &mut Vec::new())?;
        Ok(true)
    }

    fn render(
        &self,
        id: i32,
        transform: &impl PointTransform,
        roi: Roi,
        output: &mut [f32],
        ancestors: &mut Vec<i32>,
    ) -> Result<(), HistoryMaskError> {
        let form = self.forms[&id];
        let kind = form.kind & !((1 << 3) | (1 << 7));
        let unsupported = || HistoryMaskError::UnsupportedForm {
            id,
            kind: form.kind,
            version: form.version,
        };
        if form.version != 6 {
            return Err(unsupported());
        }
        let stride = match kind {
            1 | 4 => 16,
            16 | 32 => 28,
            2 => 36,
            64 => 44,
            _ => return Err(unsupported()),
        };
        if form.point_count.checked_mul(stride) != Some(form.points.len())
            || (!matches!(kind, 2 | 4 | 64) && form.point_count != 1)
        {
            return Err(HistoryMaskError::InvalidForm(id));
        }
        let draw_error = |source| HistoryMaskError::Drawn { id, source };
        let bytes = &form.points;
        let pair = |offset| [float(bytes, offset), float(bytes, offset + 4)];
        match kind {
            1 => stored_circle(bytes)
            .rasterize_roi(self.image_size, roi, transform, output)
            .map_err(draw_error)?,
            2 => {
                let knots = stored_path(bytes);
                let samples = drawn::path::sample_stored(&knots, self.image_size, transform)
                    .map_err(draw_error)?;
                samples
                    .outline()
                    .rasterize_roi(roi, output)
                    .map_err(draw_error)?;
            }
            16 => drawn::gradient::Gradient {
                anchor: pair(0),
                rotation_degrees: float(bytes, 8),
                compression: float(bytes, 12),
                curvature: float(bytes, 20),
                sigmoidal: word(bytes, 24) == 2,
            }
            .rasterize_roi(self.image_size, roi, transform, output)
            .map_err(draw_error)?,
            32 => stored_ellipse(bytes)
            .rasterize_roi(self.image_size, roi, transform, output)
            .map_err(draw_error)?,
            64 => {
                let knots: Vec<_> = bytes
                    .chunks_exact(stride)
                    .map(|knot| {
                        let pair = |offset| [float(knot, offset), float(knot, offset + 4)];
                        drawn::brush::Knot {
                            corner: pair(0),
                            incoming: pair(8),
                            outgoing: pair(16),
                            border: pair(24),
                            density: float(knot, 32),
                            hardness: float(knot, 36),
                        }
                    })
                    .collect();
                let samples = drawn::brush::sample_stored(&knots, self.image_size, transform)
                    .map_err(draw_error)?;
                drawn::brush::rasterize_roi(&samples, roi, output).map_err(draw_error)?;
            }
            4 => {
                if ancestors.contains(&id) || ancestors.len() >= 64 {
                    return Err(HistoryMaskError::InvalidForm(id));
                }
                ancestors.push(id);
                let mut scratch = vec![0.0; output.len()];
                for (child_id, state, opacity) in stored_group_children(bytes) {
                    if self.forms.contains_key(&child_id) {
                        scratch.fill(0.0);
                        self.render(child_id, transform, roi, &mut scratch, ancestors)?;
                        drawn::combine_group_roi(
                            roi,
                            output,
                            &[GroupChild {
                                plane: MaskPlane::new(roi, &scratch)?,
                                state,
                                opacity,
                            }],
                        )?;
                    }
                }
                ancestors.pop();
            }
            _ => unreachable!(),
        }
        Ok(())
    }
}

pub(crate) fn stored_circle(bytes: &[u8]) -> drawn::circle::Circle {
    drawn::circle::Circle {
        center: [float(bytes, 0), float(bytes, 4)],
        radius: float(bytes, 8),
        feather: float(bytes, 12),
    }
}

pub(crate) fn stored_ellipse(bytes: &[u8]) -> drawn::ellipse::Ellipse {
    drawn::ellipse::Ellipse {
        center: [float(bytes, 0), float(bytes, 4)],
        radii: [float(bytes, 8), float(bytes, 12)],
        rotation_degrees: float(bytes, 16),
        feather: float(bytes, 20),
        proportional_feather: word(bytes, 24) & 1 != 0,
    }
}

pub(crate) fn stored_path(bytes: &[u8]) -> Vec<drawn::path::Knot> {
    bytes.chunks_exact(36).map(|knot| {
        let pair = |offset| [float(knot, offset), float(knot, offset + 4)];
        drawn::path::Knot {
            corner: pair(0),
            incoming: pair(8),
            outgoing: pair(16),
            border: pair(24),
        }
    }).collect()
}

pub(crate) fn stored_group_children(bytes: &[u8]) -> impl Iterator<Item = (i32, u32, f32)> + '_ {
    bytes.chunks_exact(16)
        .map(|child| (word(child, 0) as i32, word(child, 8), float(child, 12)))
}

fn word(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn float(bytes: &[u8], offset: usize) -> f32 {
    f32::from_bits(word(bytes, offset))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::masks::MaskGeometry;
    use lx_history::{ImageMetadata, ImportedHistory, ImportedRow, IopOrder, LoadOptions};

    #[test]
    fn graph_blends_exposure_before_color_balance_and_reuses_its_raster() {
        let image = ImageMetadata::default();
        let defaults = History::load(image.clone(), LoadOptions::default()).unwrap();
        let exposure = Instance::base("exposure");
        let color = Instance::base("colorbalancergb");
        let row = |instance: &Instance, raster_consumer: bool| {
            let default = defaults.defaults(instance).unwrap();
            let mut blend = default.blend;
            let flags = BlendParams::UNIFORM
                | if raster_consumer {
                    BlendParams::RASTER
                } else {
                    0
                };
            blend[..4].copy_from_slice(&flags.to_le_bytes());
            blend[16..20].copy_from_slice(&50.0f32.to_le_bytes());
            if raster_consumer {
                blend[388..396].copy_from_slice(b"exposure");
                blend[396..420].fill(0);
            }
            ImportedRow {
                instance: instance.clone(),
                version: modules()[instance.operation.as_str()].version,
                enabled: true,
                params: default.params,
                blend_version: 14,
                blend,
                instance_name: String::new(),
                hand_edited: true,
            }
        };
        let history = History::load_import(
            image,
            LoadOptions::default(),
            ImportedHistory {
                rows: vec![row(&color, true), row(&exposure, false)],
                history_end: 2,
                order: IopOrder::from_text("rawprepare,0,exposure,0,colorbalancergb,0,gamma,0")
                    .unwrap(),
                auto_presets_applied: true,
                masks_history: Vec::new(),
            },
        )
        .unwrap();
        assert!(history.import_issues().is_empty());
        let ids = [exposure, color];
        let roi = Roi {
            x: 0,
            y: 0,
            width: 2,
            height: 1,
            scale: 1.0,
        };
        let stages = std::array::from_fn::<_, 2, _>(|index| MaskStage {
            instance: index as u64,
            active: true,
            writes_raster: true,
            input: roi,
            output: roi,
            geometry: MaskGeometry::None,
        });
        assert!(matches!(
            HistoryMasks::new(&history, [2, 1], &stages, &[ids[1].clone(), ids[0].clone()]),
            Err(HistoryMaskError::StageOrder)
        ));
        let mut graph = HistoryMasks::new(&history, [2, 1], &stages, &ids).unwrap();
        let input = [0.125, 0.25, 0.5, 0.0, 0.5, 0.25, 0.125, 0.0];
        let mut exposed = [0.0; 8];
        fn stage<'a>(input: &'a [f32], output: &'a mut [f32]) -> BlendStage<'a> {
            BlendStage {
                input,
                output,
                input_scale: 1.0,
                scene: RgbMaskSpace::Scene(None),
                display: RgbMaskSpace::Display(None),
                details: None,
            }
        }
        let exposure = lx_op_exposure::Data::from_committed(0.0, 1.0, 0.0, 0.0, false);
        assert!(
            graph
                .process(&ids[0], stage(&input, &mut exposed), |src, dst| {
                    lx_op_exposure::process(&exposure, src, 2, 4, dst)
                })
                .unwrap()
        );
        assert_eq!(
            exposed,
            [0.1875, 0.375, 0.75, 0.5, 0.75, 0.375, 0.1875, 0.5]
        );

        let profile = lx_op_colorbalancergb::WorkProfile::linear_rec2020();
        let params = lx_op_colorbalancergb::Params {
            contrast: 0.25,
            ..Default::default()
        };
        let mut actual = [0.0; 8];
        assert!(
            graph
                .process(&ids[1], stage(&exposed, &mut actual), |src, dst| {
                    dst.copy_from_slice(&lx_op_colorbalancergb::process(
                        src, 2, 1, &params, &profile,
                    ));
                })
                .unwrap()
        );
        let mut expected = lx_op_colorbalancergb::process(&exposed, 2, 1, &params, &profile);
        lx_blend::scene::blend(
            &exposed,
            roi,
            &mut expected,
            roi,
            MaskPlane::new(roi, &[0.25; 2]).unwrap(),
            lx_blend::scene::Settings {
                mode: BlendMode::NORMAL,
                exposure: 0.0,
                inherit_mask_display: false,
            },
        )
        .unwrap();
        assert_eq!(
            actual.map(f32::to_bits).as_slice(),
            expected
                .iter()
                .map(|value| value.to_bits())
                .collect::<Vec<_>>()
        );
    }
}
