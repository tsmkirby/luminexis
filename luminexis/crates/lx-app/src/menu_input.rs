use crate::{MainWindow, MenuState};
use slint::ComponentHandle;
use slint::winit_030::winit::{
    event::{MouseButton, TouchPhase, WindowEvent},
    keyboard::{Key, ModifiersState, NamedKey, PhysicalKey},
};

/// Observe input before Slint routes it to the focused control or pointer grab.
pub(crate) struct AltTap<K, P> {
    keys: Vec<K>,
    pointers: Vec<P>,
    pending: Option<K>,
}

impl<K: Clone + PartialEq, P: PartialEq> AltTap<K, P> {
    pub(crate) fn new() -> Self {
        Self {
            keys: Vec::new(),
            pointers: Vec::new(),
            pending: None,
        }
    }

    pub(crate) fn key(&mut self, ui: &MainWindow, key: K, down: bool, bare_alt: bool) {
        if down {
            if self.keys.contains(&key) {
                return; // Repeats must not rearm a cancelled Alt tap.
            }
            let arm = bare_alt
                && self.keys.is_empty()
                && self.pointers.is_empty()
                && ui.get_system_menu_alt_available();
            self.pending = arm.then(|| key.clone());
            self.keys.push(key);
        } else {
            self.keys.retain(|held| *held != key);
            if self.pending.take() == Some(key) && ui.get_system_menu_alt_available() {
                ui.global::<MenuState>().set_requested_index(0);
            }
        }
    }

    pub(crate) fn pointer(&mut self, pointer: P, down: bool) {
        self.cancel();
        if down && !self.pointers.contains(&pointer) {
            self.pointers.push(pointer);
        } else if !down {
            self.pointers.retain(|held| *held != pointer);
        }
    }

    pub(crate) fn cancel(&mut self) {
        self.pending = None;
    }

    pub(crate) fn focus_lost(&mut self) {
        *self = Self::new();
    }
}

#[derive(PartialEq)]
enum Pointer {
    Mouse(MouseButton),
    Touch(u64),
}

/// The in-window menu uses the same Alt tap tracking in Winit and offscreen.
pub struct WinitMenuInput {
    tap: AltTap<PhysicalKey, Pointer>,
    modifiers: ModifiersState,
}

impl Default for WinitMenuInput {
    fn default() -> Self {
        Self {
            tap: AltTap::new(),
            modifiers: ModifiersState::empty(),
        }
    }
}

impl WinitMenuInput {
    pub fn observe(&mut self, ui: &MainWindow, event: &WindowEvent) {
        if ui.get_system_menu_height() == 0.0 {
            return;
        }
        match event {
            WindowEvent::Focused(false) => {
                self.tap.focus_lost();
                self.modifiers = ModifiersState::empty();
            }
            WindowEvent::ModifiersChanged(modifiers) => self.modifiers = modifiers.state(),
            WindowEvent::KeyboardInput {
                event,
                is_synthetic,
                ..
            } => {
                if *is_synthetic {
                    self.tap.cancel();
                }
                let bare_alt = !is_synthetic
                    && !event.repeat
                    && event.logical_key == Key::Named(NamedKey::Alt)
                    && !self.modifiers.intersects(
                        ModifiersState::CONTROL | ModifiersState::SHIFT | ModifiersState::SUPER,
                    );
                self.tap
                    .key(ui, event.physical_key, event.state.is_pressed(), bare_alt);
            }
            WindowEvent::MouseInput { state, button, .. } => self
                .tap
                .pointer(Pointer::Mouse(*button), state.is_pressed()),
            WindowEvent::Touch(touch) => match touch.phase {
                TouchPhase::Started => self.tap.pointer(Pointer::Touch(touch.id), true),
                TouchPhase::Ended | TouchPhase::Cancelled => {
                    self.tap.pointer(Pointer::Touch(touch.id), false)
                }
                TouchPhase::Moved => self.tap.cancel(),
            },
            WindowEvent::MouseWheel { .. } | WindowEvent::PinchGesture { .. } => self.tap.cancel(),
            _ => {}
        }
    }
}
