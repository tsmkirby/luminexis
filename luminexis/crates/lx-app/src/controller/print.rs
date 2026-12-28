use super::Controller;
use crate::{
    ExportState, MainWindow, PrintState,
    export::{Intent, Result},
    print::{self, FileFormat, Page, Paper, Settings},
};
use slint::{ComponentHandle, ModelRc, SharedPixelBuffer, SharedString, VecModel};
use std::{collections::BTreeMap, fs, path::PathBuf, rc::Rc, sync::mpsc};

const PRESETS: [&str; 2] = ["A4 single image", "Letter contact sheet"];

pub(super) struct PrintController {
    path: PathBuf,
    presets: BTreeMap<String, Settings>,
    preset_error: Option<String>,
    library_selection: bool,
    job: Option<mpsc::Receiver<Result<Finished>>>,
}

enum Finished {
    Preview(Page, Settings),
    File(PathBuf),
    Printer(Page, bool),
}

enum Action {
    Preview,
    File(FileFormat, PathBuf),
    Printer,
}

impl PrintController {
    pub fn new(path: PathBuf) -> Self {
        let (presets, preset_error) = match fs::read(&path) {
            Ok(bytes) => match serde_json::from_slice(&bytes) {
                Ok(presets) => (presets, None),
                Err(error) => (BTreeMap::new(), Some(error.to_string())),
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => (BTreeMap::new(), None),
            Err(error) => (BTreeMap::new(), Some(error.to_string())),
        };
        Self {
            path,
            presets,
            preset_error,
            library_selection: false,
            job: None,
        }
    }

    fn display_presets(&self, view: &PrintState<'_>) {
        let names = ["Custom settings"]
            .into_iter()
            .chain(PRESETS)
            .chain(self.presets.keys().map(String::as_str))
            .map(SharedString::from)
            .collect::<Vec<_>>();
        view.set_presets(ModelRc::new(VecModel::from(names)));
    }

    fn save_preset(&mut self, view: &PrintState<'_>) -> Result<()> {
        if let Some(error) = &self.preset_error {
            return Err(format!("Print presets could not be loaded: {error}").into());
        }
        let current_name = view.get_preset_name();
        let name = current_name.trim();
        if name.is_empty()
            || PRESETS
                .iter()
                .chain([&"Custom settings"])
                .any(|preset| name.eq_ignore_ascii_case(preset))
        {
            return Err("Choose a distinct name for the print preset".into());
        }
        let mut presets = self.presets.clone();
        presets.insert(name.into(), read_settings(view)?);
        let parent = self.path.parent().ok_or("Invalid print preset location")?;
        fs::create_dir_all(parent)?;
        let temp = tempfile::NamedTempFile::new_in(parent)?;
        serde_json::to_writer_pretty(temp.as_file(), &presets)?;
        temp.as_file().sync_all()?;
        temp.persist(&self.path)?;
        self.presets = presets;
        self.display_presets(view);
        if let Some(index) = self.presets.keys().position(|key| key == name) {
            view.set_active_preset((1 + PRESETS.len() + index) as i32);
        }
        Ok(())
    }
}

impl Controller {
    pub(super) fn wire_print(self: &Rc<Self>, ui: &MainWindow) {
        let view = ui.global::<PrintState>();
        view.set_can_print(!self.offscreen);
        self.print.borrow().display_presets(&view);
        if let Some(error) = &self.print.borrow().preset_error {
            view.set_message(format!("Print presets could not be loaded: {error}").into());
        }
        let c = self.clone();
        view.on_open(move |library_selection| {
            let Some(ui) = c.ui.upgrade() else { return };
            let view = ui.global::<PrintState>();
            if view.get_busy() {
                ui.set_print_mode(true);
                return;
            }
            c.print.borrow_mut().library_selection = library_selection;
            let count = c
                .export_photos(i32::from(library_selection), usize::MAX)
                .len();
            view.set_source_label(match count {
                0 => "No photos selected".into(),
                1 => "1 photo".into(),
                n => format!("{n} photos").into(),
            });
            view.set_preview_ready(false);
            ui.set_print_mode(true);
            // An existing grid is kept when it already accommodates the selection.
            if let Ok(settings) = read_settings(&view) {
                if count > settings.capacity().unwrap_or_default() && count <= 64 {
                    let columns = (count as f64).sqrt().ceil() as usize;
                    view.set_columns(columns.to_string().into());
                    view.set_rows(count.div_ceil(columns).to_string().into());
                    view.set_active_preset(0);
                }
            }
            if count > 0 {
                view.invoke_render(0);
            } else {
                view.set_message("Select photos in the Library or open a photo in Develop".into());
            }
            ui.invoke_focus_keys();
        });
        let c = self.clone();
        view.on_close(move |workspace| {
            let Some(ui) = c.ui.upgrade() else { return };
            ui.set_print_mode(false);
            if workspace == 3 {
                ui.global::<ExportState>()
                    .invoke_open(i32::from(ui.get_library_mode()));
            } else {
                ui.global::<ExportState>().invoke_close(workspace);
            }
        });
        let c = self.clone();
        view.on_preset(move |index| {
            let Some(ui) = c.ui.upgrade() else { return };
            let settings = match index {
                1 => Settings::default(),
                2 => Settings {
                    paper: Paper::Letter,
                    columns: 3,
                    rows: 4,
                    ..Settings::default()
                },
                n if n >= 3 => {
                    let Some(settings) = c
                        .print
                        .borrow()
                        .presets
                        .values()
                        .nth((n - 3) as usize)
                        .cloned()
                    else {
                        return;
                    };
                    settings
                }
                _ => return,
            };
            let view = ui.global::<PrintState>();
            show_settings(&view, &settings);
            view.set_active_preset(index);
            view.set_preview_ready(false);
        });
        let c = self.clone();
        view.on_save_preset(move || {
            let Some(ui) = c.ui.upgrade() else { return };
            let view = ui.global::<PrintState>();
            let message = match c.print.borrow_mut().save_preset(&view) {
                Ok(()) => "Preset saved".into(),
                Err(error) => error.to_string().into(),
            };
            view.set_message(message);
        });
        let c = self.clone();
        view.on_render(move |action| {
            let Some(ui) = c.ui.upgrade() else { return };
            let view = ui.global::<PrintState>();
            if view.get_busy() {
                return;
            }
            if let Err(error) = c.start_print(&view, action) {
                view.set_message(error.to_string().into());
            }
        });
    }

