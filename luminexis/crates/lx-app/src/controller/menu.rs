use super::{CmdOutcome, Controller, MainWindow, v2::model};
use super::edit_sync::Command as SettingsCommand;
use crate::{AppMenuGroup, AppMenuItem, ExportState, LibraryState, MenuGate, MenuLabelParts, MenuState, SlideshowState};
use slint::{ComponentHandle, SharedString};
use std::rc::Rc;

#[derive(Clone, Copy)]
enum Action {
    Import,
    BackupCatalogue,
    Export(bool),
    Undo,
    Redo,
    LibraryKey(&'static str),
    Filter,
    OpenPhoto,
    Remove(i32),
    UndoRemoval,
    Stage(i32),
    CropGeometry,
    Orient(i32),
    Loupe,
    Zoom(f32),
    ZoomStep(f32),
    NavigatorSize(i32),
    NavigatorMode(i32),
    Transfer(SettingsCommand),
    Focus,
    ResetPanels,
    Settings,
    About,
    Workspace(i32),
    Slideshow(bool),
    CommandBar,
    Masks,
    PickWhite,
}

struct Entry {
    title: &'static str,
    shortcut: &'static str,
    gate: MenuGate,
    action: Action,
}

impl Entry {
    fn title(&self) -> String {
        caption(self.title).replace('&', "")
    }

    fn menu_title(&self) -> SharedString {
        if self.shortcut.is_empty() {
            self.title.into()
        } else {
            format!("{}\t{}", self.title, self.shortcut).into()
        }
    }
}

const fn item(title: &'static str, shortcut: &'static str, gate: MenuGate, action: Action) -> Entry {
    Entry { title, shortcut, gate, action }
}

use Action::*;
use MenuGate::{Always, Develop, DevelopWorkspace, ExportSelection, ExportWorkspace, Image, Library, LibraryWorkspace, Removal, Selection};

const LIBRARY: Entry = item("&Library Workspace", "F2", LibraryWorkspace, Workspace(0));
const DEVELOP: Entry = item("&Develop Workspace", "F2", DevelopWorkspace, Workspace(1));
const EXPORT: Entry = item("&Export Workspace", "", ExportWorkspace, Workspace(2));
const COMMAND_BAR: Entry = item("&Command Bar", "Ctrl+K", MenuGate::CommandBar, CommandBar);

const MENUS: &[(&str, &[Entry])] = &[
    ("&File", &[
        item("&Import…", "", MenuGate::Import, Import),
        item("&Export…", "Ctrl+Shift+E", ExportSelection, Export(false)),
        item("&Quick Export", "Ctrl+Alt+Shift+E", ExportSelection, Export(true)),
        item("&Back up catalogue now", "", Always, BackupCatalogue),
    ]),
    ("&Edit", &[
        item("&Undo", "Ctrl+Z / [", MenuGate::Undo, Undo),
        item("&Redo", "Ctrl+Y / Ctrl+Shift+Z / ]", MenuGate::Redo, Redo),
        item("&Copy Settings", "Ctrl+Shift+C", MenuGate::PhotoSettings, Transfer(SettingsCommand::Copy)),
        item("&Paste Settings", "Ctrl+Shift+V", MenuGate::PhotoSettings, Transfer(SettingsCommand::Paste)),
    ]),
    ("&Library", &[
        item("&Filters", "F", Library, Filter),
        item("&Time River", "R", Library, LibraryKey("r")),
        item("&Color Constellation", "C", Library, LibraryKey("c")),
        item("&Decision Lanes", "L", Library, LibraryKey("l")),
        item("&Grid", "G", Library, LibraryKey("g")),
        item("&Next Unrated", "N", Selection, LibraryKey("n")),
        item("&Undo Removal", "", Removal, UndoRemoval),
    ]),
    ("&Develop", &[
        item("&Sync Settings", "Ctrl+Shift+S", MenuGate::PhotoSettings, Transfer(SettingsCommand::Sync)),
        item("&Auto Sync", "", MenuGate::PhotoSettings, Transfer(SettingsCommand::Auto)),
        item("&Before / After Split", "Y", Image, Stage(0)),
        item("Crop and &Geometry", "R", Image, CropGeometry),
        item("&Rendering Comparison", "Shift+R", Image, Stage(3)),
        item("&Clipping Indicators", "J", Image, Stage(1)),
        item("&Range Overlay", "Q", Image, Stage(4)),
    ]),
    ("Ph&oto", &[
        item("Paste Pre&vious", "Ctrl+Alt+V", MenuGate::PhotoSettings, Transfer(SettingsCommand::Previous)),
        item("Reset Settings", "", MenuGate::PhotoSettings, Transfer(SettingsCommand::Reset)),
        item("Rotate Le&ft", "", Image, Orient(0)),
        item("Rotate Ri&ght", "", Image, Orient(1)),
        item("Flip &Horizontal", "", Image, Orient(2)),
        item("Flip &Vertical", "", Image, Orient(3)),
        item("Open in &Develop", "Enter", Selection, OpenPhoto),
        item("Clear Rating (&0 Stars)", "0", Selection, LibraryKey("0")),
        item("Rate &1 Star", "1", Selection, LibraryKey("1")),
        item("Rate &2 Stars", "2", Selection, LibraryKey("2")),
        item("Rate &3 Stars", "3", Selection, LibraryKey("3")),
        item("Rate &4 Stars", "4", Selection, LibraryKey("4")),
        item("Rate &5 Stars", "5", Selection, LibraryKey("5")),
        item("&Pick", "P", Selection, LibraryKey("p")),
        item("Re&ject", "X", Selection, LibraryKey("x")),
        item("&Unflag", "U", Selection, LibraryKey("u")),
        item("&Remove from Library…", "Delete", Selection, Remove(0)),
        item("Move to Recyc&le Bin…", "Ctrl+Delete", Selection, Remove(1)),
    ]),
    ("&Settings", &[
        item("&Settings", "", Always, Settings),
        item("&Reset Panel Order", "", Develop, ResetPanels),
        item("Navigator Width &152 px", "", Develop, NavigatorSize(152)),
        item("Navigator Width 18&8 px", "", Develop, NavigatorSize(188)),
        item("Navigator Width &224 px", "", Develop, NavigatorSize(224)),
        item("Navigator Width 26&0 px", "", Develop, NavigatorSize(260)),
    ]),
    ("&Tools", &[
        COMMAND_BAR,
        item("&Loupe", "Shift+Z", Image, Loupe),
        item("&Inspect Photo", "I", Image, Stage(2)),
        item("&Hand", "H", Image, Stage(7)),
        item("H&eal and Clone", "Shift+Q", Image, Stage(8)),
        item("Pick a &Neutral Color", "W", Image, PickWhite),
    ]),
    ("&View", &[
        item("&Masks", "Shift+W", Image, Masks),
        item("&Fit", "Ctrl+0", MenuGate::Zoom, Zoom(0.0)),
        item("Fi&ll", "", MenuGate::Zoom, Zoom(-1.0)),
        item("&100% Zoom", "Ctrl+1", MenuGate::Zoom, Zoom(1.0)),
        item("&200% Zoom", "", MenuGate::Zoom, Zoom(2.0)),
        item("Zoom &In", "Ctrl+= / Ctrl++", MenuGate::Zoom, ZoomStep(1.25)),
        item("Zoom &Out", "Ctrl+-", MenuGate::Zoom, ZoomStep(0.8)),
        item("Focus Mode (Toggle &Panels)", "F", Develop, Focus),
        item("Show / Hide &Navigator", "Ctrl+Alt+N", Develop, NavigatorMode(-1)),
        item("Navigator &Auto", "", Develop, NavigatorMode(0)),
        item("&Show Navigator", "", Develop, NavigatorMode(1)),
        item("&Hide Navigator", "", Develop, NavigatorMode(2)),
        LIBRARY,
        DEVELOP,
    ]),
    ("&Window", &[
        LIBRARY, DEVELOP, EXPORT,
        item("&Slideshow Workspace", "", Always, Slideshow(false)),
        item("&Play Slideshow", "", Always, Slideshow(true)),
    ]),
    ("&Help", &[COMMAND_BAR, item("&About LUMINEXIS", "", Always, About)]),
];

fn entries() -> impl Iterator<Item = &'static Entry> {
    MENUS.iter().flat_map(|(_, entries)| entries.iter())
}

