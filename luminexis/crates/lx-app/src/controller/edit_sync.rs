use super::{Controller, MainWindow, SemanticState, same_edit};
use crate::edit_storage::{BatchAction, BatchRequest, BatchResult, CursorMove, SettingsSource};
use crate::{EditSyncRow, EditSyncState, LibraryState};
use lx_semantic::transfer::Group;
use lx_semantic::transfer_selection::{TransferSelection, catalog};
use lx_semantic::transfer::paste_previous_selection;
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use std::{path::PathBuf, rc::Rc};

#[derive(Clone, Copy)]
pub(super) enum Command {
    Copy,
    Paste,
    Previous,
    Sync,
    Auto,
    Reset,
}

#[derive(Default)]
pub(super) struct EditSync {
    clipboard: Option<(SemanticState, TransferSelection)>,
    auto: Option<TransferSelection>,
    chooser: Option<Command>,
    dialog_selection: TransferSelection,
    dialog_rows: Vec<EditSyncRow>,
    dialog_split: usize,
    rows_left: Option<Rc<VecModel<EditSyncRow>>>,
    rows_right: Option<Rc<VecModel<EditSyncRow>>>,
    pending: Option<Pending>,
    undo: Vec<Batch>,
    redo: Vec<Batch>,
    pub previous_develop: Option<PathBuf>,
    pub previous_library: Option<PathBuf>,
}

#[derive(Clone)]
struct Batch {
    store: PathBuf,
    changes: Vec<CursorMove>,
    origin: Option<(PathBuf, i64)>,
}

enum Pending {
    Copy(TransferSelection),
    Apply(&'static str),
    Move { undo: bool },
}

fn group_index(group: Group) -> i32 {
    Group::ALL.iter().position(|&g| g == group).unwrap_or(0) as i32
}

fn catalog_indices(group: Group) -> Vec<usize> {
    catalog()
        .iter()
        .enumerate()
        .filter(|(_, d)| d.group == group)
        .map(|(i, _)| i)
        .collect()
}

fn build_dialog_rows(selection: TransferSelection) -> (Vec<EditSyncRow>, usize) {
    let mut rows = Vec::new();
    let available: Vec<_> = Group::ALL.into_iter().filter(|g| g.available()).collect();
    for group in available {
        let settings = catalog_indices(group);
        if settings.is_empty() {
            continue;
        }
        if settings.len() > 1 {
            let row_index = rows.len() as i32;
            rows.push(EditSyncRow {
                row_index,
                label: group.name().into(),
                depth: 0,
                checked: selection.group_all(group),
                mixed: selection.group_mixed(group),
                is_header: true,
                setting_index: -1,
                group_index: group_index(group),
            });
            for setting_index in settings {
                let d = &catalog()[setting_index];
                let row_index = rows.len() as i32;
                rows.push(EditSyncRow {
                    row_index,
                    label: d.label.as_str().into(),
                    depth: 1,
                    checked: selection.get(setting_index),
                    mixed: false,
                    is_header: false,
                    setting_index: setting_index as i32,
                    group_index: group_index(group),
                });
            }
        } else {
            let setting_index = settings[0];
            let d = &catalog()[setting_index];
            let row_index = rows.len() as i32;
            rows.push(EditSyncRow {
                row_index,
                label: d.label.as_str().into(),
                depth: 0,
                checked: selection.get(setting_index),
                mixed: false,
                is_header: false,
                setting_index: setting_index as i32,
                group_index: group_index(group),
            });
        }
    }
    let split = rows
        .iter()
        .position(|row| Group::ALL[row.group_index as usize] == Group::Colour)
        .unwrap_or(rows.len());
    (rows, split)
}

fn refresh_dialog_rows(rows: &mut [EditSyncRow], selection: TransferSelection) {
    for row in rows.iter_mut() {
        if row.setting_index < 0 {
            let group = Group::ALL[row.group_index as usize];
            row.checked = selection.group_all(group);
            row.mixed = selection.group_mixed(group);
        } else {
            row.checked = selection.get(row.setting_index as usize);
            row.mixed = false;
        }
    }
}

fn ensure_dialog_models(sync: &mut EditSync, ui: &MainWindow) {
    if sync.rows_left.is_some() {
        return;
    }
    let left = Rc::new(VecModel::<EditSyncRow>::default());
    let right = Rc::new(VecModel::<EditSyncRow>::default());
    let dialog = ui.global::<EditSyncState>();
    dialog.set_rows_left(ModelRc::from(left.clone()));
    dialog.set_rows_right(ModelRc::from(right.clone()));
    sync.rows_left = Some(left);
    sync.rows_right = Some(right);
}

fn write_model(model: &VecModel<EditSyncRow>, rows: &[EditSyncRow]) {
    while model.row_count() > rows.len() {
        model.remove(model.row_count() - 1);
    }
    for (index, row) in rows.iter().enumerate() {
        if index >= model.row_count() {
            model.push(row.clone());
        } else {
            model.set_row_data(index, row.clone());
        }
    }
}

fn install_dialog_rows(sync: &mut EditSync, ui: &MainWindow, rows: &[EditSyncRow], split: usize) {
    ensure_dialog_models(sync, ui);
    let left = sync.rows_left.as_ref().unwrap();
    let right = sync.rows_right.as_ref().unwrap();
    let (left_rows, right_rows) = rows.split_at(split.min(rows.len()));
    write_model(left, left_rows);
    write_model(right, right_rows);
}

fn patch_dialog_rows(sync: &EditSync) {
    let Some(left) = &sync.rows_left else {
        return;
    };
    let Some(right) = &sync.rows_right else {
        return;
    };
    let split = sync.dialog_split;
    for (index, row) in sync.dialog_rows.iter().enumerate() {
        let (model, model_index) = if index < split {
            (left, index)
        } else {
            (right, index - split)
        };
        if model.row_data(model_index).as_ref() != Some(row) {
            model.set_row_data(model_index, row.clone());
        }
    }
}

impl Controller {
    pub(super) fn settings_busy(&self) -> bool {
        self.edit_sync.borrow().pending.is_some()
    }

