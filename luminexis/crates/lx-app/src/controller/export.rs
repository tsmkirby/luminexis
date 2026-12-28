use super::Controller;
use crate::{
    ExportRow, ExportState, MainWindow,
    export::{
        self, Format, Intent, JpegSubsampling, Medium, Metadata, MetadataMode, OutputProfile,
        Preferences, Settings, Size, Strength, TiffCompression, TiffDepth, built_in_presets,
        queue::{Batch, PhotoJob, Queue, Source, Status},
    },
};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
};

const JPEG_SUBSAMPLING: [JpegSubsampling; 5] = [
    JpegSubsampling::Auto,
    JpegSubsampling::S444,
    JpegSubsampling::S440,
    JpegSubsampling::S422,
    JpegSubsampling::S420,
];

pub(super) struct ExportController {
    pub develop: Option<PathBuf>,
    scope: i32,
    path: PathBuf,
    preferences: Preferences,
    storage_error: Option<String>,
    queue: Queue,
    rows: Rc<VecModel<ExportRow>>,
    active: HashMap<i32, Arc<AtomicBool>>,
    dimensions: HashMap<PathBuf, (u32, u32)>,
}

impl ExportController {
    pub fn new(path: PathBuf, render: mpsc::Sender<crate::worker::Req>) -> Self {
        let (preferences, storage_error) = match Preferences::load(&path) {
            Ok(preferences) => (preferences, None),
            Err(error) => (
                Preferences::default(),
                Some(format!("Export settings: {error}")),
            ),
        };
        Self {
            develop: None,
            scope: 0,
            path,
            preferences,
            storage_error,
            queue: Queue::new(render),
            rows: Rc::new(VecModel::default()),
            active: HashMap::new(),
            dimensions: HashMap::new(),
        }
    }

    fn display_presets(&self, view: &ExportState<'_>) {
        let names = std::iter::once(SharedString::from("Custom settings"))
            .chain(
                built_in_presets()
                    .into_iter()
                    .map(|(name, _)| SharedString::from(name)),
            )
            .chain(
                self.preferences
                    .presets
                    .keys()
                    .map(|name| SharedString::from(name.as_str())),
            )
            .collect::<Vec<_>>();
        view.set_presets(ModelRc::new(VecModel::from(names)));
    }

    fn save(&self, preferences: &Preferences) -> export::Result<()> {
        if let Some(error) = &self.storage_error {
            return Err(error.clone().into());
        }
        preferences.save(&self.path)
    }
}