    fn start_print(&self, view: &PrintState<'_>, action: i32) -> Result<()> {
        let settings = read_settings(view)?;
        let action = match action {
            0 => Action::Preview,
            1 => {
                let destination = PathBuf::from(view.get_destination().trim());
                let format = match destination
                    .extension()
                    .and_then(|s| s.to_str())
                    .map(str::to_ascii_lowercase)
                    .as_deref()
                {
                    Some("tif" | "tiff") => FileFormat::Tiff,
                    Some("pdf") => FileFormat::Pdf,
                    _ => return Err("Choose a destination ending in .tif, .tiff, or .pdf".into()),
                };
                Action::File(format, destination)
            }
            2 if !self.offscreen => Action::Printer,
            _ => return Err("Windows printing requires the interactive workspace".into()),
        };
        let scope = self.print.borrow().library_selection;
        let selection = self.export_photos(i32::from(scope), 65);
        if selection.is_empty() || selection.len() > settings.capacity()? {
            return Err("Select photos and choose a grid with enough cells".into());
        }
        if let Some(current) = self.export.borrow().develop.as_ref() {
            if self
                .inner
                .borrow()
                .history
                .as_ref()
                .is_some_and(|history| history.cursor() > 0)
                && !crate::ai_denoise::wanted(self.state().noise())
                && selection.iter().any(|(_, path, _)| path == current)
            {
                return Err(format!(
                    "{} needs the native saved-edit print pipeline. Use a rendered edit.",
                    current.display()
                )
                .into());
            }
        }
        let store = if scope {
            self.library
                .borrow()
                .as_ref()
                .map(|library| library.model.catalogue.store().to_owned())
        } else {
            self.library_store.borrow().clone()
        };

        let fence = self.edit_storage.borrow().fence()?;
        let (send, done) = mpsc::channel();
        std::thread::Builder::new().name("lx-print".into()).spawn(move || {
            let result = (|| -> Result<Finished> {
                fence.recv()?;
                let catalogue = store.map(lx_library::Catalogue::open).transpose()?;
                let frames = selection.iter().map(|(source, path, _)| {
                    use crate::export::queue::Source;
                    let snapshot = match source {
                        Source::Develop(_, state) => Some(state.as_ref()),
                        _ => None,
                    };
                    if let Some(catalogue) = &catalogue {
                        let id = match source {
                            Source::Library(id) => Some(*id),
                            _ => catalogue.photo_id_at(path)?,
                        };
                        if let Some(id) = id && catalogue.is_edited(id)? {
                            let photo = catalogue.photo(id)?.ok_or("Print photo was removed")?;
                            if lx_library::hash_file(path)? != photo.file.hash {
                                return Err("Print photo changed on disk".into());
                            }
                            let history = catalogue.load_edit_history(id, lx_semantic::SemanticState::decode_edit)?;
                            let saved = history.steps.iter().find(|step| step.id == history.cursor).map(|step| &step.state);
                            if let Some(edit) = snapshot.or(saved).filter(|s| crate::ai_denoise::wanted(s.noise())) {
                                return crate::worker::ai_print_frame(path, edit);
                            }
                            return Err(format!("{} needs the native saved-edit print pipeline. Use an unedited raster or a rendered edit.", path.display()).into());
                        }
                    }
                    if let Some(edit) = snapshot.filter(|s| crate::ai_denoise::wanted(s.noise())) {
                        return crate::worker::ai_print_frame(path, edit);
                    }
                    print::open_raster(path)
                });
                if matches!(action, Action::Preview) {
                    let mut preview = settings.clone();
                    preview.dpi = settings.dpi.min(72);
                    let mut gpu = preview.printer_icc.as_ref().and_then(|_| lx_pipe::gpu::GpuPipe::new().ok());
                    return Ok(Finished::Preview(print::render_sheet(&preview, frames, true, gpu.as_mut())?, settings));
                }
                let page = print::render_sheet(&settings, frames, false, None)?;
                match action {
                    Action::File(format, path) => { print::write_page(&page, format, &path)?; Ok(Finished::File(path)) }
                    Action::Printer => Ok(Finished::Printer(page, settings.printer_icc.is_some())),
                    Action::Preview => unreachable!(),
                }
            })();
            let _ = send.send(result);
        })?;
        view.set_busy(true);
        view.set_message("Rendering page…".into());
        self.print.borrow_mut().job = Some(done);
        Ok(())
    }

