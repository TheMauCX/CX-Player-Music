<script module lang="ts">
  import type { Bookmark } from '../ipc/types';

  /** Marcadores ordenados por posición y, a igualdad, por id (estable y determinista). */
  export function sortBookmarks(list: readonly Bookmark[]): Bookmark[] {
    return [...list].sort((a, b) => a.positionMs - b.positionMs || a.id - b.id);
  }

  /** Texto visible de un marcador: su etiqueta o un nombre por defecto. */
  export function bookmarkDisplayName(bookmark: Bookmark): string {
    const label = bookmark.label?.trim();
    return label ? label : 'Marcador';
  }
</script>

<script lang="ts">
  import type { TrackRow } from '../ipc/types';
  import { bookmarkAdd, bookmarkList, bookmarkRemove } from '../ipc';
  import { formatDuration } from '../mock/data';
  import Icon from './Icon.svelte';

  interface Props {
    open: boolean;
    track: TrackRow | null;
    /** Posición actual de reproducción en ms: el marcador nuevo se crea aquí. */
    positionMs?: number;
    /** Salta a una posición (ms). */
    onSeek?: (positionMs: number) => void;
    onClose: () => void;
  }

  let { open, track, positionMs = 0, onSeek, onClose }: Props = $props();

  let root = $state<HTMLElement | null>(null);
  let bookmarks = $state<Bookmark[]>([]);
  let isLoading = $state(false);
  let errorText = $state<string | null>(null);
  let newLabel = $state('');
  let editingId = $state<number | null>(null);
  let editingLabel = $state('');
  let loadSeq = 0;

  const trackId = $derived(track && track.id > 0 ? track.id : null);

  async function load(id: number) {
    const seq = ++loadSeq;
    isLoading = true;
    try {
      const list = await bookmarkList(id);
      if (seq === loadSeq) bookmarks = sortBookmarks(list);
    } catch (err) {
      if (seq === loadSeq) {
        bookmarks = [];
        errorText = (err as Error)?.message || 'No se pudieron cargar los marcadores.';
      }
    } finally {
      if (seq === loadSeq) isLoading = false;
    }
  }

  // Al abrirse o cambiar de pista se recargan los marcadores.
  $effect(() => {
    errorText = null;
    editingId = null;
    if (open && trackId !== null) {
      void load(trackId);
    } else {
      loadSeq += 1;
      bookmarks = [];
    }
  });

  async function addBookmark() {
    if (trackId === null) return;
    errorText = null;
    try {
      const created = await bookmarkAdd(trackId, positionMs, newLabel.trim() || null);
      bookmarks = sortBookmarks([...bookmarks, created]);
      newLabel = '';
    } catch (err) {
      errorText = (err as Error)?.message || 'No se pudo añadir el marcador.';
    }
  }

  async function removeBookmark(bookmark: Bookmark) {
    errorText = null;
    try {
      await bookmarkRemove(bookmark.id);
      bookmarks = bookmarks.filter((b) => b.id !== bookmark.id);
    } catch (err) {
      errorText = (err as Error)?.message || 'No se pudo borrar el marcador.';
    }
  }

  function startRename(bookmark: Bookmark) {
    editingId = bookmark.id;
    editingLabel = bookmark.label ?? '';
  }

  /**
   * El contrato no define un comando de renombrado: se crea el marcador con la etiqueta nueva
   * en la misma posición y después se borra el antiguo (si algo falla, no se pierde nada).
   */
  async function commitRename(bookmark: Bookmark) {
    // Enter y la pérdida de foco pueden coincidir: solo se confirma una vez.
    if (editingId !== bookmark.id) return;
    const label = editingLabel.trim() || null;
    editingId = null;
    if (label === (bookmark.label?.trim() || null)) return;
    errorText = null;
    try {
      const created = await bookmarkAdd(bookmark.trackId, bookmark.positionMs, label);
      await bookmarkRemove(bookmark.id);
      bookmarks = sortBookmarks([...bookmarks.filter((b) => b.id !== bookmark.id), created]);
    } catch (err) {
      errorText = (err as Error)?.message || 'No se pudo renombrar el marcador.';
      if (trackId !== null) void load(trackId);
    }
  }

  function onRenameKeyDown(e: KeyboardEvent, bookmark: Bookmark) {
    if (e.key === 'Enter') {
      e.preventDefault();
      void commitRename(bookmark);
    } else if (e.key === 'Escape') {
      // Cancela sin guardar (el `blur` posterior ya no encuentra edición en curso).
      e.stopPropagation();
      editingId = null;
    }
  }

  function onWindowKeyDown(event: KeyboardEvent): void {
    if (open && event.key === 'Escape' && editingId === null) {
      event.stopPropagation();
      onClose();
    }
  }

  function onWindowPointerDown(event: PointerEvent): void {
    if (!open || !root) return;
    const scope = root.parentElement ?? root;
    if (event.target instanceof Node && !scope.contains(event.target)) onClose();
  }
