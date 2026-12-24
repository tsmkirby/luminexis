//! Which stages a frame must re-run.
//!
//! A parameter edit dirties that stage and every stage after it. The working
//! image is not a stage: replacing it dirties the whole graph, and leaving it
//! alone keeps the upload.

/// Darktable scene-referred order. Variants are declared in pipe order, which
/// is the `Ord`.
///
/// `iop_v50` is the float in darktable 5.6.2 `v50_order` (`common/iop_order.c`).
/// `fixture_iop` is `module->iop_order` as the oracle recorded it (that float
/// times 100, on this runtime's order list). colorbalancergb and rgbcurve have
/// no fixture integer; v50 places them between colorequal and basecurve, and
/// the enum does too. Grade is the native display-referred stage with a
/// synthetic order before colorout. Display is the encode after the pixelpipe.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Stage {
    RawPrepare,
    Temperature,
    Highlights,
    Demosaic,
    DenoiseProfile,
    RotatePixels,
    Lens,
    Flip,
    Exposure,
    /// Tone equalizer, v50 24.0. No runtime fixture integer was recorded; 2400
    /// would sit before exposure's 2500 and fail the monotonic fixture check.
    ToneEqual,
    Crop,
    ColorIn,
    /// channelmixerrgb, fixture 3400, immediately after colorin.
    ChannelMixerRgb,
    Sharpen,
    ColorEqual,
    ColorBalanceRgb,
    RgbCurve,
    BaseCurve,
    Sigmoid,
    Agx,
    Filmic,
    ShadowsHighlights,
    LocalContrast,
    Grade,
    Finalscale,
    ColorOut,
    Gamma,
    Display,
}

impl Stage {
    pub const ALL: [Stage; 17] = [
        Stage::RawPrepare,
        Stage::Temperature,
        Stage::Highlights,
        Stage::Exposure,
        Stage::ToneEqual,
        Stage::ColorIn,
        Stage::ChannelMixerRgb,
        Stage::Sharpen,
        Stage::ColorEqual,
        Stage::ColorBalanceRgb,
        Stage::RgbCurve,
        Stage::BaseCurve,
        Stage::Sigmoid,
        Stage::Agx,
        Stage::Filmic,
        Stage::Grade,
        Stage::Display,
    ];