    pub(super) fn pump_print(&self) -> bool {
        let result = {
            let mut print = self.print.borrow_mut();
            let Some(job) = &print.job else { return false };
            let result = match job.try_recv() {
                Ok(result) => result,
                Err(mpsc::TryRecvError::Empty) => return false,
                Err(mpsc::TryRecvError::Disconnected) => Err("The print worker stopped".into()),
            };
            print.job = None;
            result
        };
        if let Some(ui) = self.ui.upgrade() {
            let view = ui.global::<PrintState>();
            let message: SharedString = match result {
                Ok(Finished::Preview(page, settings)) => {
                    if read_settings(&view).is_ok_and(|current| current == settings) {
                        let [w, h] = page.dimensions;
                        let buffer = SharedPixelBuffer::clone_from_slice(&page.pixels, w, h);
                        view.set_preview_image(slint::Image::from_rgb8(buffer));
                        view.set_preview_ready(true);
                        "".into()
                    } else {
                        "Settings changed. Update the preview.".into()
                    }
                }
                Ok(Finished::File(path)) => format!("Saved {}", path.display()).into(),
                Ok(Finished::Printer(page, color_managed))
                    if ui.get_print_mode() && !self.offscreen =>
                {
                    match print::windows::print_dialog(&page, color_managed) {
                        Ok(true) => "Page sent to Windows printing".into(),
                        Ok(false) => "Print cancelled".into(),
                        Err(error) => error.to_string().into(),
                    }
                }
                Ok(Finished::Printer(..)) => "Print cancelled".into(),
                Err(error) => error.to_string().into(),
            };
            view.set_message(message);
            view.set_busy(false);
        }
        true
    }
}

fn read_settings(view: &PrintState<'_>) -> Result<Settings> {
    let a = u32::try_from(view.get_alignment())?;
    let profile = view.get_icc();
    let settings = Settings {
        paper: [Paper::A4, Paper::Letter, Paper::A3, Paper::FourBySix]
            .get(view.get_paper() as usize)
            .copied()
            .ok_or("Select a paper size")?,
        landscape: view.get_landscape(),
        margins: [
            view.get_top(),
            view.get_right(),
            view.get_bottom(),
            view.get_left(),
        ]
        .map(|value| value.trim().parse::<f32>().unwrap_or(f32::NAN)),
        gap: view.get_gap().trim().parse()?,
        border: view.get_border().trim().parse()?,
        columns: view.get_columns().trim().parse()?,
        rows: view.get_rows().trim().parse()?,
        alignment: [a % 3, a / 3],
        dpi: view.get_dpi().trim().parse()?,
        printer_icc: (!profile.trim().is_empty()).then(|| PathBuf::from(profile.trim())),
        intent: [
            Intent::Perceptual,
            Intent::Relative,
            Intent::Saturation,
            Intent::Absolute,
        ]
        .get(view.get_intent() as usize)
        .copied()
        .ok_or("Select a rendering intent")?,
        bpc: view.get_bpc(),
    };
    settings.validate()?;
    Ok(settings)
}

fn show_settings(view: &PrintState<'_>, settings: &Settings) {
    view.set_paper(settings.paper as i32);
    view.set_landscape(settings.landscape);
    view.set_top(settings.margins[0].to_string().into());
    view.set_right(settings.margins[1].to_string().into());
    view.set_bottom(settings.margins[2].to_string().into());
    view.set_left(settings.margins[3].to_string().into());
    view.set_gap(settings.gap.to_string().into());
    view.set_border(settings.border.to_string().into());
    view.set_columns(settings.columns.to_string().into());
    view.set_rows(settings.rows.to_string().into());
    view.set_alignment((settings.alignment[1] * 3 + settings.alignment[0]) as i32);
    view.set_dpi(settings.dpi.to_string().into());
    view.set_icc(
        settings
            .printer_icc
            .as_ref()
            .map(|p| SharedString::from(p.to_string_lossy().as_ref()))
            .unwrap_or_default(),
    );
    view.set_intent(settings.intent as i32);
    view.set_bpc(settings.bpc);
}
