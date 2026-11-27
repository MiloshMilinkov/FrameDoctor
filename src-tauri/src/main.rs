/*
 * FrameDoctor
 * Copyright (c) 2026 Miloš Milinkov. All rights reserved.
 * Proprietary and confidential. Use, copying, modification or distribution
 * without written permission is prohibited. See the LICENSE file.
 */
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod tray;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    // Elevated one-shot operations run before Tauri and the single-instance plugin.
    if args.get(1).is_some_and(|a| a == "--elevated") {
        std::process::exit(2);
    }
    let start_in_tray = args.iter().any(|a| a == "--tray");

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            tray::open_main_window(app);
        }))
        .setup(move |app| {
            tray::setup(app.handle())?;
            if !start_in_tray {
                tray::open_main_window(app.handle());
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("failed to build FrameDoctor")
        .run(|_app, event| {
            // Closing the window destroys the webview; the tray keeps the app alive.
            // An explicit exit (tray Quit) carries an exit code and is allowed.
            if let tauri::RunEvent::ExitRequested { api, code, .. } = event
                && code.is_none()
            {
                api.prevent_exit();
            }
        });
}