    /// Default native RAW graph order. Profiled denoise is inserted when enabled.
    /// ALL remains the compatible pre-exposure RGBA suffix.
    pub const NATIVE_ALL: [Stage; 26] = [
        Stage::RawPrepare, Stage::Temperature, Stage::Highlights, Stage::Demosaic, Stage::Lens,
        Stage::Flip, Stage::Exposure, Stage::ToneEqual, Stage::Crop, Stage::ColorIn,
        Stage::ChannelMixerRgb, Stage::Sharpen, Stage::ColorEqual, Stage::ColorBalanceRgb,
        Stage::RgbCurve, Stage::BaseCurve, Stage::Sigmoid, Stage::Agx, Stage::Filmic,
        Stage::ShadowsHighlights, Stage::LocalContrast, Stage::Grade, Stage::Finalscale, Stage::ColorOut, Stage::Gamma, Stage::Display,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Stage::RawPrepare => "rawprepare",
            Stage::Temperature => "temperature",
            Stage::Highlights => "highlights",
            Stage::Demosaic => "demosaic",
            Stage::DenoiseProfile => "denoiseprofile",
            Stage::RotatePixels => "rotatepixels",
            Stage::Lens => "lens",
            Stage::Flip => "flip",
            Stage::Exposure => "exposure",
            Stage::ToneEqual => "toneequal",
            Stage::Crop => "crop",
            Stage::ColorIn => "colorin",
            Stage::ChannelMixerRgb => "channelmixerrgb",
            Stage::Sharpen => "sharpen",
            Stage::ColorEqual => "colorequal",
            Stage::ColorBalanceRgb => "colorbalancergb",
            Stage::RgbCurve => "rgbcurve",
            Stage::BaseCurve => "basecurve",
            Stage::Sigmoid => "sigmoid",
            Stage::Agx => "agx",
            Stage::Filmic => "filmicrgb",
            Stage::ShadowsHighlights => "shadhi",
            Stage::LocalContrast => "bilat",
            Stage::Grade => "lx-grade",
            Stage::Finalscale => "finalscale",
            Stage::ColorOut => "colorout",
            Stage::Gamma => "gamma",
            Stage::Display => "display",
        }
    }

    /// `v50_order` float. Display is past colorout's 70, so it stays last.
    pub fn iop_v50(self) -> f32 {
        match self {
            Stage::RawPrepare => 1.0,
            Stage::Temperature => 3.0,
            Stage::Highlights => 4.0,
            Stage::Demosaic => 8.0,
            Stage::DenoiseProfile => 9.0,
            Stage::RotatePixels => 11.0,
            Stage::Lens => 13.0,
            Stage::Flip => 15.0,
            Stage::Exposure => 21.0,
            Stage::ToneEqual => 24.0,
            Stage::Crop => 25.0,
            Stage::ColorIn => 28.0,
            Stage::ChannelMixerRgb => 28.5,
            Stage::Sharpen => 35.0,
            Stage::ColorEqual => 41.2,
            Stage::ColorBalanceRgb => 41.5,
            Stage::RgbCurve => 42.0,
            Stage::BaseCurve => 44.0,
            Stage::Sigmoid => 45.3,
            Stage::Agx => 45.5,
            Stage::Filmic => 46.0,
            Stage::ShadowsHighlights => 50.0,
            Stage::LocalContrast => 54.0,
            Stage::Grade => 68.0,
            Stage::Finalscale => 69.0,
            Stage::ColorOut => 70.0,
            Stage::Gamma => 79.0,
            Stage::Display => 80.0,
        }
    }

    /// Oracle `module_iop_order` where a fixture recorded one.
    /// Highlights is 500 on this runtime, not `4.0 * 100`.
    pub fn fixture_iop(self) -> Option<i32> {
        match self {
            Stage::RawPrepare => Some(100),
            Stage::Temperature => Some(300),
            Stage::Highlights => Some(500),
            Stage::Demosaic => Some(900),
            Stage::Flip => Some(1800),
            Stage::Exposure => Some(2500),
            Stage::ColorIn => Some(3300),
            Stage::ChannelMixerRgb => Some(3400),
            Stage::Sharpen => Some(4600),
            Stage::ColorEqual => Some(5300),
            Stage::BaseCurve => Some(5700),
            Stage::Sigmoid => Some(5900),
            Stage::Agx => Some(6000),
            Stage::Filmic => Some(6100),
            Stage::DenoiseProfile | Stage::RotatePixels | Stage::Lens | Stage::ToneEqual | Stage::Crop | Stage::ColorBalanceRgb | Stage::RgbCurve | Stage::ShadowsHighlights | Stage::LocalContrast | Stage::Grade | Stage::Finalscale | Stage::ColorOut | Stage::Gamma | Stage::Display => None,
        }
    }

    pub fn index(self) -> usize {
        self as usize
    }
}

#[derive(Clone, Debug)]
pub struct Plan {
    /// One key per stage except display, which has no parameters.
    keys: [Option<u64>; Stage::Display as usize],
    dirty: Option<Stage>,
}

impl Plan {
    pub fn new() -> Self {
        Self { keys: [None; Stage::Display as usize], dirty: None }
    }

    /// The cached working image was replaced. Every stage re-runs; the
    /// parameter keys stay, because the edit did not change.
    pub fn source_replaced(&mut self) {
        self.mark(Stage::RawPrepare);
    }

    /// Record a stage's uniform key. A repeat of the same bits does not dirty
    /// the graph. Display is not keyed.
    pub fn set_key(&mut self, stage: Stage, key: u64) {
        if stage == Stage::Display {
            return;
        }
        let slot = &mut self.keys[stage.index()];
        if *slot == Some(key) {
            return;
        }
        *slot = Some(key);
        self.mark(stage);
    }

    /// Record the exposure uniform key. A repeat of the same bits does not
    /// dirty the graph.
    pub fn set_exposure(&mut self, key: u64) {
        self.set_key(Stage::Exposure, key);
    }

    pub fn set_sigmoid(&mut self, key: u64) {
        self.set_key(Stage::Sigmoid, key);
    }

    /// Earliest dirty stage, if any. Does not clear the dirty flag.
    pub fn dirty_from(&self) -> Option<Stage> {
        self.dirty
    }

    /// Stages to dispatch, in pipe order, and clears the dirty flag.
    /// Empty when nothing since the last take has changed.
    pub fn take(&mut self) -> Vec<Stage> {
        let Some(from) = self.dirty.take() else {
            return Vec::new();
        };
        Stage::ALL.into_iter().filter(|stage| *stage >= from).collect()
    }

    /// Dirty `stage` even when its uniform key is unchanged. Used when a
    /// pass-through stage is switched on and must run once with the key it
    /// already had.
    pub fn touch(&mut self, stage: Stage) {
        self.mark(stage);
    }