impl Controller {
    pub(super) fn wire_export(self: &Rc<Self>, ui: &MainWindow) {
        let view = ui.global::<ExportState>();
        let export = self.export.borrow();
        view.set_rows(ModelRc::from(export.rows.clone()));
        display_settings(
            &view,
            &export.preferences.previous.clone().unwrap_or_default(),
        );
        view.set_creator(export.preferences.creator.as_str().into());
        view.set_copyright(export.preferences.copyright.as_str().into());
        view.set_contact(export.preferences.contact.as_str().into());
        export.display_presets(&view);
        drop(export);
        let c = self.clone();
        view.on_open(move |scope| {
            if let Some(ui) = c.ui.upgrade() {
                c.export.borrow_mut().scope = scope;
                c.close_profile_picker(true);
                ui.set_export_mode(true);
                c.refresh_export(&ui);
                ui.invoke_focus_keys();
            }
        });
        let c = self.clone();
        view.on_quick_export(move |scope| {
            if let Some(ui) = c.ui.upgrade() {
                let view = ui.global::<ExportState>();
                c.export.borrow_mut().scope = scope;
                match c.enqueue_export(&view, true) {
                    Ok(()) => ui.set_message("Added to export queue".into()),
                    Err(error) => {
                        c.close_profile_picker(true);
                        ui.set_export_mode(true);
                        c.refresh_export(&ui);
                        view.set_message(error.to_string().into());
                    }
                }
            }
        });
        let c = self.clone();
        view.on_close(move |workspace| {
            if let Some(ui) = c.ui.upgrade() {
                ui.set_export_mode(false);
                if workspace == 2 {
                    if !ui.get_color_mode() {
                        ui.global::<crate::ColorState>().invoke_open();
                    }
                    ui.invoke_focus_keys();
                    return;
                }
                ui.set_color_mode(false);
                if ui.get_library_mode() != (workspace == 0) {
                    c.toggle_library();
                }
                ui.invoke_focus_keys();
            }
        });
        let c = self.clone();
        view.on_refresh(move || {
            if let Some(ui) = c.ui.upgrade() {
                c.refresh_export(&ui);
            }
        });
        let c = self.clone();
        view.on_enqueue(move |previous| {
            if let Some(ui) = c.ui.upgrade() {
                let view = ui.global::<ExportState>();
                match c.enqueue_export(&view, previous) {
                    Ok(()) => view.set_message("".into()),
                    Err(error) => view.set_message(error.to_string().into()),
                }
            }
        });
        let c = self.clone();
        view.on_cancel(move |id| {
            let export = c.export.borrow();
            for (&key, cancelled) in &export.active {
                if id == -1 || id == key {
                    cancelled.store(true, Ordering::Relaxed);
                }
            }
        });
        let c = self.clone();
        view.on_preset(move |index| {
            let Some(ui) = c.ui.upgrade() else {
                return;
            };
            let view = ui.global::<ExportState>();
            let Some(index) = usize::try_from(index)
                .ok()
                .and_then(|index| index.checked_sub(1))
            else {
                return;
            };
            let presets = built_in_presets();
            let export = c.export.borrow();
            let settings = presets
                .get(index)
                .map(|(_, settings)| settings)
                .or_else(|| {
                    index
                        .checked_sub(presets.len())
                        .and_then(|i| export.preferences.presets.values().nth(i))
                });
            if let Some(settings) = settings {
                display_settings(&view, settings);
            }
            drop(export);
            c.refresh_export(&ui);
        });
        let c = self.clone();
        view.on_save_preset(move || {
            let Some(ui) = c.ui.upgrade() else {
                return;
            };
            let view = ui.global::<ExportState>();
            let result = (|| -> export::Result<()> {
                let name = view.get_preset_name();
                let name = name.trim();
                if name.is_empty()
                    || built_in_presets()
                        .iter()
                        .any(|(builtin, _)| name.eq_ignore_ascii_case(builtin))
                {
                    return Err("Choose a distinct name for the user preset".into());
                }
                let mut export = c.export.borrow_mut();
                let mut preferences = export.preferences.clone();
                preferences
                    .presets
                    .insert(name.to_owned(), read_settings(&view)?);
                update_identity(&mut preferences, &view);
                export.save(&preferences)?;
                export.preferences = preferences;
                export.display_presets(&view);
                Ok(())
            })();
            view.set_message(match result {
                Ok(()) => "Preset saved".into(),
                Err(error) => error.to_string().into(),
            });
        });
    }

    pub(super) fn export_photos(&self, scope: i32, limit: usize) -> Vec<(Source, PathBuf, Metadata)> {
        if scope == 0 {
            return self
                .export
                .borrow()
                .develop
                .as_ref()
                .filter(|_| self.is_loaded())
                .map(|path| {
                    (
                        Source::Develop(path.clone(), Box::new(self.state())),
                        path.clone(),
                        Metadata::default(),
                    )
                })
                .into_iter()
                .collect();
        }
        let library = self.library.borrow();
        let Some(library) = library.as_ref() else {
            return Vec::new();
        };
        let model = &library.model;
        model
            .order
            .iter()
            .copied()
            .filter(|id| scope == 2 || model.selection.contains(*id))
            .filter_map(|id| {
                let photo = model.photos.get(&id)?;
                Some((
                    Source::Library(id),
                    photo.file.path.clone(),
                    Metadata {
                        photo: photo.file.metadata.clone(),
                        rating: Some(photo.decision.rating as i8),
                        ..Metadata::default()
                    },
                ))
            })
            .take(limit)
            .collect()
    }

