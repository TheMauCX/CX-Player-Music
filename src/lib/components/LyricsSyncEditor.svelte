<script lang="ts">
  import { untrack } from 'svelte';
  import {
    formatLrcTime,
    parseExtendedLrc,
    plainTextFromLrc,
    serializeExtendedLrc,
    type LyricWord,
  } from '../ipc';
  import type { LyricsData } from '../ipc/types';
  import NeuButton from './NeuButton.svelte';
  import Icon from './Icon.svelte';

  interface Props {
    lyrics: LyricsData | null;
    positionMs: number;
    /** Con la pista sonando, la posición se estima entre eventos de 4 Hz. */
    isPlaying?: boolean;
    onSeek?: (targetMs: number) => void;
    onSave: (syncedLrc: string, plainText: string | null) => Promise<void> | void;
    onCancel: () => void;
  }

  type SyncMode = 'line' | 'word';

  interface DraftWord {
    text: string;
    timeMs: number | null;
  }

  interface DraftLine {
    text: string;
    timeMs: number | null;
    /** Instante original de la línea (para desplazar las marcas por palabra existentes). */
    origTimeMs: number | null;
    /** `true` si la línea llegó con marcas por palabra completas. */
    hadWordTimes: boolean;
    words: DraftWord[];
  }

  interface SyncItem {
    line: number;
    word: number | null;
  }

  const NUDGE_MS = 100;
  const SEEK_STEP_MS = 5000;

  let { lyrics, positionMs, isPlaying = false, onSeek, onSave, onCancel }: Props = $props();

  function splitPlainWords(text: string): string[] {
    return text.split(/\s+/).filter((w) => w.length > 0);
  }

  /** Construye el borrador a partir de las letras sincronizadas o, si no hay, del texto plano. */
  function buildDraft(source: LyricsData | null): DraftLine[] {
    const synced = parseExtendedLrc(source?.syncedLrc);
    if (synced.length > 0) {
      return synced.map((line) => {
        const withTimes = line.words.length > 0;
        return {
          text: line.text,
          timeMs: line.timeMs,
          origTimeMs: line.timeMs,
          hadWordTimes: withTimes,
          words: withTimes
            ? line.words.map((w) => ({ text: w.text.trim(), timeMs: w.timeMs }))
            : splitPlainWords(line.text).map((text) => ({ text, timeMs: null })),
        };
      });
    }
    const plain = source?.plainText ?? '';
    return plain
      .split(/\r?\n/)
      .map((l) => l.trim())
      .filter((l) => l.length > 0)
      .map((text) => ({
        text,
        timeMs: null,
        origTimeMs: null,
        hadWordTimes: false,
        words: splitPlainWords(text).map((w) => ({ text: w, timeMs: null })),
      }));
  }

  // El borrador se toma de las letras al abrir el editor: no sigue a la prop mientras se edita.
  const initialLyrics = untrack(() => lyrics);
  let mode = $state<SyncMode>(
    parseExtendedLrc(initialLyrics?.syncedLrc).some((l) => l.words.length > 0) ? 'word' : 'line',
  );
  let draft = $state<DraftLine[]>(buildDraft(initialLyrics));
  let cursor = $state(0);
  let selected = $state<number | null>(null);
  let isSaving = $state(false);
  let markBtn = $state<HTMLButtonElement | null>(null);

  // Posición estimada entre eventos de posición (4 Hz) para marcar con precisión
  let anchorPos = 0;
  let anchorAt = 0;
  $effect(() => {
    anchorPos = positionMs;
    anchorAt = typeof performance !== 'undefined' ? performance.now() : 0;
  });

  function currentPositionMs(): number {
    if (!isPlaying || typeof performance === 'undefined') return positionMs;
    return Math.max(0, anchorPos + (performance.now() - anchorAt));
  }

  const items = $derived.by<SyncItem[]>(() => {
    const out: SyncItem[] = [];
    draft.forEach((line, li) => {
      if (mode === 'line') {
        out.push({ line: li, word: null });
      } else {
        line.words.forEach((_, wi) => out.push({ line: li, word: wi }));
      }
    });
    return out;
  });

  const itemIndex = $derived.by(() => {
    const map = new Map<string, number>();
    items.forEach((it, i) => map.set(`${it.line}:${it.word}`, i));
    return map;
  });

  function itemTime(item: SyncItem): number | null {
    const line = draft[item.line];
    return item.word === null ? line.timeMs : (line.words[item.word]?.timeMs ?? null);
  }

  function setItemTime(item: SyncItem, ms: number | null) {
    const line = draft[item.line];
    if (item.word === null) {
      line.timeMs = ms;
    } else {
      line.words[item.word].timeMs = ms;
      if (item.word === 0) line.timeMs = ms;
    }
  }

  function firstUnmarked(): number {
    const idx = items.findIndex((it) => itemTime(it) === null);
    return idx < 0 ? items.length : idx;
  }

  const unmarkedCount = $derived(items.filter((it) => itemTime(it) === null).length);
  const total = $derived(items.length);
  const isComplete = $derived(
    draft.length > 0 &&
      (mode === 'line'
        ? draft.every((l) => l.timeMs !== null)
        : draft.every((l) =>
            l.words.length === 0 ? l.timeMs !== null : l.words.every((w) => w.timeMs !== null),
          )),
  );
  const nextItem = $derived(cursor < items.length ? items[cursor] : null);

  function focusMark() {
    markBtn?.focus();
  }

  function setMode(next: SyncMode) {
    if (next === mode) return;
    mode = next;
    selected = null;
    cursor = firstUnmarked();
    focusMark();
  }

  /** Marca el elemento actual (línea o palabra) con la posición de reproducción. */
  function mark() {
    if (cursor >= items.length) return;
    setItemTime(items[cursor], Math.round(currentPositionMs()));
    selected = cursor;
    cursor += 1;
  }

  /** Deshace la última marca y devuelve el cursor a ese elemento. */
  function unmark() {
    if (cursor === 0) return;
    cursor -= 1;
    setItemTime(items[cursor], null);
    selected = cursor > 0 ? cursor - 1 : null;
  }

  /** Ajusta ±100 ms el elemento seleccionado. */
  function nudgeSelected(deltaMs: number) {
    if (selected === null) return;
    const item = items[selected];
    const time = item ? itemTime(item) : null;
    if (!item || time === null) return;
    setItemTime(item, Math.max(0, time + deltaMs));
  }

  /** Desplaza ±100 ms todas las marcas ya puestas. */
  function nudgeAll(deltaMs: number) {
    for (const item of items) {
      const time = itemTime(item);
      if (time !== null) setItemTime(item, Math.max(0, time + deltaMs));
    }
  }

  function selectItem(index: number) {
    selected = index;
    const time = itemTime(items[index]);
    if (time !== null) onSeek?.(time);
    focusMark();
  }

  function seekBy(deltaMs: number) {
    onSeek?.(Math.max(0, currentPositionMs() + deltaMs));
    focusMark();
  }

  function handleMarkKeydown(event: KeyboardEvent) {
    // Se detiene la propagación para que Espacio no alterne la reproducción global.
    if (event.key === 'Enter' || event.key === ' ') {
      event.preventDefault();
      event.stopPropagation();
      mark();
    } else if (event.key === 'Backspace') {
      event.preventDefault();
      event.stopPropagation();
      unmark();
    } else if (event.key === '[') {
      event.preventDefault();
      nudgeSelected(-NUDGE_MS);
    } else if (event.key === ']') {
      event.preventDefault();
      nudgeSelected(NUDGE_MS);
    }
  }

  function handleMarkClick(event: MouseEvent) {
    // Los "clics" generados por teclado (detail = 0) ya se atendieron en keydown.
    if (event.detail === 0) return;
    mark();
  }

  /** Letras resultantes en LRC extendido (solo si el borrador está completo). */
  function buildOutput(): string {
    const out = draft.map((line) => {
      let words: LyricWord[] = [];
      let timeMs = line.timeMs ?? 0;
      if (mode === 'word') {
        if (line.words.length > 1) {
          words = line.words.map((w, i) => ({
            timeMs: w.timeMs ?? timeMs,
            text: i < line.words.length - 1 ? `${w.text} ` : w.text,
          }));
          timeMs = words[0].timeMs;
        } else if (line.words.length === 1) {
          timeMs = line.words[0].timeMs ?? timeMs;
        }
      } else if (line.hadWordTimes && line.origTimeMs !== null && line.timeMs !== null) {
        // Modo líneas: se conservan las marcas por palabra existentes desplazándolas.
        const shift = line.timeMs - line.origTimeMs;
        words = line.words.map((w, i) => ({
          timeMs: Math.max(0, (w.timeMs ?? line.origTimeMs ?? 0) + shift),
          text: i < line.words.length - 1 ? `${w.text} ` : w.text,
        }));
      }
      return { timeMs, text: line.text, words: words.length > 1 ? words : [] };
    });
    out.sort((a, b) => a.timeMs - b.timeMs);
    return serializeExtendedLrc(out);
  }

  async function handleSave() {
    if (!isComplete) return;
    isSaving = true;
    try {
      const lrc = buildOutput();
      const plain = lyrics?.plainText?.trim() ? lyrics.plainText : plainTextFromLrc(lrc) || null;
      await onSave(lrc, plain);
    } finally {
      isSaving = false;
    }
  }

  // Empieza por el primer elemento sin marcar y deja el foco en el botón de marcar
  $effect(() => {
    if (markBtn) {
      untrack(() => {
        cursor = firstUnmarked();
      });
      markBtn.focus();
    }
  });
