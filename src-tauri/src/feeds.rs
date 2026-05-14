use crate::error::{AppError, AppResult};
use crate::models::FeedItem;

pub struct ParsedFeed {
    pub title: String,
    pub description: Option<String>,
    pub site_url: Option<String>,
    pub items: Vec<FeedItem>,
}

pub async fn fetch_and_parse(url: &str) -> AppResult<ParsedFeed> {
    let response = reqwest::get(url).await?;
    let bytes = response.bytes().await?;

    let feed = feed_rs::parser::parse(bytes.as_ref())
        .map_err(|e| AppError::Parse(e.to_string()))?;

    let title = feed
        .title
        .map(|t| t.content)
        .unwrap_or_else(|| "Untitled Feed".to_string());

    let description = feed.description.map(|d| d.content);
    let site_url = feed.links.first().map(|l| l.href.clone());

    let items: Vec<FeedItem> = feed
        .entries
        .into_iter()
        .map(|entry| {
            let guid = entry.id.clone();
            let entry_title = entry.title.map(|t| t.content);
            let entry_url = entry.links.first().map(|l| l.href.clone());
            let summary = entry.summary.map(|s| sanitize_html(&s.content));
            let content: Option<String> = entry
                .content
                .and_then(|c| c.body.map(|b| sanitize_html(&b)));
            let published_at: Option<i64> = entry
                .published
                .or(entry.updated)
                .map(|dt| dt.timestamp());

            FeedItem {
                id: 0,
                feed_id: 0,
                guid,
                title: entry_title,
                url: entry_url,
                summary,
                content,
                published_at,
                is_read: false,
                feed_title: None,
            }
        })
        .collect();

    Ok(ParsedFeed {
        title,
        description,
        site_url,
        items,
    })
}

fn sanitize_html(html: &str) -> String {
    ammonia::clean(html)
}
