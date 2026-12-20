//! Owned preview tables read from the Little CMS 2.20 transform pipelines.
//! All pointers stay within this wrapper and the transform retains ownership.

use super::{Error, Transform, ffi};
use std::{ffi::c_void, slice};

const MAX_DIMENSIONS: usize = 15;
const MAX_TABLE_ENTRIES: usize = 8 * 1024 * 1024;
const MAX_STAGES: usize = 24;

#[derive(Debug)]
pub enum PreviewCurve {
    /// Exactly one result for each 16-bit input code of a tabulated curve.
    Quantized(Box<[u16]>),
    /// Uniform samples on [-1, 2] at 131072 intervals per unit. Two tails
    /// follow, each with 2048 mantissa intervals per octave from 1 to 2^31.
    Sampled(Box<[f32]>),
}

#[derive(Debug)]
pub enum PreviewStage {
    Matrix {
        inputs: u32,
        outputs: u32,
        coefficients: Vec<f64>,
        offsets: Vec<f64>,
    },
    LabToXyz,
    XyzToLab,
    LabV2ToV4,
    LabV4ToV2,
    ClipNegatives,
    Curves(Vec<PreviewCurve>),
    Clut16 {
        dimensions: Vec<u32>,
        outputs: u32,
        values: Vec<u16>,
    },
}

#[derive(Debug)]
pub struct PreviewTables {
    pub color: Vec<PreviewStage>,
    pub gamut: Option<Vec<PreviewStage>>,
    pub alarm: [f32; 3],
}

#[repr(C)]
struct CurveData {
    count: u32,
    curves: *const *const ffi::ToneCurve,
}

#[repr(C)]
struct MatrixData {
    coefficients: *const f64,
    offset: *const f64,
}

#[repr(C)]
struct Interpolation {
    context: ffi::Context,
    flags: u32,
    inputs: u32,
    outputs: u32,
    samples: [u32; MAX_DIMENSIONS],
    domain: [u32; MAX_DIMENSIONS],
    strides: [u32; MAX_DIMENSIONS],
    table: *const c_void,
    function: *const c_void,
}

#[repr(C)]
struct ClutData {
    table: *const c_void,
    params: *const Interpolation,
    entries: u32,
    is_float: i32,
}

// These public 2.20 accessors are not exposed by the pinned Rust bindings.
unsafe extern "C" {
    fn cmsGetTransformPipeline(transform: ffi::HTRANSFORM) -> *const ffi::Pipeline;
    fn cmsGetTransformGamutCheckPipeline(transform: ffi::HTRANSFORM) -> *const ffi::Pipeline;
    // The upstream Rust declaration returns a reference, although the C API
    // uses NULL for tabulated curves. Use the nullable pointer ABI here.
    #[link_name = "cmsGetToneCurveSegment"]
    fn tone_curve_segment(index: i32, curve: *const ffi::ToneCurve) -> *const c_void;
}

impl Transform {
    /// Copy the stages of this transform for a Lab-to-RGB preview. Unhandled
    /// stages return an error so the caller can use the exact CPU transform.
    pub fn preview_tables(&self) -> Result<PreviewTables, Error> {
        // SAFETY: `self` keeps the immutable transform and all stage data alive.
        unsafe {
            let color = cmsGetTransformPipeline(self.0.raw);
            let gamut = cmsGetTransformGamutCheckPipeline(self.0.raw);
            let mut codes = [0u16; 16];
            ffi::cmsGetAlarmCodesTHR(self.0._context.0, codes.as_mut_ptr());
            Ok(PreviewTables {
                color: copy_pipeline(color, 3)?,
                gamut: if gamut.is_null() {
                    None
                } else {
                    Some(copy_pipeline(gamut, 1)?)
                },
                alarm: std::array::from_fn(|i| (f64::from(codes[i]) / 65535.0) as f32),
            })
        }
    }
}

