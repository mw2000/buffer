mod commands;
mod db;
mod error;
mod feeds;
mod models;

use commands::AppState;
use std::sync::Mutex;
use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&data_dir)?;

            let db_path = data_dir.join("buffer.db");
            let conn = rusqlite::Connection::open(db_path)?;
            db::init(&conn)?;

            app.manage(AppState {
                db: Mutex::new(conn),
            });

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::add_feed,
            commands::remove_feed,
            commands::get_feeds,
            commands::refresh_feed,
            commands::refresh_all,
            commands::get_entries,
            commands::mark_read,
            commands::mark_unread,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
