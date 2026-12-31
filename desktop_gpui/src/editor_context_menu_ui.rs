//! Right-click menu inside the text. Its actions reach the Workbench through
//! the focused element or the file bar's requests.
use super::editor_file_bar_ui::{CompareFileWithBranch, CompareFileWithLatest, OpenEditorTextActions};
use super::*;
use crate::native_ui_icons::native_menu_icon;
use alera_gpui_desktop::native_i18n::tr;
use gpui_kit::component::{input as kit_input, native_menu::NativeMenu};

/// What the window that owns the editor can do for the active file.
#[derive(Clone, Copy, Debug, Default)]
struct MenuScope {
    /// False in a detached window, which has no Git or results panels.
    workbench: bool,
    language_navigation: bool,
}

struct MenuItem {
    label: &'static str,
    icon: UiIcon,
    enabled: bool,
    action: Box<dyn gpui::Action>,
}

/// Groups in Classic's order. The Kit and legacy surfaces answer different
/// clipboard actions, everything else is shared.
fn menu_groups(host: MenuScope, kit: bool, file: bool, selection: bool, text_actions: bool) -> Vec<Vec<MenuItem>> {
    let item = |label, icon, enabled, action| MenuItem { label, icon, enabled, action };
    let pick = |on_kit: Box<dyn gpui::Action>, on_legacy: Box<dyn gpui::Action>| if kit { on_kit } else { on_legacy };
    let mut groups = vec![vec![
        item("Cut", UiIcon::Cut, selection, pick(Box::new(kit_input::Cut), Box::new(Cut))),
        item("Copy", UiIcon::Copy, selection, pick(Box::new(kit_input::Copy), Box::new(Copy))),
        item("Paste", UiIcon::Paste, true, pick(Box::new(kit_input::Paste), Box::new(Paste))),
        item("Select All", UiIcon::List, true, pick(Box::new(kit_input::SelectAll), Box::new(SelectAll))),
    ]];
    if host.workbench && file {
        groups.push(vec![item("Ask AI", UiIcon::Sparkles, true, Box::new(AskEditorAi))]);
        let mut navigation = Vec::new();
        if host.language_navigation {
            navigation.push(item("Go to Definition", UiIcon::Code, true, Box::new(crate::GoToDefinition)));
            navigation.push(item("Go to Implementation", UiIcon::Code, true, Box::new(crate::GoToImplementation)));
        }
        navigation.push(item("Find References", UiIcon::Search, true, Box::new(crate::FindTextReferences)));
        groups.push(navigation);
        groups.push(vec![
            item("Compare With Latest Git Revision", UiIcon::GitCompare, true, Box::new(CompareFileWithLatest)),
            item("Compare With Branch...", UiIcon::Branch, true, Box::new(CompareFileWithBranch)),
        ]);
    }
    if text_actions {
        groups.push(vec![item("Text Actions", UiIcon::Sparkles, true, Box::new(OpenEditorTextActions))]);
    }
    groups
}

impl NativeEditor {
    pub fn set_language_navigation(&mut self, available: std::rc::Rc<dyn Fn(&Path, &App) -> bool>) {
        self.language_navigation = Some(available);
    }

    pub(super) fn context_menu(&self, kit: bool, mut menu: NativeMenu, cx: &App) -> NativeMenu {
        let Some(document) = self.tabs.document() else { return menu };
        let path = document.path();
        let scope = MenuScope {
            workbench: !self.single_window_tab,
            language_navigation: path.zip(self.language_navigation.as_ref()).is_some_and(|(path, available)| available(path, cx)),
        };
        // The widget's selection is current even before it is published here.
        let selection = match self.kit_editor.as_ref().filter(|_| kit) {
            Some(kit) => !kit.state.read(cx).selected_range().is_empty(),
            None => !document.selection().is_empty(),
        };
        let groups = menu_groups(scope, kit, path.is_some(), selection,
            selection && self.text_actions_available(cx));
        for (index, group) in groups.into_iter().enumerate() {
            if index > 0 {
                menu = menu.separator();
            }
            for item in group {
                menu = menu.menu_with_icon_disabled(
                    tr(self.locale, item.label), native_menu_icon(item.icon, cx), !item.enabled, item.action,
                );
            }
        }
        menu
    }

    /// The Kit places the caret itself; the legacy surface does it here.
    pub(super) fn open_legacy_context_menu(
        &mut self, event: &gpui::MouseDownEvent, window: &mut Window, cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus, cx);
        if self.doc().marked().is_some() {
            return;
        }
        let selection = self.doc().selection();
        if let Some(offset) = self.pointer_index_at(event.position)
            .filter(|offset| selection.is_empty() || !selection.contains(offset))
        {
            let _ = self.doc_mut().set_selection(offset..offset);
        }
        let (owner, position) = (cx.entity(), event.position);
        window.defer(cx, move |window, cx| {
            let menu = owner.read(cx).context_menu(false, NativeMenu::new(), cx);
            menu.show(position, window, cx);
        });
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alera_gpui_desktop::native_i18n::UiLocale;

    fn labels(host: MenuScope, file: bool, text_actions: bool) -> Vec<&'static str> {
        menu_groups(host, true, file, true, text_actions).into_iter().flatten().map(|item| item.label).collect()
    }

    #[test]
    fn menu_offers_only_what_the_window_and_file_support() {
        let main = MenuScope { workbench: true, language_navigation: true, ..Default::default() };
        assert_eq!(labels(main, true, true), [
            "Cut", "Copy", "Paste", "Select All", "Ask AI", "Go to Definition", "Go to Implementation", "Find References",
            "Compare With Latest Git Revision", "Compare With Branch...", "Text Actions",
        ]);
        let basic = ["Cut", "Copy", "Paste", "Select All"];
        assert_eq!(labels(main, false, false), basic, "untitled");
        assert_eq!(labels(MenuScope::default(), true, false), basic, "detached window");
        assert!(!labels(MenuScope { language_navigation: false, ..main }, true, false).contains(&"Go to Definition"));
    }

    #[test]
    fn menu_labels_are_translated() {
        let main = MenuScope { workbench: true, language_navigation: true, ..Default::default() };
        for label in labels(main, true, true) {
            for locale in [UiLocale::TraditionalChinese, UiLocale::SimplifiedChinese, UiLocale::Japanese] {
                assert_ne!(tr(locale, label), label, "{label} / {}", locale.tag());
            }
        }
    }
}