    fn refresh_export(&self, ui: &MainWindow) {
        let view = ui.global::<ExportState>();
        let scope = self.export.borrow().scope;
        view.set_library_source(scope != 0);
        let photos = self.export_photos(scope, 1);
        let count = if scope == 0 {
            photos.len()
        } else {
            self.library.borrow().as_ref().map_or(0, |library| {
                if scope == 2 {
                    library.model.order.len()
                } else {
                    library.model.selection.ids().len()
                }
            })
        };
        view.set_has_source(count > 0);
        view.set_source_label(
            format!(
                "{} · {} photo{}",
                ["Develop", "Library selection", "Current Library filter"]
                    [scope.clamp(0, 2) as usize],
                count,
                if count == 1 { "" } else { "s" }
            )
            .into(),
        );
        let profile = [
            "sRGB",
            "Display P3",
            "Adobe RGB",
            "Linear Rec.2020",
            "Linear ProPhoto RGB",
            "Custom ICC",
        ][view.get_profile().clamp(0, 5) as usize];
        let format = [
            "JPEG",
            "TIFF 8-bit",
            "TIFF 16-bit",
            "TIFF 32-bit float",
            "PNG 8-bit",
            "PNG 16-bit",
        ][view.get_format().clamp(0, 5) as usize];
        let mut detail = format!("{format} · {profile}");
        view.set_example("".into());
        if let Ok(settings) = read_settings(&view) {
            if let Some((_, path, metadata)) = photos.first() {
                if let Ok(name) = export::expand_name(&settings.filename, path, metadata, 1) {
                    let name = format!("{name}.{}", settings.format.extension());
                    let exemplar = export::expand_name(&settings.subfolder, path, metadata, 1)
                        .ok()
                        .map(|folder| format!("{folder}/{name}"))
                        .unwrap_or(name);
                    view.set_example(exemplar.into());
                }
                let (width, height) = self
                    .export
                    .borrow()
                    .dimensions
                    .get(path)
                    .copied()
                    .unwrap_or_else(|| {
                        let (width, height) = (metadata.photo.width, metadata.photo.height);
                        if matches!(metadata.photo.orientation, 5..=8) {
                            (height, width)
                        } else {
                            (width, height)
                        }
                    });
                if let Ok((width, height, _)) =
                    settings
                        .size
                        .dimensions(width, height, settings.dont_enlarge)
                {
                    let bytes_per_pixel = match settings.format {
                        Format::Jpeg { quality, .. } => 0.1 + f64::from(quality).powi(2) * 0.00008,
                        Format::Tiff {
                            depth: TiffDepth::Float,
                            ..
                        } => 12.0,
                        Format::Tiff {
                            depth: TiffDepth::Sixteen,
                            ..
                        }
                        | Format::Png { sixteen_bit: true } => 6.0,
                        _ => 3.0,
                    };
                    let mb = f64::from(width) * f64::from(height) * bytes_per_pixel / 1_000_000.0;
                    detail.push_str(&format!("\n{width} × {height} px · ~{mb:.1} MB per photo"));
                } else if settings.size == Size::Original {
                    detail.push_str("\nOriginal dimensions");
                }
            }
        }
        view.set_summary(detail.into());
    }

