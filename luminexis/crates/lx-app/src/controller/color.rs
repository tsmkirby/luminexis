use super::harmony::relationship_label;
use super::v2::model;
use super::{Controller, MainWindow};
use crate::color_viewport::{self, Dot, Viewport};
use crate::edit::History;
use crate::export::{OutputProfile, Settings, Size};
use crate::instruments::{HarmonyMeasurement, measure_harmony, sampled_pixels};
use crate::worker::{PhotoFrame, Req};
use crate::{
    ColorDelta, ColorFit, ColorFrame, ColorSeriesRow, ColorState, ColorSwatch, LibraryState,
};
use lx_chroma::analysis::CHANNELS;
use lx_chroma::harmony::ORDER;
use lx_library::PhotoId;
use lx_semantic::SemanticState;
use slint::{Color, ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Weak, mpsc};
use std::time::Instant;

const SERIES_PAGE: usize = 12;

#[derive(Default)]
pub(super) struct Workspace {
    path: Option<PathBuf>,
    source: Weak<PhotoFrame>,
    history_cursor: Option<usize>,
    current: Option<HarmonyMeasurement>,
    dots: Vec<Dot>,
    wheel_key: Option<(u32, i32)>,
    viewport: Option<Viewport>,
    reference: Option<HarmonyMeasurement>,
    pending: Option<mpsc::Receiver<Result<Reference, String>>>,
    series_key: Option<u64>,
    series_page: usize,
    series_ids: Vec<PhotoId>,
    anchor: Option<PhotoId>,
}

struct Reference {
    name: String,
    pixels: SharedPixelBuffer<Rgba8Pixel>,
    measurement: HarmonyMeasurement,
}

fn photo_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

fn ancestors(history: &History<SemanticState>) -> impl Iterator<Item = usize> + '_ {
    std::iter::successors(history.nodes()[history.cursor()].parent, |&index| {
        history.nodes()[index].parent
    })
}

fn frame(
    name: &str,
    photo: Image,
    measurement: &HarmonyMeasurement,
    pixels: &SharedPixelBuffer<Rgba8Pixel>,
) -> ColorFrame {
    let samples: Vec<_> = sampled_pixels(pixels).collect();
    let report = &measurement.report;
    let palette = report
        .clusters
        .iter()
        .take(5)
        .map(|cluster| {
            // Use the sampled photo color closest to the cluster center, with
            // chroma as a tie-breaker for samples at the same hue.
            let representative = measurement.cloud.iter().min_by(|a, b| {
                let angle = |h| lx_chroma::ang_diff(h, cluster.wheel_hue).abs();
                angle(a.wheel_hue)
                    .total_cmp(&angle(b.wheel_hue))
                    .then_with(|| {
                        let c = |chroma: f32| (f64::from(chroma) - cluster.mean_chroma).abs();
                        c(a.chroma).total_cmp(&c(b.chroma))
                    })
            });
            let fill = representative.map_or(Color::default(), |p| {
                let p = samples[p.pixel_index];
                Color::from_rgb_u8(p.r, p.g, p.b)
            });
            ColorSwatch {
                fill,
                name: cluster.name.as_str().into(),
                share: format!("{:.0}%", cluster.share * 100.).into(),
            }
        })
        .collect();
    let fits = ORDER
        .into_iter()
        .map(|relationship| {
            let fit = report
                .enough_colour
                .then(|| report.fit(relationship))
                .flatten();
            ColorFit {
                label: relationship_label(relationship).into(),
                score: fit.map_or("—".into(), |f| format!("{:.1}%", f.score).into()),
                fraction: fit.map_or(0., |f| f.score as f32 / 100.),
                nearest: report
                    .best()
                    .is_some_and(|best| best.harmony == relationship),
            }
        })
        .collect();
    ColorFrame {
        name: name.into(),
        photo,
        palette: model(palette),
        fits: model(fits),
    }
}

