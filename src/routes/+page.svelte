<script lang="ts">
  import { onMount } from 'svelte';
  import { openUrl } from '@tauri-apps/plugin-opener';
  import type { Feed, FeedItem } from '$lib/types';
  import * as api from '$lib/api';
  import Sidebar from '$lib/components/Sidebar.svelte';
  import ArticleList from '$lib/components/ArticleList.svelte';
  import ArticleDetail from '$lib/components/ArticleDetail.svelte';
  import AddFeedModal from '$lib/components/AddFeedModal.svelte';

  let feeds = $state<Feed[]>([]);
  let entries = $state<FeedItem[]>([]);
  let selectedFeedId = $state<number | null>(null);
  let selectedEntryId = $state<number | null>(null);
  let isRefreshing = $state(false);
  let isLoadingEntries = $state(false);
  let showAddModal = $state(false);
  let loadError = $state<string | null>(null);

  let selectedArticle = $derived(
    selectedEntryId !== null
      ? entries.find((e) => e.id === selectedEntryId) ?? null
      : null,
  );

  let listTitle = $derived(
    selectedFeedId === null
      ? 'All Items'
      : feeds.find((f) => f.id === selectedFeedId)?.title ?? 'Feed',
  );

  async function loadFeeds() {
    try {
      feeds = await api.getFeeds();
    } catch (err: unknown) {
      loadError = err instanceof Error ? err.message : String(err);
    }
  }

  async function loadEntries(feedId: number | null) {
    isLoadingEntries = true;
    try {
      entries = await api.getEntries(feedId);
      if (selectedEntryId !== null && !entries.some((e) => e.id === selectedEntryId)) {
        selectedEntryId = null;
      }
    } catch (err: unknown) {
      loadError = err instanceof Error ? err.message : String(err);
    } finally {
      isLoadingEntries = false;
    }
  }

  async function handleSelectFeed(feedId: number | null) {
    selectedFeedId = feedId;
    selectedEntryId = null;
    await loadEntries(feedId);
  }

  async function handleSelectEntry(entry: FeedItem) {
    selectedEntryId = entry.id;

    if (!entry.is_read) {
      try {
        await api.markRead(entry.id);
        const idx = entries.findIndex((e) => e.id === entry.id);
        if (idx !== -1) {
          entries[idx].is_read = true;
        }
        const feedIdx = feeds.findIndex((f) => f.id === entry.feed_id);
        if (feedIdx !== -1) {
          feeds[feedIdx].unread_count = Math.max(0, feeds[feedIdx].unread_count - 1);
        }
      } catch {
        /* mark-read is best-effort */
      }
    }
  }

  async function handleToggleRead(entry: FeedItem) {
    const wasRead = entry.is_read;
    try {
      if (wasRead) {
        await api.markUnread(entry.id);
      } else {
        await api.markRead(entry.id);
      }

      const idx = entries.findIndex((e) => e.id === entry.id);
      if (idx !== -1) {
        entries[idx].is_read = !wasRead;
      }

      const feedIdx = feeds.findIndex((f) => f.id === entry.feed_id);
      if (feedIdx !== -1) {
        feeds[feedIdx].unread_count = Math.max(
          0,
          feeds[feedIdx].unread_count + (wasRead ? 1 : -1),
        );
      }
    } catch {
      /* toggle is best-effort */
    }
  }

  async function handleRefresh() {
    isRefreshing = true;
    loadError = null;
    try {
      feeds = await api.refreshAll();
      await loadEntries(selectedFeedId);
    } catch (err: unknown) {
      loadError = err instanceof Error ? err.message : String(err);
    } finally {
      isRefreshing = false;
    }
  }

  async function handleAddFeed(url: string) {
    await api.addFeed(url);
    loadFeeds();
    loadEntries(selectedFeedId);
  }

  async function handleDeleteFeed(feedId: number) {
    await api.removeFeed(feedId);
    if (selectedFeedId === feedId) {
      selectedFeedId = null;
      selectedEntryId = null;
    }
    await loadFeeds();
    await loadEntries(selectedFeedId);
  }

  function handleOpenInBrowser(url: string) {
    openUrl(url);
  }

  onMount(() => {
    loadFeeds();
    loadEntries(null);
  });
</script>

<div class="dashboard">
  <Sidebar
    {feeds}
    {selectedFeedId}
    {isRefreshing}
    onSelectFeed={handleSelectFeed}
    onAddFeed={() => (showAddModal = true)}
    onRefresh={handleRefresh}
    onDeleteFeed={handleDeleteFeed}
  />

  <ArticleList
    {entries}
    {selectedEntryId}
    isLoading={isLoadingEntries}
    title={listTitle}
    onSelectEntry={handleSelectEntry}
  />

  <ArticleDetail
    article={selectedArticle}
    onOpenInBrowser={handleOpenInBrowser}
    onToggleRead={handleToggleRead}
  />
</div>

<AddFeedModal
  isOpen={showAddModal}
  onClose={() => (showAddModal = false)}
  onSubmit={handleAddFeed}
/>

{#if loadError}
  <div class="error-toast">
    <span>{loadError}</span>
    <button class="error-dismiss" aria-label="Dismiss error" onclick={() => (loadError = null)}>
      <svg viewBox="0 0 16 16" width="12" height="12" fill="none" stroke="currentColor" stroke-width="1.5">
        <path d="M4 4l8 8M12 4l-8 8" stroke-linecap="round" />
      </svg>
    </button>
  </div>
{/if}

<style>
  .dashboard {
    display: grid;
    grid-template-columns: var(--sidebar-width) var(--list-width) 1fr;
    height: 100vh;
    overflow: hidden;
  }

  .error-toast {
    position: fixed;
    bottom: var(--space-5);
    left: 50%;
    transform: translateX(-50%);
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-3) var(--space-5);
    background: var(--bg-elevated);
    border: 1px solid var(--danger);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-md);
    font-size: 13px;
    color: var(--danger);
    z-index: 50;
    animation: slideUp 200ms ease;
  }

  .error-dismiss {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 20px;
    height: 20px;
    border-radius: var(--radius-sm);
    color: var(--danger);
    opacity: 0.7;
    transition: opacity var(--transition-fast);
  }

  .error-dismiss:hover {
    opacity: 1;
  }
</style>