    fn enqueue_export(&self, view: &ExportState<'_>, previous: bool) -> export::Result<()> {
        if self.auto_wb_pending() {
            return Err("Wait for Auto white balance to finish".into());
        }
        let scope = self.export.borrow().scope;
        let photos = self.export_photos(scope, usize::MAX);
        if photos.is_empty() {
            return Err("Select photos to export".into());
        }
        let mut export = self.export.borrow_mut();
        let settings = if previous {
            export
                .preferences
                .previous
                .clone()
                .ok_or("No previous export settings")?
        } else {
            read_settings(view)?
        };
        let mut preferences = export.preferences.clone();
        update_identity(&mut preferences, view);
        preferences.previous = Some(settings.clone());
        let fence = self.edit_storage.borrow().fence()?;
        export.save(&preferences)?;
        export.preferences = preferences.clone();
        let mut jobs = Vec::with_capacity(photos.len());
        for (source, path, _) in photos {
            let id = i32::try_from(export.rows.row_count())?;
            let cancelled = Arc::new(AtomicBool::new(false));
            export.active.insert(id, cancelled.clone());
            export.rows.push(ExportRow {
                id,
                name: filename(&path).into(),
                status: "Queued".into(),
                progress: 0.0,
                active: true,
            });
            jobs.push(PhotoJob {
                id,
                source,
                cancelled,
            });
        }
        let store = if scope == 0 {
            self.library_store.borrow().clone()
        } else {
            self.library
                .borrow()
                .as_ref()
                .map(|library| library.model.catalogue.store().to_owned())
        };
        let batch = Batch {
            store,
            fence,
            settings,
            preferences,
            photos: jobs,
        };
        export
            .queue
            .submit
            .as_ref()
            .ok_or("Export worker stopped")?
            .send(batch)
            .map_err(|_| "Export worker stopped")?;
        view.set_has_jobs(true);
        Ok(())
    }

    pub(super) fn pump_export(&self) -> bool {
        let mut export = self.export.borrow_mut();
        let mut changed = false;
        let mut dimensions_changed = false;
        let mut library_changed = false;
        while let Ok((id, status)) = export.queue.events.try_recv() {
            let Some(mut row) = export.rows.row_data(id as usize) else {
                continue;
            };
            let (text, progress, active) = match status {
                Status::Rendering => ("Rendering saved edit".to_owned(), 0.2, true),
                Status::Finishing(path, width, height) => {
                    dimensions_changed |=
                        export.dimensions.insert(path, (width, height)) != Some((width, height));
                    ("Sizing and colour management".to_owned(), 0.55, true)
                }
                Status::Encoding => ("Encoding".to_owned(), 0.8, true),
                Status::Finished(path, imported) => {
                    let mut text = format!("Saved {}", filename(&path));
                    match imported {
                        Some(Ok(())) => library_changed = true,
                        Some(Err(error)) => text.push_str(&format!(" · Library import: {error}")),
                        None => (),
                    }
                    (text, 1.0, false)
                }
                Status::Cancelled => ("Cancelled".to_owned(), row.progress, false),
                Status::Failed(error) => (error, row.progress, false),
            };
            row.status = text.into();
            row.progress = progress;
            row.active = active;
            if !active {
                export.active.remove(&id);
            }
            export.rows.set_row_data(id as usize, row);
            changed = true;
        }
        let active = !export.active.is_empty();
        drop(export);
        if library_changed {
            self.library_export_added();
        }
        if changed {
            if let Some(ui) = self.ui.upgrade() {
                ui.global::<ExportState>().set_has_jobs(active);
                if dimensions_changed && ui.get_export_mode() {
                    self.refresh_export(&ui);
                }
            }
        }
        changed
    }
}