fn caption(title: &str) -> &str {
    title.split('\t').next().unwrap_or_default()
}

fn mnemonic_matches(title: &str, key: &str) -> bool {
    caption(title).split_once('&')
        .and_then(|(_, rest)| rest.get(..1))
        .is_some_and(|letter| letter.eq_ignore_ascii_case(key))
}

fn command_key(text: &str) -> String {
    text.trim().trim_end_matches('…').to_ascii_lowercase()
}

fn find(text: &str) -> Option<&'static Entry> {
    let key = command_key(text);
    entries().find(|entry| command_key(&entry.title()) == key)
}

impl Controller {
    pub(super) fn wire_menu(self: &Rc<Self>, ui: &MainWindow) {
        let menu = ui.global::<MenuState>();
        menu.set_fallback(self.offscreen
            || !cfg!(any(target_os = "windows", target_os = "macos"))
            || std::env::var_os("SLINT_NO_MUDA").is_some());
        let mut id = 0;
        menu.set_groups(model(MENUS.iter().map(|(title, entries)| AppMenuGroup {
            title: (*title).into(),
            items: model(entries.iter().map(|entry| {
                let row = AppMenuItem { id, title: entry.menu_title(), gate: entry.gate };
                id += 1;
                row
            }).collect()),
        }).collect()));
        menu.on_label(|title| caption(&title).replace('&', "").into());
        menu.on_label_parts(|title| {
            let (prefix, marked) = caption(&title).split_once('&').unwrap_or((caption(&title), ""));
            let first = marked.chars().next().map_or(0, char::len_utf8);
            MenuLabelParts {
                prefix: prefix.into(),
                mnemonic: marked[..first].into(),
                suffix: marked[first..].into(),
            }
        });
        menu.on_shortcut(|title| title.split_once('\t').map_or("", |(_, keys)| keys).into());
        menu.on_menu_index(|key| {
            MENUS.iter().position(|(title, _)| mnemonic_matches(title, &key))
                .map_or(-1, |i| i as i32)
        });
        menu.on_item_index(|group, key| {
            MENUS.get(group as usize)
                .and_then(|(_, rows)| rows.iter().position(|entry| mnemonic_matches(entry.title, &key)))
                .map_or(-1, |i| i as i32)
        });
        let c = self.clone();
        menu.on_item_selected(move |id| {
            if let Some(entry) = entries().nth(id as usize) {
                c.activate_menu(entry);
            }
        });
    }

