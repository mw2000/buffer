export interface Feed {
  id: number;
  url: string;
  title: string;
  description: string | null;
  site_url: string | null;
  last_fetched_at: number | null;
  last_error: string | null;
  unread_count: number;
}

export interface FeedItem {
  id: number;
  feed_id: number;
  guid: string;
  title: string | null;
  url: string | null;
  summary: string | null;
  content: string | null;
  published_at: number | null;
  is_read: boolean;
  feed_title: string | null;
}
