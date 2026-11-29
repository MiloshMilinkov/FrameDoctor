/*
 * FrameDoctor
 * Copyright (c) 2026 Miloš Milinkov. All rights reserved.
 * Proprietary and confidential. Use, copying, modification or distribution
 * without written permission is prohibited. See the LICENSE file.
 */
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod autostart;
mod commands;
mod session_manager;
mod state;
mod tray;

use tauri::Manager;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    // Elevated one-shot operations run before Tauri and the single-instance plugin.
    if let Some(code) = framedoctor_winsys::elevate::handle_elevated_args(&args) {
        std::process::exit(code);
    }
    if args.get(1).is_some_and(|a| a == "--probe-gpus") {
        std::process::exit(framedoctor_winsys::gpu::probe_gpus_main());
    }
    let start_in_tray = args.iter().any(|a| a == "--tray");

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            tray::open_main_window(app);
        }))
        .manage(state::AppState::load())
        .invoke_handler(tauri::generate_handler![
            commands::run_health_check,
            commands::apply_fix,
            commands::list_changes,
            commands::undo_change,
            commands::get_settings,
            commands::save_settings,
            commands::list_games,
            commands::running_apps,
            commands::session_status,
            commands::end_session,
            commands::recording_status,
            commands::start_recording,
            commands::stop_recording,
            commands::recording_permission,
            commands::allow_recording,
            commands::list_sessions,
            commands::load_session,
            commands::take_notices,
            commands::autostart_status,
        ])
        .setup(move |app| {
            tray::setup(app.handle())?;
            autostart::repair(app.handle());
            session_manager::start(app.handle());
            if !start_in_tray {
                tray::open_main_window(app.handle());
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("failed to build FrameDoctor")
        .run(|app, event| match event {
            // Closing the window destroys the webview; the tray keeps the app alive.
            // An explicit exit (tray Quit) carries an exit code and is allowed.
            tauri::RunEvent::ExitRequested { api, code, .. } if code.is_none() => api.prevent_exit(),
            tauri::RunEvent::Exit => {
                // Quit during a game: put everything back first.
                session_manager::end_session(app);
                if let Some(w) = app.state::<state::AppState>().watcher.lock().unwrap().take() {
                    w.stop();
                }
            }
            _ => {}
        });
}
