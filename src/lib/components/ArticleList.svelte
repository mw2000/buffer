<script lang="ts">
  import type { FeedItem } from '$lib/types';

  interface Props {
    entries: FeedItem[];
    selectedEntryId: number | null;
    isLoading: boolean;
    title: string;
    onSelectEntry: (entry: FeedItem) => void;
  }

  let { entries, selectedEntryId, isLoading, title, onSelectEntry }: Props = $props();

  function formatTime(timestamp: number | null): string {
    if (timestamp === null) return '';
    const seconds = Date.now() / 1000;
    const diff = seconds - timestamp;
    if (diff < 60) return 'now';
    if (diff < 3600) return `${Math.floor(diff / 60)}m`;
    if (diff < 86400) return `${Math.floor(diff / 3600)}h`;
    if (diff < 604800) return `${Math.floor(diff / 86400)}d`;
    return new Date(timestamp * 1000).toLocaleDateString('en-US', {
      month: 'short',
      day: 'numeric',
    });
  }

  function stripHtml(html: string | null): string {
    if (!html) return '';
    return html.replace(/<[^>]*>/g, '').replace(/\s+/g, ' ').trim();
  }

  function preview(item: FeedItem): string {
    const text = stripHtml(item.summary ?? item.content);
    if (text.length > 120) return text.substring(0, 120) + '…';
    return text;
  }
</script>

<section class="article-list">
  <header class="list-header">
    <h2 class="list-title">{title}</h2>
    <span class="list-count">{entries.length}</span>
  </header>

  <div class="list-scroll">
    {#if isLoading}
      <div class="list-loading">
        <span class="loading-dot"></span>
        <span class="loading-dot"></span>
        <span class="loading-dot"></span>
      </div>
    {:else if entries.length === 0}
      <div class="list-empty">
        <p>No articles yet</p>
      </div>
    {:else}
      {#each entries as entry (entry.id)}
        <button
          class="entry-item"
          class:active={selectedEntryId === entry.id}
          class:unread={!entry.is_read}
          onclick={() => onSelectEntry(entry)}
        >
          <div class="entry-meta">
            {#if !entry.is_read}
              <span class="unread-dot"></span>
            {/if}
            {#if entry.feed_title}
              <span class="entry-source">{entry.feed_title}</span>
            {/if}
            {#if entry.feed_title && entry.published_at}
              <span class="meta-sep">·</span>
            {/if}
            {#if entry.published_at}
              <span class="entry-time">{formatTime(entry.published_at)}</span>
            {/if}
          </div>
          <div class="entry-title">{entry.title || 'Untitled'}</div>
          {#if preview(entry)}
            <div class="entry-preview">{preview(entry)}</div>
          {/if}
        </button>
      {/each}
    {/if}
  </div>
</section>

<style>
  .article-list {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
    background: var(--bg-panel);
    border-right: 1px solid var(--border);
    overflow: hidden;
  }

  .list-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: var(--space-4) var(--space-4) var(--space-3);
    border-bottom: 1px solid var(--border-subtle);
    flex-shrink: 0;
  }

  .list-title {
    font-size: 13px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--text-2);
  }

  .list-count {
    font-size: 11px;
    color: var(--text-3);
    font-weight: 500;
  }

  .list-scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
  }

  .entry-item {
    display: block;
    width: 100%;
    text-align: left;
    padding: var(--space-3) var(--space-4);
    border-bottom: 1px solid var(--border-subtle);
    transition: background var(--transition-fast);
  }

  .entry-item:hover {
    background: var(--bg-hover);
  }

  .entry-item.active {
    background: var(--bg-active);
  }

  .entry-meta {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    margin-bottom: var(--space-1);
  }

  .unread-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--accent);
    flex-shrink: 0;
  }

  .entry-source,
  .entry-time,
  .meta-sep {
    font-size: 11px;
    color: var(--text-3);
    font-weight: 500;
  }

  .entry-source {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    max-width: 180px;
  }

  .entry-title {
    font-size: 14px;
    font-weight: 400;
    color: var(--text-2);
    line-height: 1.35;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }

  .entry-item.unread .entry-title {
    font-weight: 600;
    color: var(--text-1);
  }

  .entry-preview {
    font-size: 12px;
    color: var(--text-3);
    line-height: 1.4;
    margin-top: var(--space-1);
    display: -webkit-box;
    -webkit-line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }

  .list-loading {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: var(--space-2);
    padding: var(--space-12) 0;
  }

  .loading-dot {
    width: 5px;
    height: 5px;
    border-radius: 50%;
    background: var(--text-3);
    animation: pulse 1.4s ease-in-out infinite;
  }

  .loading-dot:nth-child(2) {
    animation-delay: 0.15s;
  }

  .loading-dot:nth-child(3) {
    animation-delay: 0.3s;
  }

  .list-empty {
    padding: var(--space-12) var(--space-4);
    text-align: center;
  }

  .list-empty p {
    font-family: var(--font-serif);
    font-style: italic;
    color: var(--text-3);
    font-size: 14px;
  }
</style>