fn comparison(source: &HarmonyMeasurement, reference: &HarmonyMeasurement) -> Vec<ColorDelta> {
    let percent = |label: &str, a: f64, b: f64| ColorDelta {
        label: label.into(),
        current: format!("{:.1}%", a * 100.).into(),
        reference: format!("{:.1}%", b * 100.).into(),
        delta: format!("{:+.1} pp", (b - a) * 100.).into(),
    };
    let mut rows = vec![
        percent(
            "Chromatic pixels",
            source.report.chromatic_share,
            reference.report.chromatic_share,
        ),
        ColorDelta {
            label: "90th-percentile OKLab chroma".into(),
            current: format!("{:.3}", source.chroma_p90).into(),
            reference: format!("{:.3}", reference.chroma_p90).into(),
            delta: format!("{:+.3}", reference.chroma_p90 - source.chroma_p90).into(),
        },
    ];
    rows.extend(CHANNELS.iter().enumerate().map(|(i, label)| {
        percent(
            label,
            source.hue_channels[i].fraction,
            reference.hue_channels[i].fraction,
        )
    }));
    rows
}

fn signature_swatch(lab: [f64; 3]) -> Color {
    use lx_chroma::colour::{oklab_to_xyz, srgb_encode, xyz_to_linear_srgb};
    let [r, g, b] = xyz_to_linear_srgb(oklab_to_xyz(lab))
        .map(|x| (srgb_encode(x.clamp(0., 1.)) * 255.).round() as u8);
    Color::from_rgb_u8(r, g, b)
}

impl Controller {
    pub(super) fn wire_color(self: &Rc<Self>, ui: &MainWindow) {
        let view = ui.global::<ColorState>();
        let c = self.clone();
        view.on_open(move || {
            let Some(ui) = c.ui.upgrade() else { return };
            if ui.get_library_mode() {
                let selected = c
                    .library
                    .borrow()
                    .as_ref()
                    .is_some_and(|lib| lib.model.selected().is_some());
                if selected {
                    ui.global::<LibraryState>().invoke_open_photo();
                }
                if ui.get_library_mode() {
                    c.toggle_library();
                }
            }
            c.clear_harmony_preview();
            c.clear_river();
            c.close_compare();
            c.close_variation(false);
            ui.set_color_mode(true);
            ui.invoke_focus_keys();
            c.pump_color();
        });
        let c = self.clone();
        view.on_constellation(move || {
            let Some(ui) = c.ui.upgrade() else { return };
            let path = c.color.borrow().path.clone();
            if let Some(lib) = c.library.borrow_mut().as_mut() {
                let id = lib
                    .model
                    .photos
                    .values()
                    .find(|p| {
                        Some(&p.file.path) == path.as_ref() && lib.model.order.contains(&p.id)
                    })
                    .map(|p| p.id);
                if let Some(id) = id {
                    lib.model.select(id);
                }
            }
            ui.set_color_mode(false);
            if !ui.get_library_mode() {
                c.toggle_library();
            }
            ui.global::<LibraryState>().invoke_key("c".into());
        });
        let c = self.clone();
        view.on_file(move |text| {
            let path = PathBuf::from(text.trim().trim_matches('"'));
            let name = photo_name(&path);
            c.request_color_reference(path, name, None);
        });
        let c = self.clone();
        view.on_version(move |index| {
            let input = {
                let inner = c.inner.borrow();
                let history = inner.history.as_ref();
                history
                    .zip(inner.shell.active_path())
                    .and_then(|(history, path)| {
                        let index = ancestors(history).nth(usize::try_from(index).ok()?)?;
                        let node = &history.nodes()[index];
                        Some((
                            path.to_owned(),
                            format!("Earlier edit · {}", node.label),
                            (*node.state).clone(),
                        ))
                    })
            };
            if let Some((path, name, state)) = input {
                c.request_color_reference(path, name, Some(state));
            }
        });
        let c = self.clone();
        view.on_clear_reference(move || {
            if let Some(ui) = c.ui.upgrade() {
                c.clear_color_reference(&ui.global::<ColorState>());
            }
        });
        let c = self.clone();
        view.on_page_series(move |direction| {
            let mut workspace = c.color.borrow_mut();
            workspace.series_page = workspace
                .series_page
                .saturating_add_signed(direction.signum() as isize);
            workspace.series_key = None;
            drop(workspace);
            c.pump_color();
        });
        let c = self.clone();
        view.on_anchor_series(move |row| {
            let mut workspace = c.color.borrow_mut();
            workspace.anchor = workspace.series_ids.get(row as usize).copied();
            workspace.series_key = None;
            drop(workspace);
            c.pump_color();
        });
        let c = self.clone();
        view.on_reference_series(move |row| {
            let path = c
                .color
                .borrow()
                .series_ids
                .get(row as usize)
                .and_then(|id| {
                    let library = c.library.borrow();
                    Some(library.as_ref()?.model.photos.get(id)?.file.path.clone())
                });
            if let (Some(path), Some(ui)) = (path, c.ui.upgrade()) {
                ui.global::<ColorState>().set_page(1);
                let name = photo_name(&path);
                c.request_color_reference(path, name, None);
            }
        });
    }

