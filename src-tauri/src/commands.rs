use std::sync::Mutex;

use rusqlite::Connection;
use tauri::State;

use crate::db;
use crate::error::AppResult;
use crate::feeds;
use crate::models::{Feed, FeedItem};

pub struct AppState {
    pub db: Mutex<Connection>,
}

#[tauri::command]
pub async fn add_feed(url: String, state: State<'_, AppState>) -> AppResult<Feed> {
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return Err(crate::error::AppError::InvalidUrl(url));
    }

    let parsed = feeds::fetch_and_parse(&url).await?;

    let conn = state.db.lock().unwrap();
    let feed = db::insert_feed(
        &conn,
        &url,
        &parsed.title,
        parsed.description.as_deref(),
        parsed.site_url.as_deref(),
    )?;
    db::upsert_entries(&conn, feed.id, &parsed.items)?;
    db::update_feed_fetched(&conn, feed.id, None)?;

    let feeds = db::get_feeds(&conn)?;
    Ok(feeds.into_iter().find(|f| f.id == feed.id).unwrap())
}

#[tauri::command]
pub async fn remove_feed(feed_id: i64, state: State<'_, AppState>) -> AppResult<()> {
    let conn = state.db.lock().unwrap();
    db::remove_feed(&conn, feed_id)
}

#[tauri::command]
pub async fn get_feeds(state: State<'_, AppState>) -> AppResult<Vec<Feed>> {
    let conn = state.db.lock().unwrap();
    db::get_feeds(&conn)
}

#[tauri::command]
pub async fn refresh_feed(feed_id: i64, state: State<'_, AppState>) -> AppResult<Feed> {
    let url = {
        let conn = state.db.lock().unwrap();
        let feeds = db::get_feeds(&conn)?;
        feeds
            .into_iter()
            .find(|f| f.id == feed_id)
            .map(|f| f.url)
            .ok_or_else(|| crate::error::AppError::Parse("Feed not found".to_string()))?
    };

    let result = feeds::fetch_and_parse(&url).await;

    let conn = state.db.lock().unwrap();
    match result {
        Ok(parsed) => {
            db::upsert_entries(&conn, feed_id, &parsed.items)?;
            db::update_feed_fetched(&conn, feed_id, None)?;
        }
        Err(e) => {
            db::update_feed_fetched(&conn, feed_id, Some(&e.to_string()))?;
            return Err(e);
        }
    }

    let feeds = db::get_feeds(&conn)?;
    Ok(feeds.into_iter().find(|f| f.id == feed_id).unwrap())
}

#[tauri::command]
pub async fn refresh_all(state: State<'_, AppState>) -> AppResult<Vec<Feed>> {
    let feed_list = {
        let conn = state.db.lock().unwrap();
        db::get_feeds(&conn)?
    };

    for feed in &feed_list {
        let result = feeds::fetch_and_parse(&feed.url).await;
        let conn = state.db.lock().unwrap();
        match result {
            Ok(parsed) => {
                let _ = db::upsert_entries(&conn, feed.id, &parsed.items);
                let _ = db::update_feed_fetched(&conn, feed.id, None);
            }
            Err(e) => {
                let _ = db::update_feed_fetched(&conn, feed.id, Some(&e.to_string()));
            }
        }
    }

    let conn = state.db.lock().unwrap();
    db::get_feeds(&conn)
}

#[tauri::command]
pub async fn get_entries(
    feed_id: Option<i64>,
    state: State<'_, AppState>,
) -> AppResult<Vec<FeedItem>> {
    let conn = state.db.lock().unwrap();
    db::get_entries(&conn, feed_id)
}

#[tauri::command]
pub async fn mark_read(entry_id: i64, state: State<'_, AppState>) -> AppResult<()> {
    let conn = state.db.lock().unwrap();
    db::mark_read(&conn, entry_id)
}

#[tauri::command]
pub async fn mark_unread(entry_id: i64, state: State<'_, AppState>) -> AppResult<()> {
    let conn = state.db.lock().unwrap();
    db::mark_unread(&conn, entry_id)
}