</script>

<div class="sync-editor" aria-label="Editor de sincronización de letras">
  {#if draft.length === 0}
    <div class="sync-empty">
      <p class="sync-empty-msg">No hay texto para sincronizar.</p>
      <p class="sync-hint">Añade la letra desde «Editar letras» y vuelve aquí.</p>
      <div class="sync-footer">
        <NeuButton variant="default" size="sm" onclick={onCancel}>
          <span>Cerrar</span>
        </NeuButton>
      </div>
    </div>
  {:else}
    <div class="sync-toolbar">
      <div class="sync-mode" role="group" aria-label="Modo de marcado">
        <button
          type="button"
          class="sync-mode-btn"
          class:is-active={mode === 'line'}
          aria-pressed={mode === 'line'}
          onclick={() => setMode('line')}>Por líneas</button
        >
        <button
          type="button"
          class="sync-mode-btn"
          class:is-active={mode === 'word'}
          aria-pressed={mode === 'word'}
          onclick={() => setMode('word')}>Por palabras</button
        >
      </div>

      <div class="sync-transport">
        <NeuButton variant="default" size="sm" onclick={() => seekBy(-SEEK_STEP_MS)}>
          <Icon name="skip-back" size={12} />
          <span>−5 s</span>
        </NeuButton>
        <span class="sync-clock mono-font" aria-label="Posición actual"
          >{formatLrcTime(positionMs)}</span
        >
        <NeuButton variant="default" size="sm" onclick={() => seekBy(SEEK_STEP_MS)}>
          <span>+5 s</span>
          <Icon name="skip-forward" size={12} />
        </NeuButton>
      </div>
    </div>

    <div class="sync-mark-row">
      <button
        bind:this={markBtn}
        type="button"
        class="sync-mark-btn"
        onkeydown={handleMarkKeydown}
        onclick={handleMarkClick}
        disabled={cursor >= items.length}
        aria-label={mode === 'line' ? 'Marcar la línea actual' : 'Marcar la palabra actual'}
      >
        <span class="sync-mark-title">
          {#if nextItem}
            {mode === 'line'
              ? draft[nextItem.line].text || '♪'
              : draft[nextItem.line].words[nextItem.word ?? 0]?.text}
          {:else}
            Todo marcado
          {/if}
        </span>
        <span class="sync-mark-hint">Enter o Espacio para marcar</span>
      </button>
      <p class="sync-hint">
        Retroceso deshace la última marca. <kbd>[</kbd> y <kbd>]</kbd> ajustan ±100 ms la marca seleccionada.
      </p>
    </div>

    <div class="sync-list" role="list">
      {#each draft as line, li (li)}
        <div class="sync-line" role="listitem" class:is-next={nextItem?.line === li}>
          {#if mode === 'line'}
            {@const idx = li}
            <button
              type="button"
              class="sync-item"
              class:is-marked={line.timeMs !== null}
              class:is-selected={selected === idx}
              class:is-next={cursor === idx}
              onclick={() => selectItem(idx)}
            >
              <span class="sync-time mono-font"
                >{line.timeMs === null ? '--:--.--' : formatLrcTime(line.timeMs)}</span
              >
              <span class="sync-text">{line.text || '♪'}</span>
            </button>
          {:else}
            <span class="sync-time mono-font"
              >{line.timeMs === null ? '--:--.--' : formatLrcTime(line.timeMs)}</span
            >
            <span class="sync-words">
              {#each line.words as word, wi (wi)}
                {@const idx = itemIndex.get(`${li}:${wi}`) ?? -1}
                <button
                  type="button"
                  class="sync-chip"
                  class:is-marked={word.timeMs !== null}
                  class:is-selected={selected === idx}
                  class:is-next={cursor === idx}
                  title={word.timeMs === null ? 'Sin marcar' : formatLrcTime(word.timeMs)}
                  onclick={() => selectItem(idx)}>{word.text}</button
                >
              {/each}
              {#if line.words.length === 0}
                <span class="sync-text">{line.text || '♪'}</span>
              {/if}
            </span>
          {/if}
        </div>
      {/each}
    </div>

    <div class="sync-adjust">
      <span class="sync-progress mono-font" aria-live="polite">
        {total - unmarkedCount}/{total} marcadas
      </span>
      <div class="sync-adjust-buttons">
        <NeuButton
          variant="default"
          size="sm"
          onclick={() => nudgeSelected(-NUDGE_MS)}
          disabled={selected === null}
          ariaLabel="Adelantar la marca seleccionada 100 milisegundos"
        >
          <span>−100 ms</span>
        </NeuButton>
        <NeuButton
          variant="default"
          size="sm"
          onclick={() => nudgeSelected(NUDGE_MS)}
          disabled={selected === null}
          ariaLabel="Retrasar la marca seleccionada 100 milisegundos"
        >
          <span>+100 ms</span>
        </NeuButton>
        <NeuButton
          variant="ghost"
          size="sm"
          onclick={() => nudgeAll(-NUDGE_MS)}
          ariaLabel="Adelantar todas las marcas 100 milisegundos"
        >
          <span>Todo −100</span>
        </NeuButton>
        <NeuButton
          variant="ghost"
          size="sm"
          onclick={() => nudgeAll(NUDGE_MS)}
          ariaLabel="Retrasar todas las marcas 100 milisegundos"
        >
          <span>Todo +100</span>
        </NeuButton>
      </div>
    </div>

    <div class="sync-footer">
      <NeuButton
        variant="default"
        size="sm"
        onclick={onCancel}
        disabled={isSaving}
        ariaLabel="Cancelar la sincronización"
      >
        <span>Cancelar</span>
      </NeuButton>
      <NeuButton
        variant="accent"
        size="sm"
        onclick={handleSave}
        disabled={!isComplete || isSaving}
        ariaLabel="Guardar la sincronización"
      >
        <Icon name="check" size={14} />
        <span>{isSaving ? 'Guardando…' : 'Guardar sincronización'}</span>
      </NeuButton>
    </div>
  {/if}
</div>

<style>
  .sync-editor {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    padding-top: var(--space-3);
    overflow-y: auto;
  }

  .sync-toolbar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    flex-shrink: 0;
  }

  .sync-mode {
    display: flex;
    gap: var(--space-1);
    padding: 3px;
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
    border-radius: var(--radius-control);
  }

  .sync-mode-btn {
    border: none;
    outline: none;
    cursor: pointer;
    background: transparent;
    font-family: var(--font-sans);
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
    color: var(--text-secondary);
    padding: var(--space-1) var(--space-3);
    border-radius: var(--radius-sm);
  }

  .sync-mode-btn.is-active {
    color: var(--dyn-accent);
    font-weight: var(--fw-bold);
    box-shadow: var(--neu-raised-sm);
  }

  .sync-mode-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  .sync-transport {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  .sync-clock {
    font-size: var(--fs-sm);
    color: var(--text-primary);
    min-width: 72px;
    text-align: center;
  }

  .mono-font {
    font-family: var(--font-mono);
  }

  .sync-mark-row {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    flex-shrink: 0;
  }

  .sync-mark-btn {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-1);
    width: 100%;
    border: none;
    outline: none;
    cursor: pointer;
    background-color: var(--surface);
    box-shadow: var(--neu-raised-sm);
    border-radius: var(--radius-control);
    padding: var(--space-3) var(--space-4);
    color: var(--text-primary);
    font-family: var(--font-sans);
  }

  .sync-mark-btn:active:not(:disabled) {
    box-shadow: var(--neu-inset);
  }

  .sync-mark-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  .sync-mark-btn:disabled {
    cursor: default;
    color: var(--text-muted);
  }

  .sync-mark-title {
    font-size: var(--fs-md);
    font-weight: var(--fw-bold);
    color: var(--dyn-accent);
    text-align: center;
    overflow-wrap: anywhere;
  }

  .sync-mark-btn:disabled .sync-mark-title {
    color: var(--text-muted);
  }

  .sync-mark-hint,
  .sync-hint {
    font-size: var(--fs-xs);
    color: var(--text-muted);
    margin: 0;
  }

  .sync-hint kbd {
    font-family: var(--font-mono);
    padding: 0 var(--space-1);
    border: 1px solid var(--divider);
    border-radius: var(--radius-sm);
    color: var(--text-secondary);
  }

  /* Lista plana de líneas (sin relieve) */
  .sync-list {
    flex: 1;
    min-height: 96px;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    box-shadow: var(--neu-flat);
    border-top: 1px solid var(--divider);
    border-bottom: 1px solid var(--divider);
  }

  .sync-line {
    display: flex;
    align-items: baseline;
    gap: var(--space-2);
    border-bottom: 1px solid var(--divider);
    padding: var(--space-1) var(--space-2);
  }

  .sync-line:last-child {
    border-bottom: none;
  }

  .sync-line.is-next {
    background-color: var(--dyn-accent-soft);
  }

  .sync-item {
    flex: 1;
    display: flex;
    align-items: baseline;
    gap: var(--space-3);
    border: none;
    outline: none;
    cursor: pointer;
    text-align: left;
    background: transparent;
    padding: var(--space-1) 0;
    font-family: var(--font-sans);
    font-size: var(--fs-sm);
    color: var(--text-secondary);
  }

  .sync-item.is-marked {
    color: var(--text-primary);
  }

  .sync-item.is-next .sync-text {
    color: var(--dyn-accent);
    font-weight: var(--fw-bold);
  }

  .sync-item.is-selected .sync-time {
    color: var(--dyn-accent);
    font-weight: var(--fw-bold);
  }

  .sync-item:focus-visible,
  .sync-chip:focus-visible {
    box-shadow: var(--glow-active);
  }

  .sync-time {
    flex-shrink: 0;
    font-size: var(--fs-xs);
    color: var(--text-muted);
  }

  .sync-text {
    overflow-wrap: anywhere;
  }

  .sync-words {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-1);
  }

  .sync-chip {
    border: 1px solid var(--divider);
    outline: none;
    cursor: pointer;
    background: transparent;
    font-family: var(--font-sans);
    font-size: var(--fs-sm);
    color: var(--text-secondary);
    padding: 0 var(--space-2);
    border-radius: var(--radius-sm);
  }

  .sync-chip.is-marked {
    color: var(--text-primary);
    border-color: var(--text-muted);
  }

  .sync-chip.is-selected {
    border-color: var(--dyn-accent);
    color: var(--dyn-accent);
  }

  .sync-chip.is-next {
    background-color: var(--dyn-accent-soft);
    border-color: var(--dyn-accent);
    font-weight: var(--fw-bold);
  }

  .sync-adjust {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    flex-shrink: 0;
  }

  .sync-progress {
    font-size: var(--fs-xs);
    color: var(--text-secondary);
  }

  .sync-adjust-buttons {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }

  .sync-footer {
    display: flex;
    justify-content: flex-end;
    gap: var(--space-2);
    flex-shrink: 0;
    position: sticky;
    bottom: 0;
    padding: var(--space-2) 0;
    background-color: var(--surface);
  }

  .sync-empty {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-5) var(--space-4);
    text-align: center;
  }

  .sync-empty-msg {
    margin: 0;
    font-size: var(--fs-md);
    font-weight: var(--fw-medium);
    color: var(--text-primary);
  }

  :global([data-style='retro-jp']) .sync-mode,
  :global([data-style='bw']) .sync-mode {
    box-shadow: none;
    border: 1px solid var(--divider);
  }

  :global([data-style='retro-jp']) .sync-mode-btn,
  :global([data-style='bw']) .sync-mode-btn {
    font-family: var(--font-mono);
    text-transform: uppercase;
    letter-spacing: 0.05em;
  }

  :global([data-style='retro-jp']) .sync-mode-btn.is-active,
  :global([data-style='bw']) .sync-mode-btn.is-active {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    box-shadow: none;
  }

  :global([data-style='retro-jp']) .sync-mark-btn,
  :global([data-style='bw']) .sync-mark-btn {
    box-shadow: none;
    border: 1px solid var(--text-secondary);
  }

  :global([data-style='retro-jp']) .sync-mark-btn:focus-visible,
  :global([data-style='bw']) .sync-mark-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='bw']) .sync-mode,
  :global([data-style='bw']) .sync-mark-btn,
  :global([data-style='bw']) .sync-chip {
    border-radius: 0;
  }

  :global([data-contrast='high']) .sync-list,
  :global([data-contrast='high']) .sync-line {
    border-color: var(--border-contrast);
  }
</style>