    pub(super) fn auto_sync_enabled(&self) -> bool {
        self.edit_sync.borrow().auto.is_some()
    }

    pub(super) fn wire_edit_sync(self: &Rc<Self>, ui: &MainWindow) {
        let c = self.clone();
        ui.global::<EditSyncState>().on_toggle({
            let c = c.clone();
            let weak = ui.as_weak();
            move |row_index| {
                let Some(ui) = weak.upgrade() else {
                    return;
                };
                let row = c
                    .edit_sync
                    .borrow()
                    .dialog_rows
                    .iter()
                    .find(|r| r.row_index == row_index)
                    .cloned();
                let Some(row) = row else {
                    return;
                };
                let mut sync = c.edit_sync.borrow_mut();
                let mut selection = sync.dialog_selection;
                if row.setting_index < 0 {
                    let group = Group::ALL[row.group_index as usize];
                    selection.set_group(group, !selection.group_all(group));
                } else {
                    let si = row.setting_index as usize;
                    selection.set(si, !selection.get(si));
                }
                sync.dialog_selection = selection;
                refresh_dialog_rows(&mut sync.dialog_rows, selection);
                let selection = sync.dialog_selection;
                patch_dialog_rows(&sync);
                drop(sync);
                ui.global::<EditSyncState>().set_confirm_enabled(selection.any());
            }
        });
        let c = self.clone();
        ui.global::<EditSyncState>().on_check_all({
            let c = c.clone();
            let weak = ui.as_weak();
            move || {
                let Some(ui) = weak.upgrade() else {
                    return;
                };
                let selection = TransferSelection::all_available();
                let mut sync = c.edit_sync.borrow_mut();
                sync.dialog_selection = selection;
                refresh_dialog_rows(&mut sync.dialog_rows, selection);
                patch_dialog_rows(&sync);
                drop(sync);
                ui.global::<EditSyncState>().set_confirm_enabled(true);
            }
        });
        let c = self.clone();
        ui.global::<EditSyncState>().on_check_none({
            let c = c.clone();
            let weak = ui.as_weak();
            move || {
                let Some(ui) = weak.upgrade() else {
                    return;
                };
                let selection = TransferSelection::empty();
                let mut sync = c.edit_sync.borrow_mut();
                sync.dialog_selection = selection;
                refresh_dialog_rows(&mut sync.dialog_rows, selection);
                patch_dialog_rows(&sync);
                drop(sync);
                ui.global::<EditSyncState>().set_confirm_enabled(false);
            }
        });
        let c = self.clone();
        ui.global::<EditSyncState>().on_confirm(move || {
            let Some(ui) = c.ui.upgrade() else {
                return;
            };
            let selection = c.edit_sync.borrow().dialog_selection;
            let command = c.edit_sync.borrow_mut().chooser.take();
            let dialog = ui.global::<EditSyncState>();
            dialog.set_open(false);
            ui.invoke_focus_keys();
            if let Some(command) = command.filter(|_| selection.any()) {
                c.apply_settings_command(command, selection);
            }
        });
        let c = self.clone();
        ui.global::<EditSyncState>().on_cancel(move || {
            c.edit_sync.borrow_mut().chooser = None;
            if let Some(ui) = c.ui.upgrade() {
                ui.global::<EditSyncState>().set_open(false);
                ui.invoke_focus_keys();
            }
        });
        let c = self.clone();
        ui.on_settings_shortcut(move |command| {
            c.run_menu_command(&command);
        });
    }

