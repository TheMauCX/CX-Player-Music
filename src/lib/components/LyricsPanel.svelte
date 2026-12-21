<script lang="ts">
  import {
    activeLineIndex as findActiveLine,
    activeWordIndex,
    parseExtendedLrc,
    plainTextFromLrc,
    wordProgress,
  } from '../ipc';
  import type { LyricsData } from '../ipc/types';
  import { playerStore, visualStore } from '../stores';
  import NeuButton from './NeuButton.svelte';
  import Icon from './Icon.svelte';
  import LyricsSyncEditor from './LyricsSyncEditor.svelte';

  interface Props {
    trackId: number | null;
    lyrics: LyricsData | null;
    positionMs: number;
    /** Estado de reproducción: el editor de sincronización estima la posición entre eventos. */
    isPlaying?: boolean;
    onSeek?: (targetMs: number) => void;
    onSaveLyrics?: (syncedLrc: string | null, plainText: string | null) => Promise<void> | void;
  }

  let { trackId, lyrics, positionMs, isPlaying = false, onSeek, onSaveLyrics }: Props = $props();

  let isEditing = $state(false);
  let isSyncing = $state(false);
  let editLrcText = $state('');
  let editPlainText = $state('');
  let isSaving = $state(false);
  let editModeTab = $state<'synced' | 'plain'>('synced');
  let reducedMotion = $state(false);

  let scrollContainerEl = $state<HTMLDivElement | null>(null);

  // Parsea LRC / LRC extendido (marcas por palabra) en una lista ordenada
  const parsedLrc = $derived(parseExtendedLrc(lyrics?.syncedLrc));

  // Línea activa en el instante de reproducción
  const activeLineIndex = $derived(findActiveLine(parsedLrc, positionMs));

  // Palabra activa y su progreso (solo si la línea activa trae marcas por palabra)
  const activeLine = $derived(activeLineIndex >= 0 ? parsedLrc[activeLineIndex] : null);
  const activeWord = $derived(
    activeLine && activeLine.words.length > 0 ? activeWordIndex(activeLine, positionMs) : -1,
  );
  const activeWordPct = $derived(
    activeLine && activeWord >= 0
      ? Math.round(
          wordProgress(
            activeLine,
            activeWord,
            positionMs,
            parsedLrc[activeLineIndex + 1]?.timeMs ?? null,
          ) * 100,
        )
      : 0,
  );

  // El relleno por palabra del karaoke necesita la posición a ritmo de fotograma.
  const hasWordTiming = $derived(parsedLrc.some((line) => line.words.length > 0));
  $effect(() => {
    if (!hasWordTiming) return;
    return playerStore.requestSmoothPosition();
  });

  const hasAnyLyrics = $derived(
    parsedLrc.length > 0 || Boolean(lyrics?.plainText && lyrics.plainText.trim().length > 0),
  );
  const isFetching = $derived(visualStore.lyricsFetchState === 'loading');
  const notice = $derived(
    visualStore.lyricsMessageTrackId !== null && visualStore.lyricsMessageTrackId === trackId
      ? visualStore.lyricsMessage
      : null,
  );

  // Movimiento reducido: sin relleno progresivo ni desplazamiento suave
  $effect(() => {
    if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') return;
    const query = window.matchMedia('(prefers-reduced-motion: reduce)');
    const update = () => {
      reducedMotion = query.matches || document.documentElement.hasAttribute('data-reduced-motion');
    };
    update();
    query.addEventListener('change', update);
    const observer = new MutationObserver(update);
    observer.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ['data-reduced-motion'],
    });
    return () => {
      query.removeEventListener('change', update);
      observer.disconnect();
    };
  });

  // Auto-scroll centrado al verso activo SOLO dentro del contenedor de letras (sin mover la ventana)
  $effect(() => {
    if (!isEditing && !isSyncing && scrollContainerEl && activeLineIndex >= 0) {
      const activeEl = scrollContainerEl.querySelector<HTMLElement>('[data-active="true"]');
      if (activeEl) {
        const targetTop =
          activeEl.offsetTop - scrollContainerEl.clientHeight / 2 + activeEl.offsetHeight / 2;
        scrollContainerEl.scrollTo({
          top: Math.max(0, targetTop),
          behavior: reducedMotion ? 'auto' : 'smooth',
        });
      }
    }
  });

  // Sincroniza campos de edición al cambiar la pista o el objeto de letras
  $effect(() => {
    void trackId;
    editLrcText = lyrics?.syncedLrc ?? '';
    editPlainText = lyrics?.plainText ?? '';
  });

  // Al cambiar de pista se cierran los editores
  $effect(() => {
    void trackId;
    isEditing = false;
    isSyncing = false;
  });

  function startEditing() {
    editLrcText = lyrics?.syncedLrc ?? '';
    editPlainText = lyrics?.plainText ?? '';
    editModeTab = lyrics?.syncedLrc ? 'synced' : 'plain';
    isEditing = true;
  }

  function cancelEditing() {
    isEditing = false;
  }

  async function handleSave() {
    isSaving = true;
    try {
      const finalLrc = editLrcText.trim() ? editLrcText.trim() : null;
      let finalPlain = editPlainText.trim() ? editPlainText.trim() : null;

      // Si sólo se editó LRC, derivamos un texto plano limpio para consistencia
      if (finalLrc && !finalPlain) {
        finalPlain = plainTextFromLrc(finalLrc);
      }

      await onSaveLyrics?.(finalLrc, finalPlain);
      isEditing = false;
    } finally {
      isSaving = false;
    }
  }

  async function handleSyncSave(syncedLrc: string, plainText: string | null) {
    await onSaveLyrics?.(syncedLrc, plainText);
    isSyncing = false;
  }

  async function fetchOnline() {
    if (trackId !== null) await visualStore.fetchLyricsOnline(trackId);
  }

  async function importFile() {
    if (trackId !== null) await visualStore.importLyrics(trackId);
  }

  function handleLineClick(timeMs: number) {
    onSeek?.(timeMs);
  }
