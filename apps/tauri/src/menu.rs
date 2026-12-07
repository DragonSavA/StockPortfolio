use std::collections::HashMap;
use std::sync::OnceLock;
#[cfg(not(target_os = "linux"))]
use tauri::menu::PredefinedMenuItem;
use tauri::menu::{Menu, MenuBuilder, MenuItemBuilder, SubmenuBuilder};
use tauri::{AppHandle, Emitter, Manager, Runtime};
use tauri_plugin_dialog::DialogExt;

#[derive(serde::Deserialize)]
struct MenuLabels {
    app: String,
    edit: String,
    view: String,
    help: String,
    settings: String,
    quit: String,
    #[cfg(target_os = "macos")]
    hide: String,
    #[cfg(target_os = "macos")]
    hide_others: String,
    #[cfg(target_os = "macos")]
    show_all: String,
    undo: String,
    redo: String,
    cut: String,
    copy: String,
    paste: String,
    select_all: String,
    fullscreen: String,
    check_update: String,
    about: String,
    no_update_title: String,
    no_update: String,
    update_failed: String,
}

fn labels(language: &str) -> &'static MenuLabels {
    static LABELS: OnceLock<HashMap<String, MenuLabels>> = OnceLock::new();
    let all = LABELS.get_or_init(|| {
        serde_json::from_str(include_str!("menu-labels.json"))
            .expect("compiled-in native menu translations must be valid")
    });
    all.get(language).unwrap_or(&all["en"])
}

pub fn apply_menu<R: Runtime>(
    app: &AppHandle<R>,
    menu_bar_visible: bool,
    language: &str,
) -> Result<(), tauri::Error> {
    // macOS needs its menu for standard editing and application shortcuts.
    if menu_bar_visible || cfg!(target_os = "macos") {
        app.set_menu(create_menu(app, labels(language))?)?;
    } else {
        app.remove_menu()?;
    }
    Ok(())
}

fn create_menu<R: Runtime>(app: &AppHandle<R>, text: &MenuLabels) -> Result<Menu<R>, tauri::Error> {
    let app_menu = SubmenuBuilder::new(app, text.app.as_str())
        .item(&MenuItemBuilder::with_id("open_settings", text.settings.as_str()).build(app)?)
        .separator();
    // Only macOS gets the predefined Hide, Hide Others and Show All. On Windows,
    // muda 0.20 shows Hide Others and Show All disabled, and Hide hides the
    // window with nothing to show it again. On GTK 3 it shows all three
    // disabled, along with Quit, Undo and Redo, which Linux handles in
    // handle_menu_event.
    #[cfg(target_os = "macos")]
    let app_menu = app_menu
        .item(&PredefinedMenuItem::hide(app, Some(text.hide.as_str()))?)
        .item(&PredefinedMenuItem::hide_others(
            app,
            Some(text.hide_others.as_str()),
        )?)
        .item(&PredefinedMenuItem::show_all(
            app,
            Some(text.show_all.as_str()),
        )?)
        .separator();
    #[cfg(target_os = "linux")]
    let app_menu = app_menu.item(&MenuItemBuilder::with_id("quit", text.quit.as_str()).build(app)?);
    #[cfg(not(target_os = "linux"))]
    let app_menu = app_menu.item(&PredefinedMenuItem::quit(app, Some(text.quit.as_str()))?);
    let app_menu = app_menu.build()?;

    let edit_menu = SubmenuBuilder::new(app, text.edit.as_str());
    // On GTK 3, muda 0.20's predefined Cut, Copy, Paste and Select All only work
    // through libxdo, which isn't enabled, so Linux handles them in
    // handle_menu_event too. They get no accelerators: WebKitGTK and the data
    // grid's keydown handler already handle those keys, and an accelerator
    // would take them first.
    #[cfg(target_os = "linux")]
    let edit_menu = edit_menu
        .item(
            &MenuItemBuilder::with_id("Undo", text.undo.as_str())
                .accelerator("Ctrl+Z")
                .build(app)?,
        )
        .item(
            &MenuItemBuilder::with_id("Redo", text.redo.as_str())
                .accelerator("Ctrl+Shift+Z")
                .build(app)?,
        )
        .separator()
        .item(&MenuItemBuilder::with_id("Cut", text.cut.as_str()).build(app)?)
        .item(&MenuItemBuilder::with_id("Copy", text.copy.as_str()).build(app)?)
        .item(&MenuItemBuilder::with_id("Paste", text.paste.as_str()).build(app)?)
        .item(&MenuItemBuilder::with_id("SelectAll", text.select_all.as_str()).build(app)?);
    #[cfg(not(target_os = "linux"))]
    let edit_menu = edit_menu
        .item(&PredefinedMenuItem::undo(app, Some(text.undo.as_str()))?)
        .item(&PredefinedMenuItem::redo(app, Some(text.redo.as_str()))?)
        .separator()
        .item(&PredefinedMenuItem::cut(app, Some(text.cut.as_str()))?)
        .item(&PredefinedMenuItem::copy(app, Some(text.copy.as_str()))?)
        .item(&PredefinedMenuItem::paste(app, Some(text.paste.as_str()))?)
        .item(&PredefinedMenuItem::select_all(
            app,
            Some(text.select_all.as_str()),
        )?);
    let edit_menu = edit_menu.build()?;

    let view_menu = SubmenuBuilder::new(app, text.view.as_str())
        .item(
            &MenuItemBuilder::with_id("toggle_fullscreen", text.fullscreen.as_str())
                .accelerator("F11")
                .build(app)?,
        )
        .build()?;

    let help_menu = SubmenuBuilder::new(app, text.help.as_str())
        .item(&MenuItemBuilder::with_id("check_for_update", text.check_update.as_str()).build(app)?)
        .separator()
        .item(&MenuItemBuilder::with_id("show_about_dialog", text.about.as_str()).build(app)?)
        .build()?;

    let menu = MenuBuilder::new(app)
        .item(&app_menu)
        .item(&edit_menu)
        .item(&view_menu)
        .item(&help_menu)
        .build()?;

    Ok(menu)
}

