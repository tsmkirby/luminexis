//! Darktable 5.6.2 history state. Operation bytes are little-endian and retain the
//! Windows x64 ABI used by the pinned oracle. No image or sidecar writes occur here.

mod defaults;
mod legacy;
mod masks;
mod order;
mod presets;
mod registry;
mod xmp;

use std::collections::{BTreeMap, BTreeSet};

pub use defaults::{
    ChromaticAdaptation, DefaultOverrides, DngGainMap, ImageMetadata, LensMatch, RawBuffer,
    WhiteBalance, resolve_defaults,
};
pub use masks::{BlendParams, MaskSnapshot, StoredForm};
pub use order::{IopOrder, OrderVersion};
pub use presets::{
    FOR_HDR, FOR_LDR, FOR_MATRIX, FOR_NOT_COLOR, FOR_NOT_MONO, FOR_RAW, Preset, PresetSelection,
    select_presets, shipped_presets, shipped_presets_for,
};
pub use registry::{
    BLEND_SIZE, BLEND_VERSION, Module, ModuleDefaults, NumberKind, NumericField, modules,
};
pub use xmp::{ImportedHistory, ImportedRow, read_xmp, write_export_xmp};

pub type Result<T> = std::result::Result<T, HistoryError>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HistoryError {
    UnknownModule(String),
    MissingHistory(String),
    UnknownNumericField { operation: String, field: String },
    IntegerOutOfRange,
    InvalidOrder,
    NoAdditionalInstance(String),
    InvalidMaskReference,
    InvalidBlob,
    InvalidCursor,
    UnsupportedVersion { operation: String, version: i32 },
    InvalidXmp(String),
}

impl std::fmt::Display for HistoryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for HistoryError {}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Instance {
    pub operation: String,
    pub priority: i32,
}

impl Instance {
    pub fn new(operation: impl Into<String>, priority: i32) -> Self {
        Self {
            operation: operation.into(),
            priority,
        }
    }

