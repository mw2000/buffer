<script lang="ts">
  import type { Feed } from '$lib/types';

  interface Props {
    feeds: Feed[];
    selectedFeedId: number | null;
    isRefreshing: boolean;
    onSelectFeed: (id: number | null) => void;
    onAddFeed: () => void;
    onRefresh: () => void;
    onDeleteFeed: (id: number) => void;
  }

  let {
    feeds,
    selectedFeedId,
    isRefreshing,
    onSelectFeed,
    onAddFeed,
    onRefresh,
    onDeleteFeed,
  }: Props = $props();

  let totalUnread = $derived(feeds.reduce((sum, f) => sum + f.unread_count, 0));
</script>

<aside class="sidebar">
  <header class="sidebar-header">
    <h1 class="sidebar-title">Buffer</h1>
    <div class="sidebar-actions">
      <button
        class="icon-btn"
        title="Refresh all feeds"
        disabled={isRefreshing}
        onclick={onRefresh}
      >
        <svg
          class="icon"
          class:spinning={isRefreshing}
          viewBox="0 0 16 16"
          width="15"
          height="15"
          fill="none"
          stroke="currentColor"
          stroke-width="1.5"
          stroke-linecap="round"
          stroke-linejoin="round"
        >
          <path d="M14 8A6 6 0 1 1 8 2" />
          <path d="M8 2l3 0 0 3" />
        </svg>
      </button>
      <button class="icon-btn" title="Add feed" onclick={onAddFeed}>
        <svg
          class="icon"
          viewBox="0 0 16 16"
          width="15"
          height="15"
          fill="none"
          stroke="currentColor"
          stroke-width="1.5"
          stroke-linecap="round"
        >
          <path d="M8 3v10M3 8h10" />
        </svg>
      </button>
    </div>
  </header>

  <nav class="feed-nav">
    <button
      class="feed-item"
      class:active={selectedFeedId === null}
      onclick={() => onSelectFeed(null)}
    >
      <span class="feed-name">All Items</span>
      {#if totalUnread > 0}
        <span class="unread-badge">{totalUnread}</span>
      {/if}
    </button>

    {#if feeds.length > 0}
      <div class="feed-divider"></div>
    {/if}

    {#each feeds as feed (feed.id)}
      <button
        class="feed-item"
        class:active={selectedFeedId === feed.id}
        onclick={() => onSelectFeed(feed.id)}
      >
        <span class="feed-name">{feed.title || feed.url}</span>
        <span class="feed-trailing">
          {#if feed.unread_count > 0}
            <span class="unread-badge">{feed.unread_count}</span>
          {/if}
          <span
            class="delete-btn"
            role="button"
            tabindex="-1"
            title="Remove feed"
            onclick={(e: MouseEvent) => { e.stopPropagation(); onDeleteFeed(feed.id); }}
            onkeydown={(e: KeyboardEvent) => { if (e.key === 'Enter') { e.stopPropagation(); onDeleteFeed(feed.id); } }}
          >
            <svg
              viewBox="0 0 16 16"
              width="12"
              height="12"
              fill="none"
              stroke="currentColor"
              stroke-width="1.5"
              stroke-linecap="round"
            >
              <path d="M4 4l8 8M12 4l-8 8" />
            </svg>
          </span>
        </span>
      </button>
    {/each}

    {#if feeds.length === 0}
      <div class="empty-feeds">
        <p>No feeds yet</p>
        <p class="empty-hint">Press + to add one</p>
      </div>
    {/if}
  </nav>
</aside>

<style>
  .sidebar {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
    background: var(--bg-sidebar);
    border-right: 1px solid var(--border);
    overflow: hidden;
  }

  .sidebar-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: var(--space-4) var(--space-4) var(--space-3);
    flex-shrink: 0;
  }

  .sidebar-title {
    font-family: var(--font-serif);
    font-size: 18px;
    font-weight: 700;
    letter-spacing: -0.02em;
  }

  .sidebar-actions {
    display: flex;
    gap: var(--space-1);
  }

  .icon-btn {
    width: 28px;
    height: 28px;
    display: flex;
    align-items: center;
    justify-content: center;
    border-radius: var(--radius-md);
    color: var(--text-2);
    transition: background var(--transition-fast), color var(--transition-fast);
  }

  .icon-btn:hover {
    background: var(--bg-hover);
    color: var(--text-1);
  }

  .icon-btn:disabled {
    opacity: 0.5;
    cursor: default;
  }

  .icon {
    display: block;
  }

  .spinning {
    animation: spin 0.8s linear infinite;
  }

  .feed-nav {
    flex: 1;
    overflow-y: auto;
    padding: var(--space-1) var(--space-2);
  }

  .feed-item {
    display: flex;
    align-items: center;
    justify-content: space-between;
    width: 100%;
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-md);
    text-align: left;
    gap: var(--space-2);
    cursor: pointer;
    transition: background var(--transition-fast);
  }

  .feed-item:hover {
    background: var(--bg-hover);
  }

  .feed-item.active {
    background: var(--bg-active);
  }

  .feed-name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 13px;
    font-weight: 500;
  }

  .feed-trailing {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    flex-shrink: 0;
  }

  .unread-badge {
    font-size: 11px;
    font-weight: 600;
    min-width: 18px;
    height: 18px;
    padding: 0 5px;
    border-radius: 9px;
    background: var(--accent-soft);
    color: var(--accent);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    line-height: 1;
  }

  .delete-btn {
    width: 20px;
    height: 20px;
    display: flex;
    align-items: center;
    justify-content: center;
    border-radius: var(--radius-sm);
    color: var(--text-3);
    opacity: 0;
    pointer-events: none;
    cursor: pointer;
    transition: opacity var(--transition-fast), color var(--transition-fast), background var(--transition-fast);
  }

  .feed-item:hover .delete-btn {
    opacity: 0.6;
    pointer-events: auto;
  }

  .delete-btn:hover {
    opacity: 1 !important;
    color: var(--danger);
    background: var(--danger-soft);
  }

  .feed-divider {
    height: 1px;
    background: var(--border-subtle);
    margin: var(--space-2) var(--space-3);
  }

  .empty-feeds {
    padding: var(--space-8) var(--space-4);
    text-align: center;
    color: var(--text-3);
  }

  .empty-feeds p {
    font-family: var(--font-serif);
    font-style: italic;
    font-size: 14px;
  }

  .empty-hint {
    font-family: var(--font-sans) !important;
    font-style: normal !important;
    font-size: 12px !important;
    margin-top: var(--space-2);
  }
</style>