    fn clear_color_reference(&self, view: &ColorState<'_>) {
        let mut workspace = self.color.borrow_mut();
        workspace.reference = None;
        workspace.pending = None;
        view.set_reference(ColorFrame::default());
        view.set_reference_ready(false);
        view.set_deltas(model(Vec::new()));
        view.set_reference_message("Choose a reference file or an earlier edit.".into());
    }

    fn request_color_reference(&self, path: PathBuf, name: String, edit: Option<SemanticState>) {
        let Some(ui) = self.ui.upgrade() else { return };
        let view = ui.global::<ColorState>();
        self.clear_color_reference(&view);
        if path.as_os_str().is_empty() || !path.is_file() {
            view.set_reference_message("The reference file could not be found.".into());
            return;
        }
        let pane = crate::worker::viewport_fit(
            ui.get_color_reference_width() * ui.window().scale_factor(),
            280.0 * ui.window().scale_factor(),
        );
        let fit = self.worker.fit();
        let settings = Settings {
            size: Size::Fit(pane.0.max(fit.0), pane.1.max(fit.1)),
            profile: OutputProfile::Rec2020,
            ..Default::default()
        };
        let (reply, rendered) = mpsc::channel();
        if self
            .worker
            .tx
            .send(Req::ExportFrame {
                path,
                state: edit.map(Box::new),
                settings: Box::new(settings),
                reply,
            })
            .is_err()
        {
            view.set_reference_message("The render worker is unavailable.".into());
            return;
        }
        let (send, receive) = mpsc::channel();
        self.color.borrow_mut().pending = Some(receive);
        view.set_reference_message(format!("Measuring {name}…").into());
        std::thread::spawn(move || {
            let result = (|| {
                let (linear, _) = rendered
                    .recv()
                    .map_err(|e| e.to_string())?
                    .map_err(|e| e.to_string())?;
                let mut pixels = SharedPixelBuffer::<Rgba8Pixel>::new(linear.w, linear.h);
                crate::display::encode_rgba8(&linear, &Default::default(), pixels.make_mut_bytes());
                let measurement =
                    measure_harmony(&pixels).ok_or("No color measurements are available.")?;
                Ok(Reference {
                    name,
                    pixels,
                    measurement,
                })
            })();
            let _ = send.send(result);
        });
    }

