//! The small window in a native window of its own, to use beside other
//! programs. It shows the same panel, which leaves the main window meanwhile.
use super::{floating_system as system, *};
use alera_gpui_desktop::{
    management_floating::{
        opening_place, AnywhereShortcut, AnywhereState, FloatingChoice, PanelMove, Shown,
    },
    shared_keyboard::{definition, TOGGLE_ANYWHERE},
};
use std::path::PathBuf;

/// What a button in the header of the panel asks for.
pub(super) enum FloatingRequest {
    PopOut,
    Dock,
    KeepOnTop,
}
impl gpui::EventEmitter<FloatingRequest> for NativeManagementPanel {}

#[derive(Default)]
pub(crate) struct ManagementWindow {
    choice: FloatingChoice,
    directory: Option<PathBuf>,
    shown: Option<(gpui::AnyWindowHandle, isize)>,
    opening: bool,
    main: Option<isize>,
    main_window: Option<gpui::AnyWindowHandle>,
    /// The program that had the keyboard before.
    before: isize,
    /// Counts the places, so that only the last one is written.
    places: usize,
    anywhere: AnywhereShortcut<system::HotkeyThread>,
    listening: bool,
}

struct FloatingView {
    owner: gpui::WeakEntity<Workbench>,
}

impl Render for FloatingView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let panel = self.owner.upgrade();
        let panel = panel.and_then(|owner| owner.read(cx).management_panel.clone());
        let owner = self.owner.clone();
        div()
            .size_full()
            .key_context("AleraGpuiManagementWindow")
            .bg(rgb(PANEL))
            .on_action(move |_: &ToggleManagementAgent, _, cx| {
                let _ = owner.update(cx, |view, cx| view.close_management_window(cx));
            })
            .children(panel)
    }
}

/// Runs once GPUI is done with what it does now.
fn after_update(cx: &mut Context<Workbench>, action: impl FnOnce() + 'static) {
    cx.spawn(async move |_, _| action()).detach();
}

impl NativeManagementPanel {
    pub(crate) fn is_docked(&self) -> bool {
        self.open && !self.floating
    }

    /// Whether the conversations stand beside the open one.
    pub(super) fn spreads(&self) -> bool {
        self.wide && (self.expanded || self.floating)
    }

    /// The composer gets the keyboard once it is drawn.
    pub(super) fn type_next(&mut self) {
        if self.in_room() {
            self.rooms.focus = true;
        } else {
            self.focus_new_draft = self.selected.clone();
        }
    }

    pub(super) fn floating_buttons(&self, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        if !system::AVAILABLE || self.center || self.hub {
            return Vec::new();
        }
        let mut buttons = Vec::new();
        if self.floating {
            let kept = self.keep_on_top;
            let top = icon_button(
                "management-keep-on-top",
                if kept { UiIcon::Pin } else { UiIcon::PinOff },
                self.t("Keep on Top"),
                kept,
            )
            .on_click(cx.listener(|_, _, _, cx| cx.emit(FloatingRequest::KeepOnTop)));
            let dock = icon_button("management-dock", UiIcon::PanelBottom, self.t("Dock"), false)
                .on_click(cx.listener(|_, _, _, cx| cx.emit(FloatingRequest::Dock)));
            buttons.extend([top.into_any_element(), dock.into_any_element()]);
        } else {
            let out = icon_button(
                "management-pop-out",
                UiIcon::External,
                self.t("Pop Out"),
                false,
            )
            .on_click(cx.listener(|_, _, _, cx| cx.emit(FloatingRequest::PopOut)));
            buttons.push(out.into_any_element());
        }
        buttons
    }
}

impl Workbench {
    /// Once, when the main window is drawn for the first time.
    pub(crate) fn watch_management_windows(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.management_window.main.is_some() {
            return;
        }
        self.management_window.main = system::id_of(window).or(Some(0));
        self.management_window.main_window = Some(window.window_handle());
        cx.observe_window_activation(window, |view, window, cx| {
            if window.is_window_active() {
                view.retry_management_shortcut(cx);
                if let Some(bridge) = view.mcp_ui_bridge.as_mut() {
                    let _ = bridge.came_to_front();
                }
            }
            view.follow_front_window(cx);
        })
        .detach();
        cx.on_app_quit(|view, _| {
            view.management_window.anywhere.set(None);
            async {}
        })
        .detach();
    }

