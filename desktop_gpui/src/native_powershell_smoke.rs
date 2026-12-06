//! Actual native settings button acceptance; isolated store, never starts a PTY.
use super::*;
use crate::native_semantic_navigation_ui::smoke::click_settings_action;

fn require(ok: bool, message: impl Into<String>) -> Result<(), String> {
    if ok {
        Ok(())
    } else {
        Err(message.into())
    }
}
pub(crate) fn diagnostic(view: &Workbench) -> String {
    let state = &view.powershell_ui;
    format!(
        "draft={:?} busy={} status={}",
        state.draft, state.busy, state.status
    )
}
pub(crate) fn advance(
    step: usize,
    entity: &Entity<Workbench>,
    window: &mut Window,
    cx: &mut App,
) -> Result<bool, String> {
    let view = entity.read(cx);
    let root = view.model.root().to_path_buf();
    let expected =
        dunce::canonicalize(std::env::var_os("ALERA_TEST_PWSH").ok_or("ALERA_TEST_PWSH required")?)
            .map_err(|e| e.to_string())?;
    let path = expected.to_str().ok_or("non-Unicode test executable")?;
    let state = &view.powershell_ui;
    let saved = || {
        view.native_settings_store
            .as_ref()
            .ok_or("isolated settings store missing".to_owned())?
            .read()
            .map_err(|e| e.to_string())
    };
    match step {
        0 => {
            require(
                view.runtime_bridge.is_none()
                    && view.session_store.is_none()
                    && view.native_settings_store.is_none(),
                "PowerShell settings fixture not isolated",
            )?;
            let dir = root.join("powershell-settings-smoke");
            std::fs::create_dir(&dir).map_err(|e| e.to_string())?;
            entity.update(cx, |view, cx| {
                view.native_settings_store = Some(NativeSettingsStore::new(&dir));
                view.native_settings.powershell7_executable_path = None;
                view.show_native_settings_section("terminal", cx).unwrap();
                view.settings_menu_search.update(cx, |input, cx| {
                    input.set_query("PowerShell 7 Executable", cx)
                });
                view.show_native_settings_section("terminal", cx).unwrap();
            });
        }
        1 => {
            if !click_settings_action("native-pwsh-configure", entity, window, cx) {
                return Ok(false);
            }
        }
        2 => {
            require(
                state.draft == Some(None) && saved()?.powershell7_executable_path.is_none(),
                "Configure changed the saved path",
            )?;
            if !click_settings_action("native-pwsh-detect", entity, window, cx) {
                return Ok(false);
            }
        }
        3 => {
            if state.busy {
                return Ok(false);
            }
            require(
                Path::new(state.input.read(cx).query()) == expected,
                format!("installed detection mismatch: {}", state.status),
            )?;
            require(
                saved()?.powershell7_executable_path.is_none(),
                "detection changed approved path",
            )?;
            println!("POWERSHELL_WORKBENCH_PASS actual Configure/Detect clicks locate installed pwsh without persisting");
            if !click_settings_action("native-pwsh-save", entity, window, cx) {
                return Ok(false);
            }
        }
        4 => {
            if state.busy {
                return Ok(false);
            }
            require(
                saved()?.powershell7_executable_path.as_deref() == Some(path)
                    && view.native_settings.powershell7_executable_path.as_deref() == Some(path),
                format!("Save path readback: {}", state.status),
            )?;
            println!("POWERSHELL_WORKBENCH_PASS actual Save path persists exact executable");
            if !click_settings_action("native-pwsh-configure", entity, window, cx) {
                return Ok(false);
            }
        }
        5 => {
            require(
                state.draft.as_ref().and_then(|value| value.as_deref()) == Some(path)
                    && [path, "pwsh.exe"].contains(&state.input.read(cx).query()),
                "Configure did not reopen saved path",
            )?;
            if state.input.read(cx).query() != "pwsh.exe" {
                let input = state.input.clone();
                require(
                    input.update(cx, |input, cx| input.set_query("pwsh.exe", cx)),
                    "unable to enter invalid path",
                )?;
                return Ok(false);
            }
            if !click_settings_action("native-pwsh-save", entity, window, cx) {
                return Ok(false);
            }
        }
        6 => {
            if state.busy {
                return Ok(false);
            }
            require(
                state.status.contains("not saved")
                    && saved()?.powershell7_executable_path.as_deref() == Some(path),
                format!("invalid override was not rejected: {}", state.status),
            )?;
            println!("POWERSHELL_WORKBENCH_PASS invalid relative executable rejected, approved path preserved");
            if !click_settings_action("native-pwsh-cancel", entity, window, cx) {
                return Ok(false);
            }
        }
        7 => {
            require(
                state.draft.is_none()
                    && saved()?.powershell7_executable_path.as_deref() == Some(path),
                "Cancel changed settings",
            )?;
            if !click_settings_action("native-pwsh-configure", entity, window, cx) {
                return Ok(false);
            }
        }
        8 => {
            require(
                state.input.read(cx).query() == path,
                "saved path missing after Cancel",
            )?;
            if !click_settings_action("native-pwsh-auto", entity, window, cx) {
                return Ok(false);
            }
        }
        9 => {
            if state.busy {
                return Ok(false);
            }
            require(
                saved()?.powershell7_executable_path.is_none()
                    && view.native_settings.powershell7_executable_path.is_none(),
                "Use automatic did not clear saved path",
            )?;
            println!("POWERSHELL_WORKBENCH_PASS Cancel and Use automatic restore correct state");
            entity.update(cx, |view, cx| {
                view.dismiss_native_settings(window, cx);
                view.native_settings_store = None;
                cx.notify();
            });
        }
        _ => return Err("unexpected PowerShell smoke step".into()),
    }
    Ok(true)
}