    pub(super) fn run_menu_command(&self, text: &str) -> Option<CmdOutcome> {
        let entry = find(text)?;
        let ui = self.ui.upgrade()?;
        if self.activate_menu(entry) {
            Some(CmdOutcome::Applied(entry.title()))
        } else {
            ui.set_cmd_status(format!("{} is unavailable here", entry.title()).into());
            Some(CmdOutcome::NoMatch)
        }
    }

    pub(super) fn menu_command_preview(&self, text: &str) -> Option<String> {
        let ui = self.ui.upgrade()?;
        if let Some(entry) = find(text) {
            return Some(if ui.invoke_menu_enabled(entry.gate) {
                entry.title()
            } else {
                format!("{} is unavailable here", entry.title())
            });
        }
        let key = command_key(text);
        if key.is_empty() {
            return None;
        }
        let mut matches = Vec::new();
        for title in entries().filter(|entry| ui.invoke_menu_enabled(entry.gate))
            .map(Entry::title).filter(|title| command_key(title).starts_with(&key))
        {
            if !matches.contains(&title) {
                matches.push(title);
            }
        }
        (!matches.is_empty()).then(|| matches.join(" · "))
    }

    fn activate_menu(&self, entry: &Entry) -> bool {
        let Some(ui) = self.ui.upgrade() else { return false };
        if !ui.invoke_menu_enabled(entry.gate) {
            return false;
        }
        if ui.get_slideshow_mode() && !matches!(entry.action, Slideshow(_)) {
            ui.global::<SlideshowState>().invoke_close();
        }
        let library = ui.global::<LibraryState>();
        let export = ui.global::<ExportState>();
        match entry.action {
            Import => self.open_import(),
            BackupCatalogue => self.backup_catalogue(),
            Export(quick) => {
                let scope = i32::from(ui.get_library_mode());
                if quick { export.invoke_quick_export(scope); }
                else { export.invoke_open(scope); }
            }
            Undo if ui.get_library_mode() => { if !self.batch_history(true, true) { library.invoke_key("[".into()); } }
            Redo if ui.get_library_mode() => { if !self.batch_history(false, true) { library.invoke_key("]".into()); } }
            Undo => ui.invoke_undo(),
            Redo => ui.invoke_redo(),
            LibraryKey(key) => library.invoke_key(key.into()),
            Filter => {
                library.set_filter_open(!library.get_filter_open());
                library.invoke_filter_facet(library.get_facet());
            }
            OpenPhoto => library.invoke_open_photo(),
            Remove(mode) => library.invoke_request_delete(mode),
            UndoRemoval => library.invoke_undo_removal(),
            Stage(action) => ui.invoke_menu_stage(action),
            CropGeometry => self.toggle_geometry(),
            Orient(action) => self.geometry_orientation(action),
            Loupe => ui.invoke_menu_loupe(),
            Zoom(level) => ui.invoke_menu_zoom(level),
            ZoomStep(scale) => ui.invoke_menu_zoom_step(scale),
            NavigatorSize(size) => ui.invoke_navigator_size_selected(size),
            NavigatorMode(mode) => self.set_navigator_mode(&ui, mode),
            Transfer(command) => self.settings_command(command),
            Focus => ui.set_focus_mode(!ui.get_focus_mode()),
            ResetPanels => ui.invoke_reset_panel_order(),
            Settings => ui.set_settings_open(!ui.get_settings_open()),
            About => ui.invoke_open_about(),
            Workspace(2) => {
                #[cfg(feature = "map-workspace")]
                if ui.get_map_mode() { self.close_map(ui.get_library_mode()); }
                export.invoke_open(if ui.get_library_mode() { 2 } else { 0 });
            }
            #[cfg(feature = "map-workspace")]
            Workspace(workspace) if ui.get_map_mode() => self.close_map(workspace == 0),
            Workspace(workspace) if ui.get_export_mode() => export.invoke_close(workspace),
            Workspace(workspace) => {
                ui.set_color_mode(false);
                if workspace == 0 {
                    if !ui.get_library_mode() {
                        ui.invoke_toggle_library();
                    }
                } else if workspace == 1 {
                    self.open_selected_photo();
                }
            }
            Slideshow(play) => ui.global::<SlideshowState>().invoke_open(play),
            CommandBar => ui.set_cmd_open(true),
            PickWhite => ui.invoke_toggle_picker(),
            Masks => ui.invoke_mask_action("toggle".into(), 0),
        }
        true
    }
}