</script>

<svelte:window onkeydown={onWindowKeyDown} onpointerdown={onWindowPointerDown} />

{#if open}
  <div
    class="bookmarks-popover"
    bind:this={root}
    role="dialog"
    aria-label="Marcadores de la pista"
    aria-modal="false"
  >
    <header class="bm-header">
      <h3 class="bm-title">Marcadores</h3>
      <button type="button" class="bm-icon-btn" onclick={onClose} aria-label="Cerrar marcadores">
        <Icon name="close" size={14} />
      </button>
    </header>

    {#if !track}
      <p class="bm-empty">Reproduce una pista para añadir marcadores.</p>
    {:else}
      <form
        class="bm-add-row"
        onsubmit={(e) => {
          e.preventDefault();
          void addBookmark();
        }}
      >
        <input
          class="bm-input"
          type="text"
          maxlength="80"
          placeholder="Etiqueta (opcional)"
          aria-label="Etiqueta del nuevo marcador"
          bind:value={newLabel}
        />
        <button type="submit" class="bm-add-btn" title="Añadir marcador en la posición actual">
          <Icon name="plus" size={13} />
          <span class="mono-tabular">{formatDuration(positionMs)}</span>
        </button>
      </form>

      {#if errorText}
        <p class="bm-error" role="alert">{errorText}</p>
      {/if}

      {#if bookmarks.length === 0}
        <p class="bm-empty" data-empty="true">
          {isLoading ? 'Cargando marcadores…' : 'Esta pista aún no tiene marcadores.'}
        </p>
      {:else}
        <ul class="bm-list">
          {#each bookmarks as bookmark (bookmark.id)}
            <li class="bm-row">
              {#if editingId === bookmark.id}
                <span class="bm-time mono-tabular">{formatDuration(bookmark.positionMs)}</span>
                <!-- svelte-ignore a11y_autofocus -->
                <input
                  class="bm-input"
                  type="text"
                  maxlength="80"
                  aria-label="Nuevo nombre del marcador"
                  bind:value={editingLabel}
                  onkeydown={(e) => onRenameKeyDown(e, bookmark)}
                  onblur={() => void commitRename(bookmark)}
                  autofocus
                />
              {:else}
                <button
                  type="button"
                  class="bm-jump"
                  title="Saltar a {formatDuration(bookmark.positionMs)}"
                  onclick={() => onSeek?.(bookmark.positionMs)}
                >
                  <span class="bm-time mono-tabular">{formatDuration(bookmark.positionMs)}</span>
                  <span class="bm-name">{bookmarkDisplayName(bookmark)}</span>
                </button>
                <button
                  type="button"
                  class="bm-icon-btn"
                  title="Renombrar"
                  aria-label="Renombrar marcador"
                  onclick={() => startRename(bookmark)}
                >
                  <Icon name="pencil" size={13} />
                </button>
                <button
                  type="button"
                  class="bm-icon-btn"
                  title="Borrar"
                  aria-label="Borrar marcador"
                  onclick={() => void removeBookmark(bookmark)}
                >
                  <Icon name="trash" size={13} />
                </button>
              {/if}
            </li>
          {/each}
        </ul>
      {/if}
    {/if}
  </div>
{/if}

<style>
  .bookmarks-popover {
    position: absolute;
    bottom: calc(100% + 8px);
    right: 0;
    width: 320px;
    max-width: calc(100vw - 32px);
    max-height: 360px;
    box-sizing: border-box;
    padding: var(--space-3);
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    background-color: var(--surface);
    box-shadow: var(--neu-raised);
    border-radius: var(--radius-control);
    z-index: 60;
    color: var(--text-primary);
  }

  .bm-header {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  .bm-title {
    margin: 0;
    flex: 1;
    font-size: var(--fs-sm);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
  }

  .bm-icon-btn {
    width: 24px;
    height: 24px;
    flex-shrink: 0;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    padding: 0;
    border: none;
    outline: none;
    background: transparent;
    color: var(--text-muted);
    border-radius: var(--radius-sm);
    cursor: pointer;
  }

  .bm-icon-btn:hover {
    color: var(--text-primary);
  }

  .bm-icon-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  .bm-add-row {
    display: flex;
    gap: var(--space-2);
  }

  .bm-input {
    flex: 1;
    min-width: 0;
    box-sizing: border-box;
    padding: var(--space-1) var(--space-2);
    border: var(--control-border);
    border-radius: var(--radius-control);
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
    color: var(--text-primary);
    font-family: var(--font-sans);
    font-size: var(--fs-xs);
    outline: none;
  }

  .bm-input:focus-visible {
    box-shadow: var(--glow-active);
  }

  .bm-add-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: var(--space-1) var(--space-2);
    border: var(--control-border);
    border-radius: var(--radius-control);
    background-color: var(--surface);
    box-shadow: var(--neu-raised-sm);
    color: var(--text-accent);
    font-size: var(--fs-xs);
    font-weight: var(--fw-bold);
    cursor: pointer;
  }

  .bm-add-btn:focus-visible {
    outline: none;
    box-shadow: var(--glow-active);
  }

  .bm-empty,
  .bm-error {
    margin: 0;
    font-size: var(--fs-xs);
    line-height: 1.5;
    color: var(--text-secondary);
  }

  .bm-error {
    color: var(--text-accent);
  }

  /* Filas planas (--neu-flat) */
  .bm-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    overflow-y: auto;
  }

  .bm-row {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    min-height: 32px;
    border-bottom: 1px solid var(--divider);
    box-shadow: var(--neu-flat);
  }

  .bm-row:last-child {
    border-bottom: none;
  }

  .bm-jump {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-1) var(--space-2);
    border: none;
    outline: none;
    background: transparent;
    color: var(--text-primary);
    font-family: var(--font-sans);
    font-size: var(--fs-xs);
    text-align: left;
    border-radius: var(--radius-sm);
    cursor: pointer;
  }

  .bm-jump:hover {
    background-color: var(--surface-row-hover);
  }

  .bm-jump:focus-visible {
    box-shadow: var(--glow-active);
  }

  .bm-time {
    flex-shrink: 0;
    min-width: 40px;
    font-family: var(--font-mono);
    font-variant-numeric: tabular-nums;
    color: var(--text-accent);
    font-weight: var(--fw-bold);
  }

  .bm-name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  :global([data-contrast='high']) .bookmarks-popover {
    border: 1px solid var(--border-contrast);
  }

  :global([data-style='retro-jp']) .bookmarks-popover {
    background-color: var(--surface-elevated);
    border-radius: var(--radius-panel);
  }

  :global([data-style='retro-jp']) .bm-add-btn {
    box-shadow: none;
    border-color: var(--text-secondary);
    font-family: var(--font-mono);
  }

  :global([data-style='bw']) .bookmarks-popover {
    border-radius: 0;
    border: var(--control-border);
    border-color: var(--border-contrast);
  }

  :global([data-style='bw']) .bm-title {
    font-family: var(--font-mono);
    text-transform: uppercase;
  }

  :global([data-style='bw']) .bm-add-btn,
  :global([data-style='bw']) .bm-input {
    box-shadow: none;
    border: 1px solid var(--divider);
    border-radius: 0;
  }

  :global([data-style='bw']) .bm-jump:hover {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
  }

  :global([data-style='bw']) .bm-jump:hover .bm-time {
    color: var(--text-on-contrast);
  }
</style>
