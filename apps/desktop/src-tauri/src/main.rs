#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Hosts the interface and forwards its requests to the analysis service.

mod commands;

use codeatlas_index::default_cache_dir;
use codeatlas_service::Service;
use commands::State;
use std::sync::Arc;
use tauri::{Emitter, Manager};

fn main() {
    let result = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let handle = app.handle().clone();
            let events = Arc::new(move |event| {
                // Fails only while the window is closing.
                let _ = handle.emit("engine", event);
            });
            app.manage(State::new(Service::new(default_cache_dir(), events)));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::request,
            commands::cancel,
            commands::pick_folder,
            commands::sample_path,
            commands::reveal,
            commands::open_in_editor,
        ])
        .run(tauri::generate_context!());
    if let Err(error) = result {
        eprintln!("error: {error}");
        std::process::exit(1);
    }
}
