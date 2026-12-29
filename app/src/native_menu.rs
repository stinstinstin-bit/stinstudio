//! macOS menu bar commands use the same guarded project actions as the studio.
//! The normal Cocoa App/Edit/Window/Help roles remain available.
use tauri::{
    menu::{Menu, MenuItem},
    AppHandle, Emitter, Manager,
};

pub(crate) fn install(app: &AppHandle) -> tauri::Result<()> {
    let menu = Menu::default(app)?;
    let items = menu.items()?;
    if let Some(sub) = items.first().and_then(|i| i.as_submenu()) {
        sub.set_text("stinstudio")?;
        let settings = MenuItem::with_id(app, "studio-settings", "Settings…", true, Some("CmdOrCtrl+Comma"))?;
        sub.insert(&settings, 1)?;
        // The default predefined Quit can bypass the webview's unsaved-work
        // confirmation. Route Cmd+Q through the same guarded window close.
        let n = sub.items()?.len();
        if n > 0 {
            sub.remove_at(n - 1)?;
            let quit = MenuItem::with_id(app, "studio-quit", "Quit stinstudio", true, Some("CmdOrCtrl+Q"))?;
            sub.insert(&quit, n - 1)?;
        }
    }
    if let Some(sub) = items.iter().filter_map(|i| i.as_submenu()).find(|s| s.text().ok().as_deref() == Some("File")) {
        // Match the existing in-app keyboard workflow. The New shortcut is
        // Cmd+Shift+N; Cmd+N saves a new version, just like the studio menu.
        for (index, (id, title, shortcut)) in [
            ("studio-new", "New project", "CmdOrCtrl+Shift+N"),
            ("studio-open", "Open…", "CmdOrCtrl+O"),
            ("studio-save", "Save", "CmdOrCtrl+S"),
            ("studio-save-as", "Save as…", "CmdOrCtrl+Shift+S"),
            ("studio-save-version", "Save new version", "CmdOrCtrl+N"),
        ]
        .into_iter()
        .enumerate()
        {
            let item = MenuItem::with_id(app, id, title, true, Some(shortcut))?;
            sub.insert(&item, index)?;
        }
    }
    app.set_menu(menu)?;
    app.on_menu_event(|app, event| {
        let action = match event.id().as_ref() {
            "studio-settings" => "settings",
            "studio-new" => "new",
            "studio-open" => "open",
            "studio-save" => "save",
            "studio-save-as" => "save-as",
            "studio-save-version" => "save-version",
            "studio-quit" => "quit",
            _ => return,
        };
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.emit("native-menu-action", action);
        }
    });
    Ok(())
}
