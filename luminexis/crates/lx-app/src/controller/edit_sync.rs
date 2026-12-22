use super::{Controller, MainWindow, SemanticState, same_edit, v2::model};
use crate::edit_storage::{BatchAction, BatchRequest, BatchResult, CursorMove, SettingsSource};
use crate::{EditGroupRow, EditSyncState, LibraryState};
use lx_semantic::transfer::{DEFAULT_GROUPS, Group};
use slint::{ComponentHandle, Model};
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
    clipboard: Option<(SemanticState, u16)>,
    auto: Option<u16>,
    chooser: Option<Command>,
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
    Copy(u16),
    Apply(&'static str),
    Move { undo: bool },
}

impl Controller {
    pub(super) fn settings_busy(&self) -> bool {
        self.edit_sync.borrow().pending.is_some()
    }

    pub(super) fn auto_sync_enabled(&self) -> bool {
        self.edit_sync.borrow().auto.is_some()
    }

    pub(super) fn wire_edit_sync(self: &Rc<Self>, ui: &MainWindow) {
        let weak = ui.as_weak();
        ui.global::<EditSyncState>()
            .on_toggle(move |index, checked| {
                if let Some(ui) = weak.upgrade() {
                    let rows = ui.global::<EditSyncState>().get_groups();
                    if let Some(mut row) = rows.row_data(index as usize).filter(|row| row.available)
                    {
                        row.checked = checked;
                        rows.set_row_data(index as usize, row);
                    }
                }
            });
        let c = self.clone();
        ui.global::<EditSyncState>().on_confirm(move || {
            let Some(ui) = c.ui.upgrade() else {
                return;
            };
            let dialog = ui.global::<EditSyncState>();
            let groups = dialog
                .get_groups()
                .iter()
                .zip(Group::ALL)
                .filter(|(row, g)| row.checked && g.available())
                .fold(0, |bits, (_, group)| bits | group.bit());
            let command = c.edit_sync.borrow_mut().chooser.take();
            dialog.set_open(false);
            ui.invoke_focus_keys();
            if let Some(command) = command.filter(|_| groups != 0) {
                c.apply_settings_command(command, groups);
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
                self.apply_settings_command(command, DEFAULT_GROUPS);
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
        dialog.set_groups(model(
            Group::ALL
                .into_iter()
                .map(|group| EditGroupRow {
                    label: group.name().into(),
                    checked: DEFAULT_GROUPS & group.bit() != 0,
                    available: group.available(),
                })
                .collect(),
        ));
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

    fn apply_settings_command(&self, command: Command, groups: u16) {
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
                    self.edit_sync.borrow_mut().clipboard = Some((state, groups));
                    self.settings_feedback("Settings copied");
                } else {
                    self.submit_settings(
                        BatchAction::Copy(state),
                        Vec::new(),
                        Pending::Copy(groups),
                        "Copy Settings",
                    );
                }
            }
            Command::Paste => {
                let clipboard = self.edit_sync.borrow().clipboard.clone();
                let Some((state, groups)) = clipboard else {
                    self.settings_feedback("Copy settings first");
                    return;
                };
                self.transfer_settings(
                    SettingsSource::Snapshot(state),
                    groups,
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
                    groups,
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
                self.transfer_settings(source_state(), groups, targets, "Sync Settings");
            }
            Command::Auto => {
                self.edit_sync.borrow_mut().auto = Some(groups);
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
        groups: u16,
        targets: Vec<PathBuf>,
        label: &'static str,
    ) {
        self.submit_settings(
            BatchAction::Apply {
                source,
                groups,
                before: None,
                active_edit: None,
            },
            targets,
            Pending::Apply(label),
            label,
        );
    }

    pub(super) fn commit_auto_sync(&self, before: &SemanticState, next: &SemanticState) -> bool {
        let Some(groups) = self.edit_sync.borrow().auto else {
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
                groups,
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
            Some(Pending::Copy(groups)) => {
                sync.clipboard = result.copied.map(|state| (state, groups));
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