    pub(super) fn settings_command(&self, command: Command) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        let dialog = ui.global::<EditSyncState>();
        if dialog.get_busy() || dialog.get_open() {
            return;
        }
        if matches!(command, Command::Auto) && self.edit_sync.borrow_mut().auto.take().is_some() {
            dialog.set_auto_sync(false);
            self.settings_feedback("Auto Sync off");
            return;
        }
        let title = match command {
            Command::Copy => "Copy Settings",
            Command::Sync => "Sync Settings",
            Command::Auto => "Enable Auto Sync",
            _ => {
                self.apply_settings_command(command, paste_previous_selection());
                return;
            }
        };
        self.edit_sync.borrow_mut().chooser = Some(command);
        dialog.set_title(title.into());
        dialog.set_confirm_label(
            match command {
                Command::Copy => "Copy",
                Command::Sync => "Sync",
                _ => "Enable",
            }
            .into(),
        );
        {
            let mut sync = self.edit_sync.borrow_mut();
            if sync.dialog_rows.is_empty() {
                let (built, split) = build_dialog_rows(TransferSelection::empty());
                sync.dialog_rows = built.clone();
                sync.dialog_split = split;
                install_dialog_rows(&mut sync, &ui, &built, split);
            } else {
                sync.dialog_selection = TransferSelection::empty();
                refresh_dialog_rows(&mut sync.dialog_rows, TransferSelection::empty());
                patch_dialog_rows(&sync);
            }
        }
        dialog.set_confirm_enabled(false);
        dialog.set_focused_row_index(0);
        dialog.set_open(true);
    }

    fn settings_selection(&self, library: bool) -> (Option<PathBuf>, Vec<PathBuf>) {
        if library {
            return self.library_settings_selection();
        }
        let inner = self.inner.borrow();
        let current = inner.shell.active_path().map(PathBuf::from);
        let mut paths = inner.shell.selected_roll_paths();
        if let Some(path) = &current {
            if !paths.contains(path) {
                paths.insert(0, path.clone());
            }
        }
        (current, paths)
    }