    pub(super) fn pump_color(&self) -> bool {
        let Some(ui) = self
            .ui
            .upgrade()
            .filter(|ui| ui.get_color_mode() && !ui.get_export_mode())
        else {
            return false;
        };
        let view = ui.global::<ColorState>();
        let inner = self.inner.borrow();
        let path = inner.shell.active_path();
        if !ui.get_has_image() || inner.shell.loading() {
            view.set_ready(false);
            view.set_message(
                if inner.shell.loading() {
                    "Loading photo…"
                } else {
                    "Open a photo in Develop or select one in the Library."
                }
                .into(),
            );
            return false;
        }
        let mut workspace = self.color.borrow_mut();
        if workspace.path.as_deref() != path {
            drop(workspace);
            self.clear_color_reference(&view);
            workspace = self.color.borrow_mut();
            workspace.path = path.map(Path::to_owned);
            workspace.source = Weak::new();
            workspace.history_cursor = None;
            workspace.current = None;
            workspace.anchor = None;
            workspace.series_key = None;
            workspace.series_page = 0;
            view.set_current(ColorFrame::default());
        }
        if let Some(history) = &inner.history {
            if workspace.history_cursor != Some(history.cursor()) {
                let versions = std::iter::once("Earlier edit…".into())
                    .chain(
                        ancestors(history)
                            .map(|n| format!("{} · {}", n + 1, history.nodes()[n].label).into()),
                    )
                    .collect();
                view.set_versions(model(versions));
                workspace.history_cursor = Some(history.cursor());
            }
        }

        let mut changed = false;
        let current = inner.last_float.as_ref().and_then(|frame| {
            Some((
                frame,
                inner.shell.harmony.measurement_for(frame)?,
                inner.shell.live_pixels.as_ref()?,
            ))
        });
        if let Some((source, measurement, pixels)) = current {
            let source = Arc::downgrade(source);
            if !workspace.source.ptr_eq(&source) {
                let name = path.map_or_else(|| "Photo".into(), photo_name);
                let started = Instant::now();
                let samples: Vec<_> = sampled_pixels(pixels).collect();
                workspace.dots = measurement
                    .cloud
                    .iter()
                    .map(|point| {
                        Dot::new(point.wheel_hue, point.chroma, samples[point.pixel_index])
                    })
                    .collect();
                workspace.source = source;
                workspace.wheel_key = None;
                workspace.current = Some(measurement.clone());
                view.set_current(frame(
                    &name,
                    inner.live_img.clone().unwrap_or_default(),
                    measurement,
                    pixels,
                ));
                if let Some(reference) = &workspace.reference {
                    view.set_deltas(model(comparison(measurement, reference)));
                }
                if std::env::var_os("LX_COLOR_REVIEW").is_some() {
                    eprintln!(
                        "Color workspace presentation model {:.2} ms",
                        started.elapsed().as_secs_f64() * 1e3
                    );
                }
                changed = true;
            }
        }
        let settled = current.is_some() && inner.gate.settled();
        view.set_ready(settled);
        if !settled {
            view.set_message("Measuring the current photo…".into());
            return changed;
        }
        drop(inner);

        let reference = workspace.pending.as_ref().map(mpsc::Receiver::try_recv);
        match reference {
            Some(Ok(result)) => {
                workspace.pending = None;
                match result {
                    Ok(reference) => {
                        let photo = Image::from_rgba8(reference.pixels.clone());
                        view.set_reference(frame(
                            &reference.name,
                            photo,
                            &reference.measurement,
                            &reference.pixels,
                        ));
                        view.set_reference_message(
                            format!("Comparing with {}", reference.name).into(),
                        );
                        view.set_reference_ready(true);
                        if let Some(source) = &workspace.current {
                            view.set_deltas(model(comparison(source, &reference.measurement)));
                        }
                        workspace.reference = Some(reference.measurement);
                    }
                    Err(error) => view.set_reference_message(
                        format!("Could not measure reference. {error}").into(),
                    ),
                }
                changed = true;
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                workspace.pending = None;
                view.set_reference_message("Reference processing stopped.".into());
                changed = true;
            }
            _ => {}
        }

        if view.get_page() == 0 {
            changed |= workspace.draw_wheel(&ui, &view);
        }
        if view.get_page() == 2 {
            let library = self.library.borrow();
            let library = library.as_ref().map(|lib| &lib.model);
            changed |= workspace.show_series(&view, library);
        }
        changed
    }
}