    fn mark(&mut self, stage: Stage) {
        self.dirty = Some(match self.dirty {
            Some(earlier) if earlier < stage => earlier,
            _ => stage,
        });
    }
}

impl Default for Plan {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pipe_order_matches_darktable_iop_order() {
        let all = Stage::ALL;
        for pair in all.windows(2) {
            assert!(pair[0] < pair[1], "{:?} before {:?}", pair[0], pair[1]);
            assert!(
                pair[0].iop_v50() < pair[1].iop_v50(),
                "{:?} v50 {} then {:?} {}",
                pair[0],
                pair[0].iop_v50(),
                pair[1],
                pair[1].iop_v50()
            );
        }
        // Fixture integers, in the order the modules sit in the enum.
        let fixtures: Vec<(Stage, i32)> =
            all.into_iter().filter_map(|stage| stage.fixture_iop().map(|n| (stage, n))).collect();
        for pair in fixtures.windows(2) {
            assert!(
                pair[0].1 < pair[1].1,
                "{:?} fixture {} then {:?} {}",
                pair[0].0,
                pair[0].1,
                pair[1].0,
                pair[1].1
            );
        }
        // colorbalancergb (41.5) and rgbcurve (42.0) have no fixture integer.
        // v50 and the enum both put them after colorequal (5300 / 41.2) and
        // before basecurve (5700 / 44.0).
        assert!(Stage::ColorEqual < Stage::ColorBalanceRgb);
        assert!(Stage::ColorBalanceRgb < Stage::RgbCurve);
        assert!(Stage::RgbCurve < Stage::BaseCurve);
        assert_eq!(Stage::ColorEqual.fixture_iop(), Some(5300));
        assert_eq!(Stage::BaseCurve.fixture_iop(), Some(5700));
        assert!(Stage::Display > Stage::Agx);
        assert!(Stage::Filmic < Stage::Grade);
        assert!(Stage::Grade < Stage::Display);
        assert!(Stage::Exposure < Stage::ToneEqual);
        assert!(Stage::ToneEqual < Stage::ColorIn);
        assert!(Stage::ColorIn < Stage::ChannelMixerRgb);
        assert!(Stage::ChannelMixerRgb < Stage::Sharpen);
        assert_eq!(Stage::ToneEqual.iop_v50(), 24.0);
        assert_eq!(Stage::ToneEqual.fixture_iop(), None);
        assert_eq!(Stage::ChannelMixerRgb.iop_v50(), 28.5);
        assert_eq!(Stage::ChannelMixerRgb.fixture_iop(), Some(3400));
    }

    #[test]
    fn native_order_matches_the_raw_census() {
        assert!(Stage::NATIVE_ALL.windows(2).all(|pair| pair[0] < pair[1] && pair[0].iop_v50() < pair[1].iop_v50()));
        assert!(Stage::Highlights < Stage::Demosaic && Stage::Demosaic < Stage::Flip);
        assert!(Stage::Flip < Stage::Exposure && Stage::ToneEqual < Stage::Crop && Stage::Crop < Stage::ColorIn);
        assert!(Stage::Grade < Stage::Finalscale && Stage::Finalscale < Stage::ColorOut && Stage::ColorOut < Stage::Gamma);
    }

    #[test]
    fn slider_reruns_from_the_edited_stage() {
        let mut plan = Plan::new();
        plan.set_exposure(1);
        plan.set_sigmoid(2);
        plan.source_replaced();
        assert_eq!(plan.take(), Stage::ALL);
        assert!(plan.take().is_empty(), "a second take with no edit dispatches nothing");

        plan.set_exposure(1);
        assert!(plan.take().is_empty(), "the same exposure bits are not a change");

        plan.set_sigmoid(3);
        assert_eq!(plan.take(), vec![Stage::Sigmoid, Stage::Agx, Stage::Filmic, Stage::Grade, Stage::Display]);

        plan.set_exposure(4);
        assert_eq!(plan.take(), from(Stage::Exposure));
    }

    #[test]
    fn an_earlier_dirty_stage_is_kept_when_a_later_one_is_edited() {
        let mut plan = Plan::new();
        plan.set_exposure(1);
        plan.set_sigmoid(2);
        assert_eq!(plan.take(), from(Stage::Exposure));
    }

    fn from(stage: Stage) -> Vec<Stage> {
        Stage::ALL.into_iter().filter(|item| *item >= stage).collect()
    }
}
