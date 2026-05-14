<script lang="ts">
  import type { FeedItem } from '$lib/types';

  interface Props {
    article: FeedItem | null;
    onOpenInBrowser: (url: string) => void;
    onToggleRead: (entry: FeedItem) => void;
  }

  let { article, onOpenInBrowser, onToggleRead }: Props = $props();

  function formatDate(timestamp: number | null): string {
    if (!timestamp) return '';
    return new Date(timestamp * 1000).toLocaleDateString('en-US', {
      weekday: 'long',
      year: 'numeric',
      month: 'long',
      day: 'numeric',
      hour: 'numeric',
      minute: '2-digit',
    });
  }

  function handleOpenInBrowser() {
    if (article?.url) onOpenInBrowser(article.url);
  }

  function handleToggleRead() {
    if (article) onToggleRead(article);
  }
</script>

<section class="detail-panel">
  {#if article}
    <header class="detail-toolbar">
      <button class="toolbar-btn" onclick={handleToggleRead}>
        {#if article.is_read}
          <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.5">
            <circle cx="8" cy="8" r="5" />
          </svg>
          <span>Mark Unread</span>
        {:else}
          <svg viewBox="0 0 16 16" width="14" height="14" fill="currentColor" stroke="none">
            <circle cx="8" cy="8" r="5" />
          </svg>
          <span>Mark Read</span>
        {/if}
      </button>

      {#if article.url}
        <button class="toolbar-btn" onclick={handleOpenInBrowser}>
          <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.5">
            <path d="M7 3H3v10h10V9M10 3h3v3M13 3L7 9" stroke-linecap="round" stroke-linejoin="round" />
          </svg>
          <span>Open in Browser</span>
        </button>
      {/if}
    </header>

    <div class="detail-scroll">
      <article class="detail-content">
        <h1 class="detail-title">{article.title || 'Untitled'}</h1>

        <div class="detail-meta">
          {#if article.feed_title}
            <span class="detail-source">{article.feed_title}</span>
          {/if}
          {#if article.feed_title && article.published_at}
            <span class="meta-sep">·</span>
          {/if}
          {#if article.published_at}
            <time class="detail-date">{formatDate(article.published_at)}</time>
          {/if}
        </div>

        <div class="detail-divider"></div>

        {#if article.content || article.summary}
          <div class="article-body">
            {@html article.content ?? article.summary}
          </div>
        {:else}
          <p class="no-content">No content available for this article.</p>
        {/if}
      </article>
    </div>
  {:else}
    <div class="empty-detail">
      <p class="empty-title">Select an article</p>
      <p class="empty-sub">to start reading</p>
    </div>
  {/if}
</section>

<style>
  .detail-panel {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
    overflow: hidden;
    background: var(--bg-app);
  }

  .detail-toolbar {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-3) var(--space-5);
    border-bottom: 1px solid var(--border-subtle);
    flex-shrink: 0;
  }

  .toolbar-btn {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-1) var(--space-3);
    border-radius: var(--radius-md);
    font-size: 12px;
    color: var(--text-2);
    transition: background var(--transition-fast), color var(--transition-fast);
  }

  .toolbar-btn:hover {
    background: var(--bg-hover);
    color: var(--text-1);
  }

  .detail-scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: var(--space-10) var(--space-8);
  }

  .detail-content {
    max-width: 680px;
    margin: 0 auto;
  }

  .detail-title {
    font-family: var(--font-serif);
    font-size: 28px;
    font-weight: 700;
    line-height: 1.25;
    letter-spacing: -0.02em;
    margin-bottom: var(--space-4);
  }

  .detail-meta {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    font-size: 13px;
    color: var(--text-3);
  }

  .detail-source {
    font-weight: 500;
    color: var(--text-2);
  }

  .meta-sep {
    color: var(--text-3);
  }

  .detail-divider {
    height: 1px;
    background: var(--border);
    margin: var(--space-6) 0;
  }

  .article-body {
    font-family: var(--font-serif);
    font-size: 17px;
    line-height: 1.75;
    color: var(--text-1);
  }

  .article-body :global(p) {
    margin-bottom: var(--space-5);
  }

  .article-body :global(h1),
  .article-body :global(h2),
  .article-body :global(h3),
  .article-body :global(h4) {
    font-family: var(--font-serif);
    line-height: 1.3;
    margin-top: var(--space-8);
    margin-bottom: var(--space-4);
  }

  .article-body :global(h1) { font-size: 1.5em; }
  .article-body :global(h2) { font-size: 1.3em; }
  .article-body :global(h3) { font-size: 1.15em; }

  .article-body :global(img) {
    max-width: 100%;
    height: auto;
    border-radius: var(--radius-md);
    margin: var(--space-6) 0;
  }

  .article-body :global(a) {
    color: var(--accent);
    text-decoration: underline;
    text-underline-offset: 2px;
    text-decoration-color: var(--accent-soft);
  }

  .article-body :global(a:hover) {
    text-decoration-color: var(--accent);
  }

  .article-body :global(blockquote) {
    border-left: 3px solid var(--border);
    padding-left: var(--space-5);
    margin: var(--space-6) 0;
    color: var(--text-2);
    font-style: italic;
  }

  .article-body :global(pre) {
    background: var(--bg-hover);
    padding: var(--space-4);
    border-radius: var(--radius-md);
    overflow-x: auto;
    font-family: 'JetBrains Mono', ui-monospace, monospace;
    font-size: 13px;
    line-height: 1.6;
    margin: var(--space-6) 0;
  }

  .article-body :global(code) {
    font-family: 'JetBrains Mono', ui-monospace, monospace;
    font-size: 0.88em;
    background: var(--bg-hover);
    padding: 2px 5px;
    border-radius: var(--radius-sm);
  }

  .article-body :global(pre code) {
    background: none;
    padding: 0;
    font-size: inherit;
  }

  .article-body :global(ul),
  .article-body :global(ol) {
    padding-left: var(--space-6);
    margin-bottom: var(--space-5);
  }

  .article-body :global(li) {
    margin-bottom: var(--space-2);
    line-height: 1.65;
  }

  .article-body :global(table) {
    width: 100%;
    border-collapse: collapse;
    margin: var(--space-6) 0;
    font-size: 0.92em;
  }

  .article-body :global(th),
  .article-body :global(td) {
    padding: var(--space-2) var(--space-3);
    border: 1px solid var(--border);
    text-align: left;
  }

  .article-body :global(th) {
    background: var(--bg-hover);
    font-weight: 600;
  }

  .article-body :global(figure) {
    margin: var(--space-6) 0;
  }

  .article-body :global(figcaption) {
    font-size: 0.85em;
    color: var(--text-3);
    margin-top: var(--space-2);
    text-align: center;
    font-family: var(--font-sans);
  }

  .article-body :global(hr) {
    border: none;
    border-top: 1px solid var(--border);
    margin: var(--space-8) 0;
  }

  .no-content {
    color: var(--text-3);
    font-style: italic;
  }

  .empty-detail {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    height: 100%;
    text-align: center;
    padding: var(--space-8);
  }

  .empty-title {
    font-family: var(--font-serif);
    font-size: 20px;
    color: var(--text-3);
    margin-bottom: var(--space-2);
  }

  .empty-sub {
    font-size: 14px;
    color: var(--text-3);
  }
</style>