    pub(super) fn follow_management_panel(
        &mut self,
        panel: &Entity<NativeManagementPanel>,
        cx: &mut Context<Self>,
    ) {
        if self.management_window.directory.is_none() {
            let directory = panel.read(cx).dock_place.directory().cloned();
            self.management_window.choice =
                directory.as_deref().map(FloatingChoice::load).unwrap_or_default();
            self.management_window.directory = directory;
        }
        cx.observe(panel, |view, panel, cx| {
            // `Collapse` in its header, or a conversation that moved away.
            if view.management_window.shown.is_some() && !panel.read(cx).open {
                view.close_management_window(cx);
            }
        })
        .detach();
        cx.subscribe(panel, |view, _, event: &FloatingRequest, cx| match event {
            FloatingRequest::PopOut => view.open_management_window(cx),
            FloatingRequest::Dock => view.dock_management_window(cx),
            FloatingRequest::KeepOnTop => view.switch_keep_on_top(cx),
        })
        .detach();
        // Another Host answers now, so the window shows its panel.
        if let Some((window, _)) = self.management_window.shown {
            panel.update(cx, |panel, cx| {
                panel.floating = true;
                panel.toggle(cx);
            });
            cx.defer(move |cx| {
                let _ = window.update(cx, |_, window, _| window.refresh());
            });
        }
    }

    pub(super) fn management_shown(&self, cx: &gpui::App) -> Shown {
        let own = &self.management_window;
        let panel = self.management_panel.as_ref().map(|panel| panel.read(cx));
        Shown {
            window: own.shown.is_some() || own.opening,
            keyboard: own.shown.is_some_and(|(_, id)| system::foreground() == id),
            dock: panel.is_some_and(|panel| panel.is_docked()),
            floats: own.choice.floats && system::AVAILABLE,
        }
    }

    /// False when the panel in the main window is meant.
    pub(super) fn move_management_window(
        &mut self,
        step: PanelMove,
        cx: &mut Context<Self>,
    ) -> bool {
        match step {
            PanelMove::ToggleDock => return false,
            PanelMove::OpenWindow => self.open_management_window(cx),
            PanelMove::RaiseWindow => self.raise_management_window(cx),
            PanelMove::CloseWindow => self.close_management_window(cx),
        }
        true
    }