    pub fn base(operation: impl Into<String>) -> Self {
        Self::new(operation, 0)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Workflow {
    #[default]
    SceneReferred,
    DisplayReferred,
    None,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryRow {
    pub instance: Instance,
    pub iop_order: i32,
    pub version: i32,
    pub enabled: bool,
    pub params: Vec<u8>,
    pub blend: Vec<u8>,
    pub instance_name: String,
    pub hand_edited: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresetDecision {
    pub operation: String,
    pub name: String,
    pub priority: i32,
}

#[derive(Clone, Debug)]
pub struct LoadOptions<'a> {
    pub workflow: Workflow,
    pub order: Option<IopOrder>,
    /// Additional auto-apply presets, in registration order.
    pub presets: &'a [Preset],
    pub include_shipped_presets: bool,
    pub overrides: DefaultOverrides,
    pub auto_module_names: bool,
}

impl Default for LoadOptions<'_> {
    fn default() -> Self {
        Self {
            workflow: Workflow::SceneReferred,
            order: None,
            presets: &[],
            include_shipped_presets: true,
            overrides: DefaultOverrides::new(),
            auto_module_names: true,
        }
    }
}

/// Shared sensor-scale camera RGB. Both sensor planes are packed RGB.
#[derive(Debug)]
pub struct DenoisePair {
    pub key: [u8; 32],
    pub size: [u32; 2],
    pub plain: std::sync::Arc<Vec<f32>>,
    pub network: Vec<f32>,
    /// One Fit size. Both halves are RGBA, keyed by output ROI, scale and filter.
    pub fit: std::sync::Mutex<Option<DenoiseFit>>,
    /// One reusable blend allocation per view, only when the last reader has finished.
    pub blends: [std::sync::Mutex<Option<std::sync::Arc<Vec<f32>>>>; 2],
    pub maximum: [f32; 4],
}

#[derive(Debug)]
pub struct DenoiseFit {
    pub key: [u32; 6],
    pub plain: std::sync::Arc<Vec<f32>>,
    pub network: std::sync::Arc<Vec<f32>>,
}

#[derive(Clone, Debug)]
pub struct AiCamera {
    pub pair: std::sync::Arc<DenoisePair>,
    pub amounts: [u16; 2],
}

/// History rows remain in editing chronology. The pipeline consumes effective
/// module instances in `order()` and may also need enabled no-history modules.
#[derive(Clone, Debug)]
pub struct History {
    pub ai_camera: Option<AiCamera>,
    /// Primary adjustments followed by three output rows in percent.
    pub structure: f32,
    /// The user exposure, applied by Structure to its result.
    pub structure_gain: f32,
    /// The user exposure already in Structure's input, see `structure_exposure`
    /// in lx-app. One of the two is always 1.
    pub structure_input: f32,
    pub calibration: Option<[i16; 15]>,
    pub retouch: lx_gc_retouch::Retouch,
    pub effects: lx_gc_effects::Values,
    /// Transient Develop request. Never persisted or used by export.
    pub geometry_drag: bool,
    /// Transient too: the part of the photo a zoomed drag mixes at full size,
    /// with Clarity reading an estimate beyond it. See `lx_pipe::near_mixer`.
    pub near_mixer: Option<[u32; 4]>,
    pub profiled_noise: Option<[u8; 2]>,
    pub lens_flags: [bool;4], // distortion, fringing, vignetting, manual
    pub look: Option<([u8;32], std::sync::Arc<lx_profiles::PreparedLook>, f32)>,
    pub lens_profile: Option<([u8; 32], std::sync::Arc<lx_profiles::LensProfile>)>,
    pub camera_profile_curve: bool,
    /// Immutable asset for the base channelmixerrgb piece. Never serialized into XMP.
    pub camera_profile: Option<([u8; 32], std::sync::Arc<lx_profiles::CameraProfile>)>,
    rows: Vec<HistoryRow>,
    cursor: usize,
    order: IopOrder,
    image: ImageMetadata,
    workflow: Workflow,
    overrides: DefaultOverrides,
    live_writes: BTreeMap<Instance, Vec<u8>>,
    preset_decisions: Vec<PresetDecision>,
    import_issues: Vec<HistoryError>,
    mask_snapshots: Vec<MaskSnapshot>,
}

impl History {
    pub fn load(image: ImageMetadata, options: LoadOptions<'_>) -> Result<Self> {
        Self::initialize(image, options, None)
    }

    pub fn load_import(
        image: ImageMetadata,
        options: LoadOptions<'_>,
        imported: ImportedHistory,
    ) -> Result<Self> {
        Self::initialize(image, options, Some(imported))
    }

    fn initialize(
        mut image: ImageMetadata,
        options: LoadOptions<'_>,
        imported: Option<ImportedHistory>,
    ) -> Result<Self> {
        let imported_cursor = imported.as_ref().map_or(0, |history| history.history_end);
        let mut auto_apply = true;
        let mut imported_rows = Vec::new();
        let mut mask_snapshots = Vec::new();
        let imported_order = imported.map(|history| {
            auto_apply = !history.auto_presets_applied;
            imported_rows = history.rows;
            mask_snapshots = history.masks_history;
            history.order
        });
        image.temperature_has_cat |= imported_rows
            .iter()
            .any(|row| row.instance.operation == "channelmixerrgb" && row.enabled);
        // The shipped importer records simple builtin orders with a NULL
        // iop_list. On first develop, auto-preset initialization replaces
        // that order with the workflow's current default or an order preset.
        // Custom and multi-instance order lists have serialized entries.
        let explicit_order = options.order.or_else(|| {
            imported_order.filter(|order| {
                !auto_apply
                    || order.version() == OrderVersion::Custom
                    || order.entries().iter().any(|entry| entry.priority != 0)
            })
        });
        let builtins = if auto_apply && options.include_shipped_presets {
            shipped_presets_for(options.workflow)
        } else {
            &[]
        };
        let user_presets = if auto_apply { options.presets } else { &[] };
        let selection = presets::select_from(
            builtins.iter().chain(user_presets),
            &image,
            options.workflow,
        );
        let order_preset = selection.order.filter(|_| explicit_order.is_none());
        let order = if let Some(order) = explicit_order {
            order
        } else if let Some(preset) = order_preset {
            IopOrder::from_preset(&preset.params)?
        } else {
            IopOrder::builtin(match options.workflow {
                Workflow::DisplayReferred => OrderVersion::Legacy,
                _ if image.raw_prepare => OrderVersion::V50Raw,
                _ => OrderVersion::V50Jpeg,
            })?
        };

        let mut history = Self {
            ai_camera: None,
            structure: 0.,
            structure_gain: 1.,
            structure_input: 1.,
            calibration: None,
            retouch: Default::default(),
            effects: Default::default(),
            geometry_drag: false,
            near_mixer: None,
            profiled_noise: None,
            lens_flags: [true,true,true,false], look: None,
            lens_profile: None,
            camera_profile: None,
            camera_profile_curve: false,
            rows: Vec::new(),
            cursor: 0,
            order,
            image,
            workflow: options.workflow,
            overrides: options.overrides,
            live_writes: BTreeMap::new(),
            preset_decisions: Vec::new(),
            import_issues: Vec::new(),
            mask_snapshots: Vec::new(),
        };
        if let Some(preset) = order_preset {
            history.record_preset(preset, 0);
        }
        let mut seed = Vec::new();
        let mut priorities = BTreeMap::new();
        for (preset, priority) in selection.history.into_iter().zip(selection.priorities) {
            let Some(module) = modules().get(preset.operation.as_str()) else {
                continue;
            };
            let count = priorities.entry(preset.operation.as_str()).or_insert(0);
            *count += 1;
            let id = Instance::new(&preset.operation, priority);
            seed.push((id, module, preset));
        }
        for (op, count) in priorities {
            if count > 1
                && !history
                    .order
                    .entries()
                    .iter()
                    .any(|id| id.operation == op && id.priority > 0)
            {
                history.order.merge_presets(op, count)?;
            }
        }
        let present: BTreeSet<_> = imported_rows
            .iter()
            .map(|row| row.instance.operation.as_str())
            .collect();
        let mut mandatory = Vec::new();
        let mut auto_on = Vec::new();
        for id in history.order.entries() {
            let Some(module) = modules().get(id.operation.as_str()) else {
                continue;
            };
            if id.priority != 0
                || !module.records_history()
                || present.contains(id.operation.as_str())
            {
                continue;
            }
            if !module.baseline.enabled
                && !history.overrides.contains_key(id)
                && !matches!(
                    module.operation,
                    "rawprepare" | "demosaic" | "temperature" | "highlights" | "rotatepixels"
                )
            {
                continue;
            }
            let defaults = history.defaults(id)?;
            if defaults.enabled {
                if seed.iter().any(|(preset_id, _, _)| preset_id == id) {
                    continue;
                }
                let destination = if defaults.hide_enable_button {
                    &mut mandatory
                } else {
                    &mut auto_on
                };
                let mut row = history.default_row(id.clone(), defaults, true)?;
                if id.operation == "flip" && row.params == (-1_i32).to_le_bytes() {
                    row.instance_name = "_builtin_auto".into();
                }
                destination.push(row);
            }
        }
        history.rows.extend(mandatory);
        history.rows.extend(auto_on);
        for (order_id, module, preset) in seed {
            let mut id = order_id.clone();
            if !module.allows_multiple_instances() {
                id.priority = 0;
            }
            let Some(iop_order) = history.order.position(&order_id) else {
                continue;
            };
            let name = if preset.hand_edited
                || (options.auto_module_names && !preset.instance_name.is_empty())
            {
                preset.instance_name.clone()
            } else if options.auto_module_names {
                preset.name.clone()
            } else {
                order_id.priority.to_string()
            };
            history.record_preset(preset, order_id.priority);
            history.push_loaded(
                ImportedRow {
                    instance: id,
                    version: preset.version,
                    enabled: preset.enabled,
                    params: preset.params.clone(),
                    blend_version: preset.blend_version,
                    blend: preset.blend.clone(),
                    instance_name: name,
                    hand_edited: preset.hand_edited,
                },
                iop_order,
            )?;
        }
        history.cursor = history.rows.len();
        mask_snapshots.sort_by_key(|snapshot| snapshot.row);
        let mut mask_snapshots = mask_snapshots.into_iter().peekable();
        for (index, input) in imported_rows.into_iter().enumerate() {
            let old_len = history.rows.len();
            if let Some(iop_order) = history.order.position(&input.instance) {
                history.push_loaded(input, iop_order)?;
            } else {
                history
                    .import_issues
                    .push(HistoryError::UnknownModule(input.instance.operation));
            }
            while mask_snapshots
                .peek()
                .is_some_and(|snapshot| snapshot.row == index)
            {
                let mut snapshot = mask_snapshots.next().unwrap();
                if history.rows.len() > old_len {
                    snapshot.row = old_len;
                    history.mask_snapshots.push(snapshot);
                }
            }
            if index < imported_cursor {
                history.cursor += history.rows.len() - old_len;
            }
        }
        Ok(history)
    }

    fn record_preset(&mut self, preset: &Preset, priority: i32) {
        self.preset_decisions.push(PresetDecision {
            operation: preset.operation.clone(),
            name: preset.name.clone(),
            priority,
        });
    }

    fn push_loaded(&mut self, mut input: ImportedRow, iop_order: i32) -> Result<()> {
        let Some(module) = modules().get(input.instance.operation.as_str()) else {
            self.import_issues
                .push(HistoryError::UnknownModule(input.instance.operation));
            return Ok(());
        };
        if !module.records_history() {
            return Ok(());
        }
        if !module.allows_multiple_instances() {
            input.instance.priority = 0;
        }
        let defaults = self.defaults(&input.instance)?;
        let mut enabled = input.enabled || (defaults.enabled && defaults.hide_enable_button);
        let params = match legacy::migrate(module, &input, &defaults, &self.image) {
            Ok(params) => params,
            Err(error) => {
                self.import_issues.push(error);
                return Ok(());
            }
        };
        let params = if module.operation == "flip" && input.version == 1 && !input.enabled {
            enabled = true;
            defaults.params
        } else {
            params
        };
        let blend = if input.blend_version == BLEND_VERSION && input.blend.len() == BLEND_SIZE {
            input.blend
        } else {
            if input.blend.len() > 1 {
                self.import_issues.push(HistoryError::UnsupportedVersion {
                    operation: "blend".into(),
                    version: input.blend_version,
                });
            }
            defaults.blend
        };
        self.rows.push(HistoryRow {
            instance: input.instance,
            iop_order,
            version: module.version,
            enabled,
            params,
            blend,
            instance_name: input.instance_name,
            hand_edited: input.hand_edited,
        });
        Ok(())
    }

    pub fn rows(&self) -> &[HistoryRow] {
        &self.rows
    }
    pub fn cursor(&self) -> usize {
        self.cursor
    }
    pub fn mask_snapshots(&self) -> &[MaskSnapshot] {
        &self.mask_snapshots
    }
    pub fn active_rows(&self) -> &[HistoryRow] {
        &self.rows[..self.cursor]
    }
    /// Latest forms snapshot at the active history cursor.
    pub fn active_forms(&self) -> &[StoredForm] {
        self.mask_snapshots
            .iter()
            .rev()
            .find(|snapshot| snapshot.row < self.cursor && !snapshot.forms.is_empty())
            .map_or(&[], |snapshot| snapshot.forms.as_slice())
    }
    pub fn order(&self) -> &IopOrder {
        &self.order
    }
    pub fn preset_decisions(&self) -> &[PresetDecision] {
        &self.preset_decisions
    }
    pub fn import_issues(&self) -> &[HistoryError] {
        &self.import_issues
    }

    pub fn defaults(&self, id: &Instance) -> Result<ModuleDefaults> {
        resolve_defaults(id, &self.image, self.workflow, &self.overrides)
    }

    /// Whether the active Color Calibration default still needs the native camera service.
    pub fn needs_camera_adaptation(&self) -> bool {
        self.image.matrix_correction
            && !self.image.monochrome
            && self.image.chromatic_adaptation.is_none()
            && self.image.standard_camera_matrix.is_none()
            && self.image.embedded_camera_matrix.is_none()
            && !self
                .overrides
                .contains_key(&Instance::base("channelmixerrgb"))
    }

    pub fn set_cursor(&mut self, cursor: usize) -> Result<()> {
        if cursor > self.rows.len() {
            return Err(HistoryError::InvalidCursor);
        }
        self.cursor = cursor;
        self.live_writes.clear();
        Ok(())
    }

    pub fn uses_profile_curve(&self) -> bool {
        self.camera_profile_curve && self.camera_profile.is_some()
    }

    /// The look's hue and saturation table with its strength, when the camera
    /// stage runs. It belongs there, before the tone curve.
    pub fn scene_look(&self) -> Option<(&[u8; 32], &std::sync::Arc<lx_profiles::PreparedLook>, f32)> {
        let (digest, look, amount) = self.look.as_ref()?;
        (look.table().is_some()
            && self.effective(&Instance::base("channelmixerrgb")).is_ok_and(|state| state.enabled))
            .then_some((digest, look, *amount))
    }

    /// What remains of the look for the finished picture. The flag says that
    /// the table is part of it, for photos without a camera stage.
    pub fn finishing_look(&self) -> Option<(&[u8; 32], &std::sync::Arc<lx_profiles::PreparedLook>, f32, bool)> {
        let (digest, look, amount) = self.look.as_ref()?;
        let table = look.table().is_some() && self.scene_look().is_none();
        (table || look.finishes()).then_some((digest, look, *amount, table))
    }

    /// Use one common tone slot. Editing and undo still see the original rows.
    pub fn render_effective(&self, id: &Instance) -> Result<ModuleDefaults> {
        if self.uses_profile_curve() && matches!(id.operation.as_str(),
            "sigmoid" | "agx" | "filmicrgb" | "basecurve") {
            let mut state = self.defaults(id)?;
            state.enabled = id.operation == "sigmoid" && id.priority == 0;
            return Ok(state);
        }
        self.effective(id)
    }

    pub fn effective(&self, id: &Instance) -> Result<ModuleDefaults> {
        let mut state = self.defaults(id)?;
        if let Some(row) = self
            .active_rows()
            .iter()
            .rev()
            .find(|row| &row.instance == id)
        {
            state.enabled = row.enabled;
            state.params.clone_from(&row.params);
            state.blend.clone_from(&row.blend);
        } else if id.priority != 0 {
            // Instances only exist at cursors that contain their creation row.
            state.enabled = false;
        }
        if let Some(params) = self.live_writes.get(id) {
            state.params.clone_from(params);
        }
        if let Some([y, uv]) = self.profiled_noise
            && id.priority == 0 && id.operation == "denoiseprofile" && self.image.raw
        {
            let mut params = defaults::noise_defaults(&self.image);
            params.y[4].fill(f32::from(y) / 100.);
            params.y[5].fill(f32::from(uv) / 100.);
            state.params.copy_from_slice(&params.to_history());
            state.enabled = true;
        }
        if self.lens_profile.is_some() && self.lens_flags[..3].contains(&true) && id.operation == "lens" && id.priority == 0 {
            state.enabled = true;
        }
        Ok(state)
    }

    /// Resolve the blend record and its module-specific default colorspace.
    pub fn blend_params(&self, id: &Instance) -> Result<BlendParams> {
        let mut params = BlendParams::from_bytes(&self.effective(id)?.blend)?;
        if params.space == 0 && params.mask_mode & BlendParams::UNIFORM != 0 {
            params.space = BlendParams::from_bytes(&self.defaults(id)?.blend)?.space;
        }
        Ok(params)
    }

    /// Bridge-compatible add. Existing active history for this operation is a no-op.
    pub fn add_module(&mut self, operation: &str) -> Result<()> {
        if self
            .active_rows()
            .iter()
            .any(|row| row.instance.operation == operation)
        {
            return Ok(());
        }
        let id = Instance::base(operation);
        let defaults = self.defaults(&id)?;
        let row = self.default_row(id, defaults, true)?;
        self.append(row);
        Ok(())
    }

    /// Add a named instance and insert its stage before the highest-priority existing instance.
    pub fn add_instance(&mut self, operation: &str, name: String) -> Result<Instance> {
        let module = modules()
            .get(operation)
            .ok_or_else(|| HistoryError::UnknownModule(operation.into()))?;
        if !module.allows_multiple_instances() {
            return Err(HistoryError::NoAdditionalInstance(operation.into()));
        }
        let id = self.next_instance(operation)?;
        let defaults = self.defaults(&id)?;
        self.order.insert_instance(id.clone())?;
        self.append_instance(id.clone(), defaults, name)?;
        Ok(id)
    }

    fn next_instance(&self, operation: &str) -> Result<Instance> {
        let priority = self
            .order
            .entries()
            .iter()
            .filter(|id| id.operation == operation)
            .map(|id| id.priority)
            .max()
            .unwrap_or(0)
            .checked_add(1)
            .ok_or(HistoryError::InvalidOrder)?;
        Ok(Instance::new(operation, priority))
    }

    fn append_instance(
        &mut self,
        id: Instance,
        defaults: ModuleDefaults,
        name: String,
    ) -> Result<()> {
        for row in &mut self.rows {
            if let Some(position) = self.order.position(&row.instance) {
                row.iop_order = position;
            }
        }
        let mut row = self.default_row(id, defaults, true)?;
        row.hand_edited = !name.is_empty();
        row.instance_name = name;
        self.append(row);
        Ok(())
    }

    /// Add an enabled instance immediately after the base, as in darktable's interactive
    /// duplicate command. Forms replace matching IDs in the current snapshot. Parameter
    /// bytes, when supplied, use the current version for the named operation.
    pub fn add_masked_instance(
        &mut self,
        operation: &str,
        name: String,
        params: Option<&[u8]>,
        blend: &BlendParams,
        forms: &[StoredForm],
    ) -> Result<Instance> {
        let module = modules()
            .get(operation)
            .ok_or_else(|| HistoryError::UnknownModule(operation.into()))?;
        if !module.allows_multiple_instances() || module.flags & (1 << 1) == 0 {
            return Err(HistoryError::NoAdditionalInstance(operation.into()));
        }
        let id = self.next_instance(operation)?;
        let mut defaults = self.defaults(&id)?;
        if let Some(params) = params {
            if params.len() != module.params_size() {
                return Err(HistoryError::InvalidBlob);
            }
            defaults.params = params.to_vec();
        }
        let drawn = blend.mask_mode & BlendParams::DRAWN != 0;
        let raster = blend.mask_mode & BlendParams::RASTER != 0;
        let mut snapshot = self.active_forms().to_vec();
        for form in forms {
            if form.id <= 0 {
                return Err(HistoryError::InvalidMaskReference);
            }
            if let Some(existing) = snapshot.iter_mut().find(|existing| existing.id == form.id) {
                existing.clone_from(form);
            } else {
                snapshot.push(form.clone());
            }
        }
        if blend.mask_mode & BlendParams::UNIFORM == 0
            || (drawn
                && (module.flags & (1 << 10) != 0
                    || blend.form_id <= 0
                    || !snapshot.iter().any(|form| form.id == blend.form_id)))
            || raster != blend.raster_source.is_some()
        {
            return Err(HistoryError::InvalidMaskReference);
        }
        if let Some(source) = &blend.raster_source {
            let base = self.order.position(&Instance::base(operation));
            let position = self
                .order
                .position(source)
                .ok_or(HistoryError::InvalidMaskReference)?;
            if !base.is_some_and(|base| position <= base)
                || !self.effective(source)?.enabled
                || self.blend_params(source)?.mask_mode & BlendParams::UNIFORM == 0
            {
                return Err(HistoryError::InvalidMaskReference);
            }
        }
        defaults.blend = blend.to_bytes()?;
        self.order.insert_after_base(id.clone())?;
        self.append_instance(id.clone(), defaults, name)?;
        if !forms.is_empty() {
            self.mask_snapshots.push(MaskSnapshot {
                row: self.cursor - 1,
                forms: snapshot,
            });
        }
        Ok(id)
    }

    fn default_row(
        &self,
        instance: Instance,
        defaults: ModuleDefaults,
        enabled: bool,
    ) -> Result<HistoryRow> {
        let version = modules()[instance.operation.as_str()].version;
        let iop_order = self
            .order
            .position(&instance)
            .ok_or(HistoryError::InvalidOrder)?;
        Ok(HistoryRow {
            instance,
            iop_order,
            version,
            enabled,
            params: defaults.params,
            blend: defaults.blend,
            instance_name: String::new(),
            hand_edited: false,
        })
    }

    fn append(&mut self, row: HistoryRow) {
        self.rows.truncate(self.cursor);
        self.mask_snapshots
            .retain(|snapshot| snapshot.row < self.cursor);
        self.live_writes.remove(&row.instance);
        self.rows.push(row);
        self.cursor = self.rows.len();
    }

    /// Toggle all active rows for the operation, including other instances.
    pub fn set_enabled(&mut self, operation: &str, enabled: bool) -> Result<()> {
        let mut found = false;
        for row in &mut self.rows[..self.cursor] {
            if row.instance.operation == operation {
                row.enabled = enabled;
                found = true;
            }
        }
        if found {
            Ok(())
        } else {
            Err(HistoryError::MissingHistory(operation.into()))
        }
    }

    fn active_index(&self, operation: &str) -> Result<usize> {
        let matching = self
            .active_rows()
            .iter()
            .enumerate()
            .rev()
            .filter(|(_, row)| row.instance.operation == operation);
        matching
            .clone()
            .find(|(_, row)| row.enabled)
            .or_else(|| matching.into_iter().next())
            .map(|(index, _)| index)
            .ok_or_else(|| HistoryError::MissingHistory(operation.into()))
    }

    fn field(operation: &str, field: &str) -> Result<NumericField> {
        modules()[operation]
            .numeric_field(field)
            .ok_or_else(|| HistoryError::UnknownNumericField {
                operation: operation.into(),
                field: field.into(),
            })
    }

    pub fn get_param(&self, operation: &str, field: &str) -> Result<f64> {
        let row = &self.rows[self.active_index(operation)?];
        Ok(Self::field(operation, field)?.read(&row.params))
    }

    pub fn set_param(&mut self, operation: &str, field: &str, value: f64) -> Result<()> {
        let index = self.active_index(operation)?;
        let field = Self::field(operation, field)?;
        let id = self.rows[index].instance.clone();
        let mut live = self.effective(&id)?.params;
        field.write(&mut live, value)?;
        field.write(&mut self.rows[index].params, value)?;
        self.live_writes.insert(id, live);
        Ok(())
    }

    /// Append a parameter edit to the selected instance, preserving its blend and name.
    pub fn set_instance_param(
        &mut self,
        instance: &Instance,
        field: &str,
        value: f64,
    ) -> Result<()> {
        let mut row = self
            .active_rows()
            .iter()
            .rev()
            .find(|row| row.instance == *instance)
            .cloned()
            .ok_or_else(|| HistoryError::MissingHistory(instance.operation.clone()))?;
        row.params = self.effective(instance)?.params;
        Self::field(&instance.operation, field)?.write(&mut row.params, value)?;
        self.append(row);
        Ok(())
    }
}