</script>

<div
  class="lyrics-panel-shell"
  class:is-reduced-motion={reducedMotion}
  aria-label="Panel de letras"
>
  <div class="lyrics-header">
    <div class="lyrics-title-row">
      <Icon name="music" size={16} />
      <span class="lyrics-panel-heading">Letras de la canción</span>
      {#if lyrics?.source && lyrics.source !== 'none'}
        <span class="source-tag">{lyrics.source.toUpperCase()}</span>
      {/if}
    </div>

    <div class="lyrics-actions">
      {#if !isEditing && !isSyncing}
        <NeuButton
          variant="default"
          size="sm"
          onclick={importFile}
          disabled={trackId === null}
          ariaLabel="Importar letras desde un archivo .lrc, .ttml o .srt"
        >
          <Icon name="folder" size={13} />
          <span>Importar</span>
        </NeuButton>
        {#if hasAnyLyrics}
          <NeuButton
            variant="default"
            size="sm"
            onclick={() => (isSyncing = true)}
            ariaLabel="Abrir el editor de sincronización de letras"
          >
            <Icon name="sliders" size={13} />
            <span>Sincronizar</span>
          </NeuButton>
        {/if}
        <NeuButton
          variant="default"
          size="sm"
          onclick={startEditing}
          ariaLabel="Editar letras de la canción"
        >
          <Icon name="pencil" size={13} />
          <span>Editar letras</span>
        </NeuButton>
      {/if}
    </div>
  </div>

  {#if notice}
    <p class="lyrics-notice" role="status">{notice}</p>
  {/if}

  {#if isSyncing}
    <LyricsSyncEditor
      {lyrics}
      {positionMs}
      {isPlaying}
      {onSeek}
      onSave={handleSyncSave}
      onCancel={() => (isSyncing = false)}
    />
  {:else if isEditing}
    <!-- Formulario de edición manual de letras -->
    <div class="lyrics-editor-frame">
      <div class="editor-tabs">
        <button
          type="button"
          class="editor-tab-btn"
          class:is-active={editModeTab === 'synced'}
          onclick={() => (editModeTab = 'synced')}
        >
          Sincronizadas (.LRC)
        </button>
        <button
          type="button"
          class="editor-tab-btn"
          class:is-active={editModeTab === 'plain'}
          onclick={() => (editModeTab = 'plain')}
        >
          Texto plano
        </button>
      </div>

      {#if editModeTab === 'synced'}
        <div class="textarea-field">
          <label for="lrc-textarea" class="field-label">
            Formato: <code>[mm:ss.xx] verso</code> o por palabra
            <code>[mm:ss.xx]&lt;mm:ss.xx&gt;palabra &lt;mm:ss.xx&gt;otra</code>
          </label>
          <textarea
            id="lrc-textarea"
            class="lyrics-textarea mono-font"
            bind:value={editLrcText}
            placeholder="[00:15.00] Primer verso...&#10;[00:30.00] Coro..."
            rows={12}
          ></textarea>
        </div>
      {:else}
        <div class="textarea-field">
          <label for="plain-textarea" class="field-label"> Letra sin marcas de tiempo </label>
          <textarea
            id="plain-textarea"
            class="lyrics-textarea"
            bind:value={editPlainText}
            placeholder="Pega aquí el texto completo de la letra..."
            rows={12}
          ></textarea>
        </div>
      {/if}

      <div class="editor-buttons-row">
        <NeuButton
          variant="default"
          size="sm"
          onclick={cancelEditing}
          disabled={isSaving}
          ariaLabel="Cancelar edición"
        >
          <span>Cancelar</span>
        </NeuButton>

        <NeuButton
          variant="accent"
          size="sm"
          onclick={handleSave}
          disabled={isSaving}
          ariaLabel="Guardar letras"
        >
          <Icon name="check" size={14} />
          <span>{isSaving ? 'Guardando…' : 'Guardar letras'}</span>
        </NeuButton>
      </div>
    </div>
  {:else}
    <!-- Visualización de letras en tiempo real o texto estático -->
    <div bind:this={scrollContainerEl} class="lyrics-scroll-container">
      {#if parsedLrc.length > 0}
        <div class="synced-lines-list">
          {#each parsedLrc as line, idx (line.id)}
            {@const isActive = idx === activeLineIndex}
            <button
              type="button"
              class="lyric-line-btn"
              class:is-active={isActive}
              data-active={isActive ? 'true' : undefined}
              onclick={() => handleLineClick(line.timeMs)}
              title="Saltar a este verso"
            >
              {#if isActive && line.words.length > 0}
                <!-- Karaoke: resaltado palabra a palabra -->
                <span class="lyric-text lyric-words">
                  {#each line.words as word, wi (wi)}
                    <span
                      class="lyric-word"
                      class:is-sung={wi < activeWord}
                      class:is-current={wi === activeWord}
                      style={wi === activeWord && !reducedMotion
                        ? `--word-progress: ${activeWordPct}%`
                        : undefined}>{word.text}</span
                    >
                  {/each}
                </span>
              {:else}
                <span class="lyric-text">{line.text || '♪'}</span>
              {/if}
            </button>
          {/each}
        </div>
      {:else if lyrics?.plainText && lyrics.plainText.trim().length > 0}
        <div class="plain-text-display">
          <pre class="plain-lyrics-content">{lyrics.plainText}</pre>
        </div>
      {:else}
        <div class="empty-lyrics-notice">
          <Icon name="music" size={32} />
          <p class="empty-lyrics-msg">No hay letras disponibles para esta pista.</p>
          <p class="empty-lyrics-sub">
            Puedes agregar letras sincronizadas (<code>.lrc</code>, <code>.ttml</code>,
            <code>.srt</code>) o texto plano, o buscarlas en LRCLIB.
          </p>
          <div class="empty-lyrics-actions">
            <NeuButton
              variant="accent"
              size="sm"
              onclick={fetchOnline}
              disabled={trackId === null || isFetching}
              ariaLabel="Buscar letras en LRCLIB"
            >
              <Icon name="search" size={13} />
              <span>{isFetching ? 'Buscando…' : 'Buscar en LRCLIB'}</span>
            </NeuButton>
            <NeuButton variant="default" size="sm" onclick={startEditing}>
              <Icon name="pencil" size={13} />
              <span>Agregar letras ahora</span>
            </NeuButton>
          </div>
          <p class="empty-lyrics-privacy">
            «Buscar en LRCLIB» consulta lrclib.net con el artista, el título, el álbum y la duración
            de la pista.
          </p>
        </div>
      {/if}
    </div>
  {/if}
</div>

<style>
  .lyrics-panel-shell {
    display: flex;
    flex-direction: column;
    width: 100%;
    height: 100%;
    max-height: 480px;
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
    border-radius: var(--radius-panel);
    padding: var(--space-4);
    box-sizing: border-box;
    overflow: hidden;
  }

  .lyrics-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding-bottom: var(--space-3);
    border-bottom: 1px solid var(--divider);
    flex-shrink: 0;
  }

  .lyrics-title-row {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    color: var(--text-primary);
  }

  .lyrics-panel-heading {
    font-size: var(--fs-sm);
    font-weight: var(--fw-bold);
  }

  .source-tag {
    font-family: var(--font-mono);
    font-size: 10px;
    font-weight: var(--fw-bold);
    color: var(--brand-magenta-soft);
    background-color: var(--brand-magenta-subtle);
    padding: 1px 6px;
    border-radius: var(--radius-sm);
  }

  .lyrics-actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: flex-end;
    gap: var(--space-2);
  }

  .lyrics-scroll-container {
    flex: 1;
    overflow-y: auto;
    overflow-x: hidden;
    padding: var(--space-5) var(--space-2);
    display: flex;
    flex-direction: column;
  }

  .synced-lines-list {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-3);
    width: 100%;
    padding: var(--space-4) 0;
  }

  .lyric-line-btn {
    border: none;
    outline: none;
    background: transparent;
    cursor: pointer;
    font-family: var(--font-sans);
    font-size: var(--fs-md);
    color: var(--text-muted);
    padding: var(--space-2) var(--space-4);
    border-radius: var(--radius-control);
    transition:
      color var(--dur-fast) var(--ease-out),
      transform var(--dur-fast) var(--ease-out),
      background-color var(--dur-fast) var(--ease-out);
    text-align: center;
    width: 100%;
    max-width: 540px;
    line-height: 1.4;
  }

  .lyric-line-btn:hover {
    color: var(--text-primary);
    background-color: var(--surface-row-hover);
  }

  .lyric-line-btn.is-active {
    color: var(--dyn-accent);
    font-size: var(--fs-lg);
    font-weight: var(--fw-bold);
    background-color: var(--dyn-accent-soft);
    box-shadow: var(--neu-raised-sm);
    transform: scale(1.02);
    /* Karaoke: color de palabra cantada y por cantar de la línea activa */
    --word-sung: var(--dyn-accent);
    --word-unsung: var(--text-secondary);
  }

  /* Karaoke: las palabras conservan sus espacios y cambian solo de color */
  .lyric-word {
    white-space: pre-wrap;
    color: var(--word-unsung);
    transition: color var(--dur-fast) var(--ease-out);
  }

  .lyric-word.is-sung {
    color: var(--word-sung);
  }

  /* Palabra en curso: relleno progresivo de izquierda a derecha (solo color) */
  .lyric-word.is-current {
    background-image: linear-gradient(
      to right,
      var(--word-sung) var(--word-progress, 100%),
      var(--word-unsung) var(--word-progress, 100%)
    );
    background-clip: text;
    -webkit-background-clip: text;
    color: transparent;
    transition: none;
  }

  /* Movimiento reducido: sin relleno progresivo; la palabra cambia de color al llegar */
  .is-reduced-motion .lyric-word,
  .is-reduced-motion .lyric-line-btn {
    transition: none;
  }

  .is-reduced-motion .lyric-word.is-current {
    background-image: none;
    color: var(--word-sung);
  }

  @media (prefers-reduced-motion: reduce) {
    .lyric-word,
    .lyric-line-btn {
      transition: none;
    }

    .lyric-word.is-current {
      background-image: none;
      color: var(--word-sung);
    }
  }

  .lyrics-notice {
    margin: var(--space-2) 0 0;
    font-size: var(--fs-xs);
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .empty-lyrics-actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: var(--space-2);
  }

  .empty-lyrics-privacy {
    font-size: var(--fs-xs);
    color: var(--text-muted);
    max-width: 380px;
    margin: 0;
    line-height: 1.5;
  }

  .lyric-line-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  .plain-text-display {
    padding: var(--space-3);
    display: flex;
    justify-content: center;
  }

  .plain-lyrics-content {
    font-family: var(--font-sans);
    font-size: var(--fs-md);
    line-height: 1.7;
    color: var(--text-secondary);
    white-space: pre-wrap;
    text-align: center;
    margin: 0;
  }

  .empty-lyrics-notice {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--space-3);
    color: var(--text-muted);
    text-align: center;
    padding: var(--space-6) var(--space-4);
  }

  .empty-lyrics-msg {
    font-size: var(--fs-md);
    font-weight: var(--fw-medium);
    color: var(--text-primary);
    margin: 0;
  }

  .empty-lyrics-sub {
    font-size: var(--fs-xs);
    color: var(--text-secondary);
    max-width: 380px;
    margin: 0 0 var(--space-2) 0;
    line-height: 1.5;
  }

  /* Formulario editor */
  .lyrics-editor-frame {
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    overflow-y: auto;
    padding-top: var(--space-3);
  }

  .editor-tabs {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
    padding: 3px;
    border-radius: var(--radius-control);
    width: fit-content;
  }

  .editor-tab-btn {
    border: none;
    outline: none;
    background: transparent;
    cursor: pointer;
    font-family: var(--font-sans);
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
    color: var(--text-secondary);
    padding: var(--space-1) var(--space-3);
    border-radius: var(--radius-sm);
    transition:
      background-color var(--dur-fast) var(--ease-out),
      color var(--dur-fast) var(--ease-out);
  }

  .editor-tab-btn.is-active {
    background-color: var(--surface);
    color: var(--brand-magenta-soft);
    font-weight: var(--fw-bold);
    box-shadow: var(--neu-raised-sm);
  }

  .textarea-field {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    flex: 1;
  }

  .field-label {
    font-size: var(--fs-xs);
    color: var(--text-muted);
  }

  .lyrics-textarea {
    flex: 1;
    min-height: 180px;
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
    border: 1px solid var(--divider);
    border-radius: var(--radius-control);
    padding: var(--space-3);
    color: var(--text-primary);
    font-family: var(--font-sans);
    font-size: var(--fs-sm);
    line-height: 1.5;
    resize: vertical;
    outline: none;
    box-sizing: border-box;
  }

  .lyrics-textarea:focus {
    box-shadow: var(--glow-active);
  }

  .mono-font {
    font-family: var(--font-mono);
  }

  .editor-buttons-row {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: var(--space-2);
    padding-top: var(--space-2);
  }

  :global([data-contrast='high']) .lyrics-panel-shell {
    border: 1px solid var(--border-contrast);
  }

  :global([data-contrast='high']) .lyrics-header {
    border-bottom: 1px solid var(--border-contrast);
  }

  /* Retro JP: módulo de letras con bordes nítidos y línea activa contrastada */
  :global([data-style='retro-jp']) .lyrics-panel-shell {
    background-color: var(--surface-elevated);
    box-shadow: none;
    border: var(--border-retro);
    border-radius: var(--radius-panel);
  }

  :global([data-style='retro-jp']) .lyrics-header {
    border-bottom: 1.5px solid var(--divider);
  }

  :global([data-style='retro-jp']) .lyrics-panel-heading {
    font-family: var(--font-mono);
    text-transform: uppercase;
    letter-spacing: 0.06em;
  }

  :global([data-style='retro-jp']) .source-tag {
    border-radius: 999px;
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    padding: 2px 8px;
    letter-spacing: 0.06em;
  }

  :global([data-style='retro-jp']) .lyric-line-btn {
    border-radius: var(--radius-panel);
    border: 1px solid transparent;
  }

  :global([data-style='retro-jp']) .lyric-line-btn.is-active {
    --word-sung: var(--text-on-contrast);
    --word-unsung: color-mix(in srgb, var(--text-on-contrast) 55%, var(--surface-contrast));
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border-color: var(--brand-magenta);
    box-shadow: 2px 2px 0 0 var(--shadow-hard);
    transform: scale(1.01);
  }

  :global([data-style='retro-jp']) .lyric-line-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='retro-jp']) .editor-tabs {
    box-shadow: none;
    border: var(--control-border);
    border-color: var(--text-secondary);
    background-color: var(--surface);
    border-radius: 999px;
  }

  :global([data-style='retro-jp']) .editor-tab-btn {
    border-radius: 999px;
    font-family: var(--font-mono);
  }

  :global([data-style='retro-jp']) .editor-tab-btn.is-active {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    box-shadow: none;
  }

  :global([data-style='retro-jp']) .editor-tab-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='retro-jp']) .lyrics-textarea {
    box-shadow: none;
    border: var(--control-border);
    border-color: var(--text-secondary);
    background-color: var(--surface);
    border-radius: var(--radius-sm);
    transition: border-color var(--dur-fast) var(--ease-out);
  }

  :global([data-style='retro-jp']) .lyrics-textarea:focus,
  :global([data-style='retro-jp']) .lyrics-textarea:focus-visible {
    box-shadow: var(--glow-active);
    border-color: var(--brand-magenta);
  }

  /* B&W: marco editorial 0px, bordes 1px e inversión binaria en línea activa y pestañas */
  :global([data-style='bw']) .lyrics-panel-shell {
    background-color: var(--surface-elevated);
    box-shadow: none;
    border: 1px solid var(--divider);
    border-radius: var(--radius-panel);
  }

  :global([data-style='bw']) .lyrics-header {
    border-bottom: 1px solid var(--divider);
  }

  :global([data-style='bw']) .lyrics-panel-heading {
    font-family: var(--font-mono);
    text-transform: uppercase;
    letter-spacing: 0.08em;
  }

  :global([data-style='bw']) .source-tag {
    border-radius: var(--radius-sm);
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    padding: 2px 7px;
    letter-spacing: 0.06em;
  }

  :global([data-style='bw']) .lyric-line-btn {
    border-radius: var(--radius-sm);
    border: 1px solid transparent;
    transition: none;
  }

  :global([data-style='bw']) .lyric-line-btn:hover {
    background-color: var(--surface-row-hover);
    color: var(--text-primary);
    border-color: var(--divider);
  }

  :global([data-style='bw']) .lyric-line-btn.is-active {
    --word-sung: var(--text-on-contrast);
    --word-unsung: color-mix(in srgb, var(--text-on-contrast) 55%, var(--surface-contrast));
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border-color: var(--surface-contrast);
    box-shadow: none;
    transform: none;
  }

  :global([data-style='bw']) .lyric-line-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='bw']) .editor-tabs {
    box-shadow: none;
    border: 1px solid var(--divider);
    background-color: var(--surface);
    border-radius: var(--radius-control);
    padding: 2px;
    gap: 2px;
  }

  :global([data-style='bw']) .editor-tab-btn {
    border-radius: var(--radius-sm);
    font-family: var(--font-mono);
    text-transform: uppercase;
    letter-spacing: 0.05em;
    transition: none;
  }

  :global([data-style='bw']) .editor-tab-btn:hover {
    background-color: var(--surface-row-hover);
    color: var(--text-primary);
  }

  :global([data-style='bw']) .editor-tab-btn.is-active {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    box-shadow: none;
  }

  :global([data-style='bw']) .editor-tab-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='bw']) .lyrics-textarea {
    box-shadow: none;
    border: 1px solid var(--divider);
    background-color: var(--surface);
    border-radius: var(--radius-sm);
  }

  :global([data-style='bw']) .lyrics-textarea:focus,
  :global([data-style='bw']) .lyrics-textarea:focus-visible {
    box-shadow: var(--glow-active);
    border-color: var(--border-contrast);
  }
</style>