    fn open_management_window(&mut self, cx: &mut Context<Self>) {
        let own = &self.management_window;
        if !system::AVAILABLE || own.shown.is_some() || own.opening {
            return;
        }
        self.ensure_management_panel(cx);
        let Some(panel) = self.management_panel.clone() else {
            self.model.set_status(management_tr(
                self.settings_menu_locale,
                "Management Agent requires a running Runtime Host",
            ));
            cx.notify();
            return;
        };
        let keep = self.management_window.choice.keep_on_top;
        let docked = panel.read(cx).open;
        let open = panel.update(cx, |panel, cx| {
            if !panel.open {
                panel.toggle(cx);
            }
            panel.floating = panel.open;
            panel.keep_on_top = keep;
            panel.type_next();
            cx.notify();
            panel.open
        });
        cx.notify();
        if !open {
            return;
        }
        self.management_window.opening = true;
        self.management_window.before = system::foreground();
        let owner = cx.entity().downgrade();
        let title = management_tr(self.settings_menu_locale, "Management Agent");
        // Opening draws the window, which reads this Workbench.
        cx.defer(move |cx| {
            let bounds = Bounds::centered(None, size(px(420.), px(720.)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(320.), px(360.))),
                // Shown at its place, never before.
                show: false,
                focus: false,
                ..Default::default()
            };
            let view_owner = owner.clone();
            let mut id = None;
            let opened = gpui_kit::open_window(options, cx, |window, cx| {
                window.set_window_title(&title);
                id = system::id_of(window);
                let closing = view_owner.clone();
                window.on_window_should_close(cx, move |_, cx| {
                    let _ = closing.update(cx, |view, cx| view.management_window_gone(cx));
                    true
                });
                let this = window.window_handle();
                cx.new(|cx| {
                    cx.observe_window_activation(window, |view: &mut FloatingView, _, cx| {
                        let _ = view.owner.update(cx, |view, cx| view.follow_front_window(cx));
                    })
                    .detach();
                    cx.observe_window_bounds(window, |view: &mut FloatingView, _, cx| {
                        let owner = view.owner.clone();
                        cx.defer(move |cx| {
                            let _ = owner.update(cx, |view, cx| view.note_management_place(cx));
                        });
                    })
                    .detach();
                    if let Some(owner) = view_owner.upgrade() {
                        cx.observe_release(&owner, move |_, _, cx| {
                            cx.defer(move |cx| {
                                let _ = this.update(cx, |_, window, _| window.remove_window());
                            });
                        })
                        .detach();
                    }
                    FloatingView { owner: view_owner }
                })
            });
            let handle = opened.ok().map(|(handle, _)| handle.into());
            let _ = owner.update(cx, |view, cx| {
                view.management_window_opened(handle.zip(id), docked, cx);
            });
        });
    }

    fn management_window_opened(
        &mut self,
        shown: Option<(gpui::AnyWindowHandle, isize)>,
        docked: bool,
        cx: &mut Context<Self>,
    ) {
        self.management_window.opening = false;
        let Some((_, id)) = shown else {
            if let Some(panel) = &self.management_panel {
                panel.update(cx, |panel, cx| {
                    panel.floating = false;
                    if !docked && panel.open {
                        panel.toggle(cx);
                    }
                    cx.notify();
                });
            }
            self.model.set_error_status(tr(
                self.settings_menu_locale,
                "The window could not be opened.",
            ));
            cx.notify();
            return;
        };
        self.management_window.shown = shown;
        self.management_window.choice.floats = true;
        self.save_management_window();
        let choice = self.management_window.choice;
        let main = self.management_window.main.and_then(system::place_of);
        after_update(cx, move || {
            system::put(id, opening_place(choice.place, main, &system::screens()));
            system::keep_on_top(id, choice.keep_on_top);
            system::raise(id);
        });
        cx.notify();
    }

    pub(super) fn raise_management_window(&mut self, cx: &mut Context<Self>) {
        let Some((_, id)) = self.management_window.shown else {
            return;
        };
        let foreground = system::foreground();
        if foreground != id {
            self.management_window.before = foreground;
        }
        if let Some(panel) = &self.management_panel {
            panel.update(cx, |panel, cx| {
                panel.type_next();
                cx.notify();
            });
        }
        after_update(cx, move || system::raise(id));
    }

    fn close_management_window(&mut self, cx: &mut Context<Self>) {
        let Some((window, id)) = self.management_window.shown else {
            return;
        };
        let before = self.management_window.before;
        let used = system::foreground() == id;
        self.management_window_gone(cx);
        cx.spawn(async move |_, cx| {
            // While it is still there, so Windows does not choose another one.
            if used {
                system::give_back(before);
            }
            let _ = window.update(cx, |_, window, _| window.remove_window());
        })
        .detach();
    }

    /// Its window closes, and with it the panel.
    fn management_window_gone(&mut self, cx: &mut Context<Self>) {
        let Some((_, id)) = self.management_window.shown.take() else {
            return;
        };
        let place = system::place_of(id);
        self.management_window.choice.place = place.or(self.management_window.choice.place);
        self.save_management_window();
        if let Some(panel) = &self.management_panel {
            panel.update(cx, |panel, cx| {
                panel.floating = false;
                if panel.open {
                    panel.toggle(cx);
                }
                cx.notify();
            });
        }
        cx.notify();
    }

    fn dock_management_window(&mut self, cx: &mut Context<Self>) {
        let Some((window, id)) = self.management_window.shown.take() else {
            return;
        };
        let place = system::place_of(id);
        self.management_window.choice.place = place.or(self.management_window.choice.place);
        self.management_window.choice.floats = false;
        self.save_management_window();
        if let Some(panel) = &self.management_panel {
            panel.update(cx, |panel, cx| {
                panel.floating = false;
                panel.type_next();
                cx.notify();
            });
        }
        let main = self.management_window.main;
        cx.spawn(async move |_, cx| {
            if let Some(main) = main {
                system::raise(main);
            }
            let _ = window.update(cx, |_, window, _| window.remove_window());
        })
        .detach();
        cx.notify();
    }

    fn switch_keep_on_top(&mut self, cx: &mut Context<Self>) {
        let keep = !self.management_window.choice.keep_on_top;
        self.management_window.choice.keep_on_top = keep;
        self.save_management_window();
        if let Some(panel) = &self.management_panel {
            panel.update(cx, |panel, cx| {
                panel.keep_on_top = keep;
                cx.notify();
            });
        }
        if let Some((_, id)) = self.management_window.shown {
            after_update(cx, move || system::keep_on_top(id, keep));
        }
    }

    /// Written once the window rests.
    fn note_management_place(&mut self, cx: &mut Context<Self>) {
        let own = &mut self.management_window;
        let place = own.shown.and_then(|(_, id)| system::place_of(id));
        if place.is_none() || place == own.choice.place {
            return;
        }
        own.choice.place = place;
        own.places += 1;
        let current = own.places;
        cx.spawn(async move |view, cx| {
            cx.background_executor().timer(Duration::from_millis(500)).await;
            let _ = view.update(cx, |view, _| {
                if view.management_window.places == current {
                    view.save_management_window();
                }
            });
        })
        .detach();
    }

    fn save_management_window(&self) {
        let own = &self.management_window;
        if let Some(directory) = &own.directory {
            // Without it the window opens where it does at first.
            let _ = own.choice.save(directory);
        }
    }

    /// Something opens there that the floating window led to.
    pub(super) fn bring_main_window_forward(&self, cx: &mut Context<Self>) {
        let own = &self.management_window;
        if let (Some(_), Some(main)) = (own.shown, own.main) {
            after_update(cx, move || system::raise(main));
        }
    }

    /// Follows the shortcut settings, which both apps share.
    pub(crate) fn apply_management_shortcut(&mut self, cx: &mut Context<Self>) {
        if !system::AVAILABLE {
            return;
        }
        self.renew_management_shortcut();
        let own = &mut self.management_window;
        if !std::mem::replace(&mut own.listening, true) {
            let presses = own.anywhere.keys().presses.clone();
            cx.spawn(async move |view, cx| loop {
                presses.next().await;
                let Ok(main) = view.update(cx, |view, cx| view.take_management_press(cx)) else {
                    break;
                };
                // What the ordinary key does needs the window.
                if let Some(main) = main {
                    let _ = main.update(cx, |_, window, cx| {
                        view.update(cx, |view, cx| view.toggle_management_here(window, cx))
                    });
                }
            })
            .detach();
        }
    }

    /// While a new shortcut is being typed in the settings, the key goes there.
    pub(crate) fn renew_management_shortcut(&mut self) {
        let typed = self.keyboard_recording.is_some();
        let chord = definition(TOGGLE_ANYWHERE)
            .filter(|_| !typed && system::AVAILABLE)
            .and_then(|action| self.keyboard_settings.effective(action, false).into_iter().next());
        self.management_window.anywhere.set(chord);
    }

    pub(crate) fn main_window_handle(&self) -> Option<gpui::AnyWindowHandle> {
        self.management_window.main_window
    }

    /// Whether another program or a window of Alera has the keyboard is only
    /// known once Windows is done.
    fn follow_front_window(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |view, cx| {
            let _ = view.update(cx, |view, _| {
                view.management_window.anywhere.set_in_front(system::in_front());
            });
        })
        .detach();
    }

    /// The main window when the key has to do there what it does in Alera.
    fn take_management_press(&mut self, cx: &mut Context<Self>) -> Option<gpui::AnyWindowHandle> {
        if !system::in_front() {
            self.toggle_management_anywhere(cx);
            return None;
        }
        if self.management_shown(cx).keyboard {
            self.close_management_window(cx);
            return None;
        }
        self.management_window.main_window
    }

    /// From any window of Alera, also from one that was moved out.
    fn toggle_management_here(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_management_shortcut(&ToggleManagementAgent, window, cx);
        if let Some(main) = self.management_window.main {
            if self.management_shown(cx).dock && system::foreground() != main {
                after_update(cx, move || system::raise(main));
            }
        }
    }

    pub(super) fn retry_management_shortcut(&mut self, cx: &mut Context<Self>) {
        if self.management_window.anywhere.retry() {
            cx.notify();
        }
    }

    pub(crate) fn toggle_management_anywhere(&mut self, cx: &mut Context<Self>) {
        let step = self.management_shown(cx).on_key_anywhere();
        self.move_management_window(step, cx);
    }

    /// Why the shortcut does not work although it is set.
    pub(crate) fn management_shortcut_refused(&self) -> Option<&'static str> {
        match self.management_window.anywhere.state() {
            AnywhereState::Taken => Some("Used by another program or the other Alera app."),
            AnywhereState::Unsupported => Some("Windows cannot use this shortcut."),
            AnywhereState::Off | AnywhereState::Working => None,
        }
    }
}
