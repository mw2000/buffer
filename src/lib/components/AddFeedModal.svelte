<script lang="ts">
  import { tick } from 'svelte';

  interface Props {
    isOpen: boolean;
    onClose: () => void;
    onSubmit: (url: string) => Promise<void>;
  }

  let { isOpen, onClose, onSubmit }: Props = $props();

  let url = $state('');
  let isSubmitting = $state(false);
  let error = $state<string | null>(null);
  let inputEl = $state<HTMLInputElement | undefined>(undefined);

  $effect(() => {
    if (isOpen) {
      url = '';
      error = null;
      tick().then(() => inputEl?.focus());
    }
  });

  async function handleSubmit(e: SubmitEvent) {
    e.preventDefault();
    const trimmed = url.trim();
    if (!trimmed) return;

    isSubmitting = true;
    error = null;

    try {
      await onSubmit(trimmed);
      url = '';
      onClose();
    } catch (err: unknown) {
      error = err instanceof Error ? err.message : String(err);
    } finally {
      isSubmitting = false;
    }
  }

  function handleKeydown(e: KeyboardEvent) {
    if (isOpen && e.key === 'Escape') onClose();
  }
</script>

<svelte:window onkeydown={handleKeydown} />

{#if isOpen}
  <div class="modal-overlay" role="presentation" onclick={onClose}>
    <div
      class="modal-card"
      role="dialog"
      aria-label="Add feed"
      tabindex="-1"
      onclick={(e: MouseEvent) => e.stopPropagation()}
      onkeydown={(e: KeyboardEvent) => e.stopPropagation()}
    >
      <h2 class="modal-title">Add Feed</h2>

      <form onsubmit={handleSubmit}>
        <input
          bind:this={inputEl}
          bind:value={url}
          class="modal-input"
          type="url"
          placeholder="https://example.com/feed.xml"
          disabled={isSubmitting}
          required
        />

        {#if error}
          <p class="modal-error">{error}</p>
        {/if}

        <div class="modal-actions">
          <button type="button" class="btn-secondary" onclick={onClose} disabled={isSubmitting}>
            Cancel
          </button>
          <button type="submit" class="btn-primary" disabled={isSubmitting || !url.trim()}>
            {#if isSubmitting}
              Adding…
            {:else}
              Add Feed
            {/if}
          </button>
        </div>
      </form>
    </div>
  </div>
{/if}

<style>
  .modal-overlay {
    position: fixed;
    inset: 0;
    z-index: 100;
    background: rgba(0, 0, 0, 0.4);
    backdrop-filter: blur(4px);
    display: flex;
    align-items: center;
    justify-content: center;
    animation: fadeIn 150ms ease;
  }

  .modal-card {
    background: var(--bg-elevated);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    padding: var(--space-6);
    width: 400px;
    max-width: calc(100vw - var(--space-8));
    box-shadow: var(--shadow-md);
    animation: slideUp 200ms ease;
  }

  .modal-title {
    font-family: var(--font-serif);
    font-size: 18px;
    font-weight: 600;
    margin-bottom: var(--space-5);
  }

  .modal-input {
    width: 100%;
    padding: var(--space-3) var(--space-4);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    background: var(--bg-app);
    outline: none;
    transition: border-color var(--transition-fast);
  }

  .modal-input:focus {
    border-color: var(--accent);
  }

  .modal-input:disabled {
    opacity: 0.6;
  }

  .modal-error {
    margin-top: var(--space-3);
    font-size: 13px;
    color: var(--danger);
    line-height: 1.4;
  }

  .modal-actions {
    display: flex;
    justify-content: flex-end;
    gap: var(--space-3);
    margin-top: var(--space-5);
  }

  .btn-secondary {
    padding: var(--space-2) var(--space-4);
    border-radius: var(--radius-md);
    font-size: 13px;
    font-weight: 500;
    color: var(--text-2);
    transition: background var(--transition-fast), color var(--transition-fast);
  }

  .btn-secondary:hover {
    background: var(--bg-hover);
    color: var(--text-1);
  }

  .btn-primary {
    padding: var(--space-2) var(--space-5);
    border-radius: var(--radius-md);
    font-size: 13px;
    font-weight: 500;
    background: var(--accent);
    color: #fff;
    transition: background var(--transition-fast);
  }

  .btn-primary:hover:not(:disabled) {
    background: var(--accent-hover);
  }

  .btn-primary:disabled {
    opacity: 0.5;
    cursor: default;
  }

  .btn-secondary:disabled {
    opacity: 0.5;
    cursor: default;
  }
</style>