    fn apply_settings_command(&self, command: Command, selection: TransferSelection) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        let library = ui.get_library_mode();
        let (source, mut targets) = self.settings_selection(library);
        let Some(source) = source else {
            self.settings_feedback("Select a photo first");
            return;
        };
        let source_state = || {
            let inner = self.inner.borrow();
            if inner.shell.active_path() == Some(source.as_path()) {
                if let Some(history) = &inner.history {
                    return SettingsSource::Snapshot(history.current());
                }
            }
            SettingsSource::Photo(source.clone())
        };
        match command {
            Command::Copy => {
                let state = source_state();
                if let SettingsSource::Snapshot(state) = state {
                    self.edit_sync.borrow_mut().clipboard = Some((state, selection));
                    self.settings_feedback("Settings copied");
                } else {
                    self.submit_settings(
                        BatchAction::Copy(state),
                        Vec::new(),
                        Pending::Copy(selection),
                        "Copy Settings",
                    );
                }
            }
            Command::Paste => {
                let clipboard = self.edit_sync.borrow().clipboard.clone();
                let Some((state, selection)) = clipboard else {
                    self.settings_feedback("Copy settings first");
                    return;
                };
                self.transfer_settings(
                    SettingsSource::Snapshot(state),
                    selection,
                    targets,
                    "Paste Settings",
                );
            }
            Command::Previous => {
                let sync = self.edit_sync.borrow();
                let previous = if library {
                    &sync.previous_library
                } else {
                    &sync.previous_develop
                };
                let previous = previous.clone().filter(|previous| previous != &source);
                drop(sync);
                let Some(previous) = previous else {
                    self.settings_feedback("No previous photo");
                    return;
                };
                self.transfer_settings(
                    SettingsSource::Photo(previous),
                    selection,
                    targets,
                    "Paste Previous",
                );
            }
            Command::Sync => {
                targets.retain(|path| *path != source);
                if targets.is_empty() {
                    self.settings_feedback("Select at least two photos to sync");
                    return;
                }
                self.transfer_settings(source_state(), selection, targets, "Sync Settings");
            }
            Command::Auto => {
                self.edit_sync.borrow_mut().auto = Some(selection);
                ui.global::<EditSyncState>().set_auto_sync(true);
                self.settings_feedback("Auto Sync on");
            }
            Command::Reset => self.submit_settings(
                BatchAction::Reset,
                targets,
                Pending::Apply("Reset Settings"),
                "Reset Settings",
            ),
        }
    }

    fn transfer_settings(
        &self,
        source: SettingsSource,
        selection: TransferSelection,
        targets: Vec<PathBuf>,
        label: &'static str,
    ) {
        self.submit_settings(
            BatchAction::Apply {
                source,
                selection,
                before: None,
                active_edit: None,
            },
            targets,
            Pending::Apply(label),
            label,
        );
    }

    pub(super) fn commit_auto_sync(&self, before: &SemanticState, next: &SemanticState) -> bool {
        let Some(selection) = self.edit_sync.borrow().auto else {
            return false;
        };
        if same_edit(before, next) {
            return false;
        }
        let (active, targets) = self.settings_selection(false);
        if active.is_none()
            || targets.len() < 2
            || self.active_edit_key.get().is_none()
            || self.settings_busy()
        {
            return false;
        }
        self.submit_settings(
            BatchAction::Apply {
                source: SettingsSource::Snapshot(next.clone()),
                selection,
                before: Some(before.clone()),
                active_edit: Some(next.clone()),
            },
            targets,
            Pending::Apply("Auto Sync"),
            "Auto Sync",
        );
        true
    }

    fn submit_settings(
        &self,
        action: BatchAction,
        targets: Vec<PathBuf>,
        pending: Pending,
        label: &'static str,
    ) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        let Some(store) = self.library_store.borrow().clone() else {
            self.settings_feedback("Open a catalogue to save photo settings");
            return;
        };
        if self.edit_sync.borrow().pending.is_some() {
            return;
        }
        let active = {
            let inner = self.inner.borrow();
            self.active_edit_key
                .get()
                .zip(inner.shell.active_path())
                .zip(inner.history.as_ref())
                .map(|((key, path), history)| (key, path.to_owned(), history.initial()))
        };
        if active.is_none()
            && self
                .inner
                .borrow()
                .shell
                .active_path()
                .is_some_and(|path| targets.iter().any(|target| target == path))
        {
            self.settings_feedback("The active photo has no writable edit history");
            return;
        }
        self.edit_sync.borrow_mut().pending = Some(pending);
        ui.global::<EditSyncState>().set_busy(true);
        self.edit_storage.borrow_mut().batch(BatchRequest {
            store,
            active,
            targets,
            action,
            label,
        });
    }

    pub(super) fn batch_history(&self, undo: bool, library: bool) -> bool {
        let sync = self.edit_sync.borrow();
        if sync.pending.is_some() {
            return true;
        }
        let batch = if undo {
            sync.undo.last()
        } else {
            sync.redo.last()
        };
        let Some(batch) = batch.cloned() else {
            return false;
        };
        if self.library_store.borrow().as_ref() != Some(&batch.store) {
            return false;
        }
        let (current, _) = self.settings_selection(library);
        let involved = current
            .as_ref()
            .and_then(|path| batch.changes.iter().find(|change| &change.path == path));
        if !library {
            let expected = match involved {
                Some(change) => {
                    if undo {
                        change.after
                    } else {
                        change.before
                    }
                }
                None => match &batch.origin {
                    Some((path, cursor)) if current.as_ref() == Some(path) => *cursor,
                    _ => return false,
                },
            };
            if !self
                .inner
                .borrow()
                .history
                .as_ref()
                .is_some_and(|h| h.stored_cursor() == expected)
            {
                return false;
            }
        }
        drop(sync);
        let targets = batch
            .changes
            .iter()
            .map(|change| change.path.clone())
            .collect();
        self.submit_settings(
            BatchAction::Move {
                changes: batch.changes,
                undo,
            },
            targets,
            Pending::Move { undo },
            "Batch history",
        );
        true
    }

    pub(super) fn finish_settings(&self, result: Result<BatchResult, String>) {
        let pending = self.edit_sync.borrow_mut().pending.take();
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        ui.global::<EditSyncState>().set_busy(false);
        let result = match result {
            Ok(result) => result,
            Err(error) => {
                if matches!(pending, Some(Pending::Apply("Auto Sync"))) {
                    let state = self.inner.borrow().history.as_ref().map(|h| h.current());
                    if let Some(state) = state {
                        self.apply_state(state);
                    }
                }
                *self.edit_save_error.borrow_mut() = Some(error.clone());
                self.settings_feedback(&error);
                return;
            }
        };
        for (id, edited) in result.saved {
            self.library_edit_saved(&result.store, id, edited);
        }
        if let Some((_, mut history)) = result
            .active
            .filter(|(key, _)| self.active_edit_key.get() == Some(*key))
        {
            let state = history.current();
            if self.inner.borrow().state.mask_layers != state.mask_layers {
                self.reset_masks();
            }
            {
                let mut inner = self.inner.borrow_mut();
                if let Some(old) = &inner.history {
                    history.restore_pins(&old.pinned_ids());
                }
                inner.history = Some(history);
            }
            self.apply_state(state);
        }
        let count = result.changes.len();
        let mut sync = self.edit_sync.borrow_mut();
        let message = match pending {
            Some(Pending::Copy(selection)) => {
                sync.clipboard = result.copied.map(|state| (state, selection));
                "Settings copied".to_owned()
            }
            Some(Pending::Apply(label)) => {
                if count != 0 {
                    let inner = self.inner.borrow();
                    let origin = inner
                        .shell
                        .active_path()
                        .zip(inner.history.as_ref())
                        .map(|(path, history)| (path.to_owned(), history.stored_cursor()));
                    sync.undo.push(Batch {
                        store: result.store,
                        changes: result.changes,
                        origin,
                    });
                    sync.redo.clear();
                }
                format!("{label} · {count} photos updated")
            }
            Some(Pending::Move { undo: true }) => {
                if let Some(batch) = sync.undo.pop() {
                    sync.redo.push(batch);
                }
                format!("Undid settings on {count} photos")
            }
            Some(Pending::Move { undo: false }) => {
                if let Some(batch) = sync.redo.pop() {
                    sync.undo.push(batch);
                }
                format!("Redid settings on {count} photos")
            }
            None => return,
        };
        ui.global::<EditSyncState>()
            .set_can_undo(!sync.undo.is_empty());
        ui.global::<EditSyncState>()
            .set_can_redo(!sync.redo.is_empty());
        drop(sync);
        self.settings_feedback(&message);
    }

    fn settings_feedback(&self, message: &str) {
        if let Some(ui) = self.ui.upgrade() {
            ui.global::<EditSyncState>().set_message(message.into());
            if ui.get_library_mode() {
                ui.global::<LibraryState>().set_message(message.into());
            }
        }
    }
}