fn filename(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

fn update_identity(preferences: &mut Preferences, view: &ExportState<'_>) {
    preferences.creator = view.get_creator().to_string();
    preferences.copyright = view.get_copyright().to_string();
    preferences.contact = view.get_contact().to_string();
}

fn read_settings(view: &ExportState<'_>) -> export::Result<Settings> {
    let compression = [
        TiffCompression::None,
        TiffCompression::Deflate,
        TiffCompression::Lzw,
    ][view.get_compression().clamp(0, 2) as usize];
    let format = match view.get_format() {
        1..=3 => Format::Tiff {
            depth: [TiffDepth::Eight, TiffDepth::Sixteen, TiffDepth::Float]
                [view.get_format() as usize - 1],
            compression,
        },
        4 | 5 => Format::Png {
            sixteen_bit: view.get_format() == 5,
        },
        _ => {
            let quality = view
                .get_quality()
                .trim()
                .parse::<u8>()
                .ok()
                .filter(|q| *q <= 100)
                .ok_or("JPEG quality must be 0 to 100")?;
            let subsampling = JPEG_SUBSAMPLING
                .get(view.get_jpeg_subsampling() as usize)
                .copied()
                .ok_or("Choose a JPEG chroma subsampling mode")?;
            Format::Jpeg {
                quality,
                subsampling,
            }
        }
    };
    let value = view.get_size_value();
    let dimension = || {
        value
            .trim()
            .parse::<u32>()
            .map_err(|_| "Enter a whole number of pixels")
    };
    let size = match view.get_size() {
        1 => Size::LongEdge(dimension()?),
        2 => Size::ShortEdge(dimension()?),
        3 => Size::Fit(
            dimension()?,
            view.get_size_height()
                .trim()
                .parse()
                .map_err(|_| "Enter a whole number for the height")?,
        ),
        4 => Size::Megapixels(
            value
                .trim()
                .parse()
                .map_err(|_| "Enter a megapixel count")?,
        ),
        5 => Size::Percent(value.trim().parse().map_err(|_| "Enter a percentage")?),
        _ => Size::Original,
    };
    let profile = match view.get_profile() {
        1 => OutputProfile::DisplayP3,
        2 => OutputProfile::AdobeRgb,
        3 => OutputProfile::Rec2020,
        4 => OutputProfile::ProPhoto,
        5 => OutputProfile::Custom(view.get_custom_icc().as_str().into()),
        _ => OutputProfile::Srgb,
    };
    let sharpen = match view.get_medium() {
        1 => Some(Medium::Screen),
        2 => Some(Medium::Matte),
        3 => Some(Medium::Glossy),
        _ => None,
    };
    let ppi = view
        .get_ppi()
        .trim()
        .parse::<u16>()
        .ok()
        .filter(|ppi| *ppi > 0)
        .ok_or("Resolution must be 1 to 65535 ppi")?;
    Ok(Settings {
        format,
        size,
        profile,
        ppi: u32::from(ppi),
        intent: [
            Intent::Perceptual,
            Intent::Relative,
            Intent::Saturation,
            Intent::Absolute,
        ][view.get_intent().clamp(0, 3) as usize],
        sharpening: sharpen.map(|medium| {
            (
                medium,
                [Strength::Low, Strength::Standard, Strength::High]
                    [view.get_strength().clamp(0, 2) as usize],
            )
        }),
        metadata: [
            MetadataMode::All,
            MetadataMode::CopyrightAndContact,
            MetadataMode::None,
        ][view.get_metadata().clamp(0, 2) as usize],
        dont_enlarge: view.get_dont_enlarge(),
        strip_gps: view.get_strip_gps(),
        strip_people: view.get_strip_people(),
        open_folder: view.get_open_folder(),
        add_to_library: view.get_add_to_library(),
        filename: view.get_filename().to_string(),
        subfolder: view.get_subfolder().to_string(),
        destination: view.get_destination().as_str().into(),
    })
}

fn display_settings(view: &ExportState<'_>, settings: &Settings) {
    view.set_format(match settings.format {
        Format::Jpeg {
            quality,
            subsampling,
        } => {
            view.set_quality(quality.to_string().into());
            view.set_jpeg_subsampling(
                JPEG_SUBSAMPLING
                    .iter()
                    .position(|&mode| mode == subsampling)
                    .unwrap() as i32,
            );
            0
        }
        Format::Tiff { depth, compression } => {
            view.set_compression(compression as i32);
            1 + depth as i32
        }
        Format::Png { sixteen_bit } => 4 + i32::from(sixteen_bit),
    });
    view.set_profile(match &settings.profile {
        OutputProfile::Srgb => 0,
        OutputProfile::DisplayP3 => 1,
        OutputProfile::AdobeRgb => 2,
        OutputProfile::Rec2020 => 3,
        OutputProfile::ProPhoto => 4,
        OutputProfile::Custom(path) => {
            view.set_custom_icc(path.to_string_lossy().as_ref().into());
            5
        }
    });
    let (mode, value) = match settings.size {
        Size::Original => (0, "2048".into()),
        Size::LongEdge(n) => (1, n.to_string()),
        Size::ShortEdge(n) => (2, n.to_string()),
        Size::Fit(w, h) => {
            view.set_size_height(h.to_string().into());
            (3, w.to_string())
        }
        Size::Megapixels(n) => (4, n.to_string()),
        Size::Percent(n) => (5, n.to_string()),
    };
    view.set_size(mode);
    view.set_size_value(value.into());
    view.set_intent(settings.intent as i32);
    view.set_metadata(settings.metadata as i32);
    view.set_ppi(settings.ppi.to_string().into());
    view.set_medium(
        settings
            .sharpening
            .map_or(0, |(medium, _)| 1 + medium as i32),
    );
    view.set_strength(
        settings
            .sharpening
            .map_or(1, |(_, strength)| strength as i32),
    );
    view.set_dont_enlarge(settings.dont_enlarge);
    view.set_strip_gps(settings.strip_gps);
    view.set_strip_people(settings.strip_people);
    view.set_open_folder(settings.open_folder);
    view.set_add_to_library(settings.add_to_library);
    view.set_destination(settings.destination.to_string_lossy().as_ref().into());
    view.set_filename(settings.filename.as_str().into());
    view.set_subfolder(settings.subfolder.as_str().into());
}

#[test]
#[ignore = "offline denoiser and LX_NOISE_PHOTO"]
fn ai_noise_pending_export() {
    use crate::test_support::{COMPLETION,run_isolated_with};
    if run_isolated_with(|cmd| {cmd.env("LX_GPU","off").env("LX_TEST_RENDER_ENGINE","native-cpu");}) {return;}
    let original = PathBuf::from(std::env::var_os("LX_NOISE_PHOTO").unwrap());
    let hash = lx_library::hash_file(&original).unwrap();
    let temp = crate::test_support::scratch("ai-export-");
    let path = temp.path().join(original.file_name().unwrap());
    std::fs::copy(&original,&path).unwrap();
    let mut h = crate::headless::Headless::new().unwrap();
    h.load_and_wait(&path,COMPLETION).unwrap();
    h.ui.invoke_noise_select(2);
    h.wait(COMPLETION, |h| !h.ui.get_ai_running() && h.ctrl.settled()).unwrap();
    let committed = h.ctrl.state();
    assert!(crate::ai_denoise::wanted(committed.noise()));
    let export = |edit: Box<lx_semantic::SemanticState>| {
        let (reply,done) = mpsc::channel();
        h.ctrl.worker.tx.send(crate::worker::Req::ExportFrame {
            path:path.clone(), state:Some(edit),
            settings:Box::new(Settings { size:Size::Fit(511,337),profile:OutputProfile::Rec2020,..Default::default() }),reply
        }).unwrap();
        done.recv_timeout(COMPLETION).unwrap().unwrap().0.data
    };
    let expected = export(Box::new(committed));
    h.ui.invoke_ai_action(0);
    assert!(h.ui.get_ai_running());
    let (Source::Develop(_, snapshot),_,_) = h.ctrl.export_photos(0,1).pop().unwrap() else {panic!("missing snapshot")};
    assert_eq!(snapshot.noise().tier,1);
    assert!(expected==export(snapshot));
    h.ui.invoke_ai_action(-1);
    assert_eq!(hash,lx_library::hash_file(&original).unwrap());
    assert_eq!(hash,lx_library::hash_file(&path).unwrap());
}