// Each copy is made while its owning transform is borrowed. Stage signatures
// determine the official lcms2_plugin.h layout that cmsStageData points to.
unsafe fn copy_pipeline(
    pipeline: *const ffi::Pipeline,
    outputs: u32,
) -> Result<Vec<PreviewStage>, Error> {
    use ffi::StageSignature as Signature;
    if pipeline.is_null() {
        return Err(Error::UnsupportedPreview);
    }
    unsafe {
        if ffi::cmsPipelineInputChannels(pipeline) != 3
            || ffi::cmsPipelineOutputChannels(pipeline) != outputs
        {
            return Err(Error::UnsupportedPreview);
        }
        let mut stages = Vec::new();
        let mut stage = ffi::cmsPipelineGetPtrToFirstStage(pipeline);
        for _ in 0..MAX_STAGES {
            if stage.is_null() {
                return Ok(stages);
            }
            let inputs = ffi::cmsStageInputChannels(stage);
            let outputs = ffi::cmsStageOutputChannels(stage);
            if !(1..=4).contains(&inputs) || !(1..=4).contains(&outputs) {
                return Err(Error::UnsupportedPreview);
            }
            let data = ffi::cmsStageData(stage);
            let desc = match ffi::cmsStageType(stage) {
                Signature::IdentityElemType => None,
                Signature::Lab2XYZElemType => Some(PreviewStage::LabToXyz),
                Signature::XYZ2LabElemType => Some(PreviewStage::XyzToLab),
                Signature::LabV2toV4 => Some(PreviewStage::LabV2ToV4),
                Signature::LabV4toV2 => Some(PreviewStage::LabV4ToV2),
                Signature::ClipNegativesElemType => Some(PreviewStage::ClipNegatives),
                Signature::MatrixElemType => {
                    let data = data
                        .cast::<MatrixData>()
                        .as_ref()
                        .ok_or(Error::UnsupportedPreview)?;
                    let coefficients =
                        slice::from_raw_parts(data.coefficients, (inputs * outputs) as usize)
                            .to_vec();
                    let offsets = if data.offset.is_null() {
                        vec![0.0; outputs as usize]
                    } else {
                        slice::from_raw_parts(data.offset, outputs as usize).to_vec()
                    };
                    Some(PreviewStage::Matrix {
                        inputs,
                        outputs,
                        coefficients,
                        offsets,
                    })
                }
                Signature::CurveSetElemType => {
                    let data = data
                        .cast::<CurveData>()
                        .as_ref()
                        .ok_or(Error::UnsupportedPreview)?;
                    if data.count != inputs || outputs != inputs {
                        return Err(Error::UnsupportedPreview);
                    }
                    let curves = slice::from_raw_parts(data.curves, inputs as usize)
                        .iter()
                        .map(|&curve| copy_curve(curve))
                        .collect::<Result<Vec<_>, _>>()?;
                    Some(PreviewStage::Curves(curves))
                }
                Signature::CLutElemType => Some(copy_clut(data, inputs, outputs)?),
                _ => return Err(Error::UnsupportedPreview),
            };
            stages.extend(desc);
            stage = ffi::cmsStageNext(stage);
        }
        Err(Error::UnsupportedPreview)
    }
}

unsafe fn copy_curve(curve: *const ffi::ToneCurve) -> Result<PreviewCurve, Error> {
    if curve.is_null() {
        return Err(Error::UnsupportedPreview);
    }
    unsafe {
        if tone_curve_segment(0, curve).is_null() {
            let entries = (0..=u16::MAX)
                .map(|i| ffi::cmsEvalToneCurve16(curve, i))
                .collect();
            Ok(PreviewCurve::Quantized(entries))
        } else {
            let center = (0..=3 * 131_072)
                .map(|i| ffi::cmsEvalToneCurveFloat(curve, i as f32 * (1.0 / 131_072.0) - 1.0));
            let tails = [1.0, -1.0].into_iter().flat_map(|sign| {
                (0..=31 * 2048).map(move |i| {
                    let v = f32::from_bits(0x3f80_0000 + (i << 12));
                    ffi::cmsEvalToneCurveFloat(curve, sign * v)
                })
            });
            let values = center.chain(tails).collect();
            Ok(PreviewCurve::Sampled(values))
        }
    }
}

unsafe fn copy_clut(data: *const c_void, inputs: u32, outputs: u32) -> Result<PreviewStage, Error> {
    unsafe {
        let data = data
            .cast::<ClutData>()
            .as_ref()
            .ok_or(Error::UnsupportedPreview)?;
        let interpolation = data.params.as_ref().ok_or(Error::UnsupportedPreview)?;
        let count = data.entries as usize;
        if !matches!(inputs, 3 | 4)
            || data.is_float != 0
            || interpolation.flags & 0x0100 != 0
            || interpolation.inputs != inputs
            || interpolation.outputs != outputs
            || count > MAX_TABLE_ENTRIES
            || data.table.is_null()
        {
            return Err(Error::UnsupportedPreview);
        }
        let dimensions = &interpolation.samples[..inputs as usize];
        let product = dimensions.iter().try_fold(outputs as usize, |n, &m| {
            if !(2..=256).contains(&m) {
                return None;
            }
            n.checked_mul(m as usize)
        });
        if product != Some(count) {
            return Err(Error::UnsupportedPreview);
        }
        let values = slice::from_raw_parts(data.table.cast::<u16>(), count).to_vec();
        Ok(PreviewStage::Clut16 {
            dimensions: dimensions.to_vec(),
            outputs,
            values,
        })
    }
}