impl Workspace {
    fn draw_wheel(&mut self, ui: &MainWindow, view: &ColorState<'_>) -> bool {
        let size = (ui.get_color_wheel_size() * ui.window().scale_factor()).round() as u32;
        let selected = ui.get_harmony_selected();
        if size == 0 || self.wheel_key == Some((size, selected)) {
            return false;
        }
        let started = Instant::now();
        let nodes: Vec<_> = self
            .current
            .as_ref()
            .and_then(|measurement| {
                let report = &measurement.report;
                let best = report.best()?;
                let fit = if selected == 0 {
                    best
                } else {
                    report.fit(*ORDER.get(selected as usize - 1)?)?
                };
                Some(fit.nodes.iter().map(|&n| n as f32).collect())
            })
            .unwrap_or_default();
        if self.viewport.is_none() {
            self.viewport = crate::library_viewport::engine_core().and_then(|core| {
                crate::library_viewport::catch_shared_gpu(|| Viewport::new(core)).ok()
            });
        }
        let gpu = self
            .viewport
            .as_ref()
            .filter(|_| crate::library_viewport::check_shared_device().is_ok());
        let image = gpu
            .and_then(|gpu| {
                crate::library_viewport::catch_shared_gpu(|| gpu.render(size, &self.dots, &nodes))
                    .ok()
                    .and_then(|texture| Image::try_from(texture).ok())
            })
            .unwrap_or_else(|| color_viewport::software(size, &self.dots, &nodes));
        view.set_wheel(image);
        self.wheel_key = Some((size, selected));
        if std::env::var_os("LX_COLOR_REVIEW").is_some() {
            eprintln!(
                "Color wheel {size}px {} dots {:.2} ms",
                self.dots.len(),
                started.elapsed().as_secs_f64() * 1e3
            );
        }
        true
    }

    fn show_series(
        &mut self,
        view: &ColorState<'_>,
        lib: Option<&crate::library::LibraryModel>,
    ) -> bool {
        let key = lib.map_or(0, |lib| lib.summary_revision + 1);
        if self.series_key == Some(key) {
            return false;
        }
        self.series_key = Some(key);
        let photos = lib
            .zip(self.path.as_deref())
            .map_or_else(Vec::new, |(lib, path)| lib.color_session(path));
        let current = photos
            .iter()
            .find(|photo| Some(&photo.file.path) == self.path.as_ref());
        let anchor = self
            .anchor
            .and_then(|id| photos.iter().find(|p| p.id == id && p.colour.is_some()))
            .or(current.filter(|p| p.colour.is_some()))
            .or_else(|| photos.iter().find(|p| p.colour.is_some()));
        let total = photos.len();
        let known = photos.iter().filter(|p| p.colour.is_some()).count();
        self.series_page = self.series_page.min(total.saturating_sub(1) / SERIES_PAGE);
        let start = self.series_page * SERIES_PAGE;
        self.series_ids.clear();
        let rows = photos
            .iter()
            .skip(start)
            .take(SERIES_PAGE)
            .map(|photo| {
                self.series_ids.push(photo.id);
                let distance =
                    photo
                        .colour
                        .zip(anchor.and_then(|p| p.colour))
                        .map(|(lab, base)| {
                            let squared: f64 =
                                lab.iter().zip(base).map(|(a, b)| (a - b).powi(2)).sum();
                            format!("{:.3}", squared.sqrt())
                        });
                ColorSeriesRow {
                    name: photo_name(&photo.file.path).into(),
                    fill: photo
                        .colour
                        .map_or(Color::from_rgb_u8(39, 39, 39), signature_swatch),
                    distance: distance.unwrap_or_else(|| "Awaiting index".into()).into(),
                    current: current.is_some_and(|p| photo.id == p.id),
                    anchor: anchor.is_some_and(|p| photo.id == p.id),
                    indexed: photo.colour.is_some(),
                }
            })
            .collect::<Vec<_>>();
        view.set_series_page(if total == 0 {
            "".into()
        } else {
            format!("{}–{} of {total}", start + 1, start + rows.len()).into()
        });
        view.set_series_prev(start > 0);
        view.set_series_next(start + rows.len() < total);
        view.set_series(model(rows));
        view.set_series_message(if total == 0 {
            "Open a photo from an indexed Library shoot to compare its series.".into()
        } else {
            format!("{known} of {total} photos indexed · Distance uses the Library’s mean OKLab signature. Select a frame to compare its rendered colors.").into()
        });
        true
    }
}
