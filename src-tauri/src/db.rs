use rusqlite::{params, Connection};

use crate::error::{AppError, AppResult};
use crate::models::{Feed, FeedItem};

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS feeds (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    url TEXT NOT NULL UNIQUE,
    title TEXT NOT NULL DEFAULT 'Untitled',
    description TEXT,
    site_url TEXT,
    last_fetched_at INTEGER,
    last_error TEXT,
    created_at INTEGER NOT NULL DEFAULT (unixepoch())
);

CREATE TABLE IF NOT EXISTS entries (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    feed_id INTEGER NOT NULL REFERENCES feeds(id) ON DELETE CASCADE,
    guid TEXT NOT NULL,
    title TEXT,
    url TEXT,
    summary TEXT,
    content TEXT,
    published_at INTEGER,
    is_read INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL DEFAULT (unixepoch()),
    UNIQUE(feed_id, guid)
);
";

pub fn init(conn: &Connection) -> AppResult<()> {
    conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON;")?;
    conn.execute_batch(SCHEMA)?;
    Ok(())
}

pub fn insert_feed(
    conn: &Connection,
    url: &str,
    title: &str,
    description: Option<&str>,
    site_url: Option<&str>,
) -> AppResult<Feed> {
    conn.execute(
        "INSERT INTO feeds (url, title, description, site_url) VALUES (?1, ?2, ?3, ?4)",
        params![url, title, description, site_url],
    )
    .map_err(|e| {
        if let rusqlite::Error::SqliteFailure(ref err, _) = e {
            if err.code == rusqlite::ErrorCode::ConstraintViolation {
                return AppError::DuplicateFeed(url.to_string());
            }
        }
        AppError::Database(e)
    })?;

    let id = conn.last_insert_rowid();
    Ok(Feed {
        id,
        url: url.to_string(),
        title: title.to_string(),
        description: description.map(String::from),
        site_url: site_url.map(String::from),
        last_fetched_at: None,
        last_error: None,
        unread_count: 0,
    })
}

pub fn remove_feed(conn: &Connection, feed_id: i64) -> AppResult<()> {
    conn.execute("DELETE FROM feeds WHERE id = ?1", params![feed_id])?;
    Ok(())
}

pub fn get_feeds(conn: &Connection) -> AppResult<Vec<Feed>> {
    let mut stmt = conn.prepare(
        "SELECT f.id, f.url, f.title, f.description, f.site_url, f.last_fetched_at, f.last_error,
                COALESCE((SELECT COUNT(*) FROM entries e WHERE e.feed_id = f.id AND e.is_read = 0), 0)
         FROM feeds f
         ORDER BY f.title COLLATE NOCASE",
    )?;

    let feeds = stmt
        .query_map([], |row| {
            Ok(Feed {
                id: row.get(0)?,
                url: row.get(1)?,
                title: row.get(2)?,
                description: row.get(3)?,
                site_url: row.get(4)?,
                last_fetched_at: row.get(5)?,
                last_error: row.get(6)?,
                unread_count: row.get(7)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    Ok(feeds)
}

fn map_entry_row(row: &rusqlite::Row) -> rusqlite::Result<FeedItem> {
    Ok(FeedItem {
        id: row.get(0)?,
        feed_id: row.get(1)?,
        guid: row.get(2)?,
        title: row.get(3)?,
        url: row.get(4)?,
        summary: row.get(5)?,
        content: row.get(6)?,
        published_at: row.get(7)?,
        is_read: row.get::<_, i32>(8)? != 0,
        feed_title: row.get(9)?,
    })
}

pub fn get_entries(conn: &Connection, feed_id: Option<i64>) -> AppResult<Vec<FeedItem>> {
    let entries = match feed_id {
        Some(fid) => {
            let mut stmt = conn.prepare(
                "SELECT e.id, e.feed_id, e.guid, e.title, e.url, e.summary, e.content,
                        e.published_at, e.is_read, f.title
                 FROM entries e
                 JOIN feeds f ON e.feed_id = f.id
                 WHERE e.feed_id = ?1
                 ORDER BY COALESCE(e.published_at, e.created_at) DESC
                 LIMIT 200",
            )?;
            let rows = stmt
                .query_map(params![fid], map_entry_row)?
                .collect::<Result<Vec<_>, _>>()?;
            rows
        }
        None => {
            let mut stmt = conn.prepare(
                "SELECT e.id, e.feed_id, e.guid, e.title, e.url, e.summary, e.content,
                        e.published_at, e.is_read, f.title
                 FROM entries e
                 JOIN feeds f ON e.feed_id = f.id
                 ORDER BY COALESCE(e.published_at, e.created_at) DESC
                 LIMIT 200",
            )?;
            let rows = stmt
                .query_map([], map_entry_row)?
                .collect::<Result<Vec<_>, _>>()?;
            rows
        }
    };

    Ok(entries)
}

pub fn upsert_entries(conn: &Connection, feed_id: i64, items: &[FeedItem]) -> AppResult<()> {
    let mut stmt = conn.prepare(
        "INSERT INTO entries (feed_id, guid, title, url, summary, content, published_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT(feed_id, guid) DO UPDATE SET
            title = excluded.title,
            url = excluded.url,
            summary = excluded.summary,
            content = excluded.content,
            published_at = excluded.published_at",
    )?;

    for item in items {
        stmt.execute(params![
            feed_id,
            item.guid,
            item.title,
            item.url,
            item.summary,
            item.content,
            item.published_at,
        ])?;
    }

    Ok(())
}

pub fn update_feed_fetched(
    conn: &Connection,
    feed_id: i64,
    error: Option<&str>,
) -> AppResult<()> {
    let now = chrono::Utc::now().timestamp();
    conn.execute(
        "UPDATE feeds SET last_fetched_at = ?1, last_error = ?2 WHERE id = ?3",
        params![now, error, feed_id],
    )?;
    Ok(())
}

pub fn mark_read(conn: &Connection, entry_id: i64) -> AppResult<()> {
    conn.execute(
        "UPDATE entries SET is_read = 1 WHERE id = ?1",
        params![entry_id],
    )?;
    Ok(())
}

pub fn mark_unread(conn: &Connection, entry_id: i64) -> AppResult<()> {
    conn.execute(
        "UPDATE entries SET is_read = 0 WHERE id = ?1",
        params![entry_id],
    )?;
    Ok(())
}
