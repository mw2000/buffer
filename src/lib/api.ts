import { invoke } from '@tauri-apps/api/core';
import type { Feed, FeedItem } from './types';

export function addFeed(url: string): Promise<Feed> {
  return invoke('add_feed', { url });
}

export function removeFeed(feedId: number): Promise<void> {
  return invoke('remove_feed', { feedId });
}

export function getFeeds(): Promise<Feed[]> {
  return invoke('get_feeds');
}

export function refreshFeed(feedId: number): Promise<Feed> {
  return invoke('refresh_feed', { feedId });
}

export function refreshAll(): Promise<Feed[]> {
  return invoke('refresh_all');
}

export function getEntries(feedId: number | null): Promise<FeedItem[]> {
  return invoke('get_entries', { feedId });
}

export function markRead(entryId: number): Promise<void> {
  return invoke('mark_read', { entryId });
}

export function markUnread(entryId: number): Promise<void> {
  return invoke('mark_unread', { entryId });
}