pub fn handle_menu_event(app: &AppHandle, event_id: &str) {
    match event_id {
        "open_settings" => {
            if let Some(window) = app.get_webview_window("main") {
                let payload = serde_json::json!({ "route": "/settings/general" });
                let _ = window.emit("navigate-to-route", payload);
            }
        }
        // Linux only (see create_menu). exit(0) still runs the RunEvent::Exit
        // cleanup in lib.rs.
        #[cfg(target_os = "linux")]
        "quit" => app.exit(0),
        // On Linux the Edit menu's IDs are WebKitGTK editing commands, which,
        // unlike document.execCommand run through eval, can also paste.
        #[cfg(target_os = "linux")]
        "Undo" | "Redo" | "Cut" | "Copy" | "Paste" | "SelectAll" => {
            if let Some(window) = app.get_webview_window("main") {
                let command = event_id.to_owned();
                let _ = window.with_webview(move |webview| {
                    use webkit2gtk::WebViewExt;
                    webview.inner().execute_editing_command(&command);
                });
            }
        }
        "toggle_fullscreen" => {
            if let Some(window) = app.get_webview_window("main") {
                if let Ok(is_fullscreen) = window.is_fullscreen() {
                    let _ = window.set_fullscreen(!is_fullscreen);
                } else {
                    // if getting fullscreen state fails just try toggling
                    let _ = window.set_fullscreen(false);
                }
            }
        }
        "check_for_update" => {
            let text = app
                .try_state::<crate::profiles::NativeProfiles>()
                .and_then(|profiles| profiles.try_context())
                .and_then(|context| context.settings_service().get_settings().ok())
                .map_or_else(|| labels("en"), |settings| labels(&settings.language));
            let app_handle = app.clone();
            tauri::async_runtime::spawn(async move {
                match crate::updater::check_for_update(app_handle.clone()).await {
                    Ok(Some(update_info)) => {
                        // Update available - emit event for frontend to show dialog
                        let _ = app_handle.emit("app:update-available", &update_info);
                    }
                    Ok(None) => {
                        // Already up-to-date - show native dialog
                        app_handle
                            .dialog()
                            .message(text.no_update.as_str())
                            .title(text.no_update_title.as_str())
                            .show(|_| {});
                    }
                    Err(e) => {
                        // Error - show native dialog
                        app_handle
                            .dialog()
                            .message(native_dialog_text(&e.to_string()))
                            .title(text.update_failed.as_str())
                            .show(|_| {});
                    }
                }
            });
        }
        "show_about_dialog" => {
            if let Some(window) = app.get_webview_window("main") {
                let payload = serde_json::json!({ "route": "/settings/about" });
                let _ = window.emit("navigate-to-route", payload);
            }
        }
        _ => {}
    }
}

/// rfd's GTK backend passes dialog text to GTK as a printf format string
/// (PolyMeilex/rfd#343), so a literal `%` (in an error message, say) must be
/// doubled there. Remove this once tauri-plugin-dialog uses an rfd with
/// that fixed, or the doubled `%%` will show.
fn native_dialog_text(text: &str) -> String {
    if cfg!(target_os = "linux") {
        text.replace('%', "%%")
    } else {
        text.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_dialog_text_keeps_percent_signs_literal() {
        let expected = if cfg!(target_os = "linux") {
            "Run %%s or 100%% with apt."
        } else {
            "Run %s or 100% with apt."
        };
        assert_eq!(native_dialog_text("Run %s or 100% with apt."), expected);
    }
}
