<script lang="ts">
  import type {
    MetadataApplyOptions,
    MetadataAutofillResult,
    MetadataCandidate,
    TrackRow,
  } from '../ipc/types';
  import { METADATA_AUTOFILL_MIN_SCORE } from '../ipc/types';
  import {
    listenMetadataProgress,
    trackMetadataApply,
    trackMetadataSearch,
    tracksMetadataAutofill,
  } from '../ipc';
  import Icon from './Icon.svelte';
  import NeuButton from './NeuButton.svelte';
  import NeuIconButton from './NeuIconButton.svelte';

  interface Props {
    open: boolean;
    /** Una pista: búsqueda con candidatos. Varias: autocompletado por lotes. */
    tracks: TrackRow[];
    onClose: () => void;
    /** Se llama cuando cambió alguna pista (para recargar la lista). */
    onApplied: () => void;
  }

  let { open, tracks = [], onClose, onApplied }: Props = $props();

  const single = $derived(tracks.length === 1 ? tracks[0] : null);

  // Opciones comunes
  let includeCover = $state(true);
  let overwrite = $state(false);
  let writeToFile = $state(true);

  // Modo una pista
  let query = $state('');
  let candidates = $state<MetadataCandidate[]>([]);
  let selected = $state<number | null>(null);
  let isSearching = $state(false);
  let searched = $state(false);

  // Modo lote
  let progressDone = $state(0);
  let batchResult = $state<MetadataAutofillResult | null>(null);

  let isApplying = $state(false);
  let errorMsg = $state<string | null>(null);

  function options(): MetadataApplyOptions {
    return { overwrite, includeCover, writeToFile };
  }

  function errorText(err: unknown, fallback: string): string {
    const msg = (err as { message?: string })?.message;
    return msg && msg.length > 0 ? msg : fallback;
  }

  async function search() {
    if (!single) return;
    isSearching = true;
    errorMsg = null;
    selected = null;
    try {
      candidates = await trackMetadataSearch(single.id, query.trim() || null);
      // Preselecciona el mejor si es una coincidencia segura.
      if (candidates.length > 0 && candidates[0].score >= METADATA_AUTOFILL_MIN_SCORE) {
        selected = 0;
      }
    } catch (err) {
      candidates = [];
      errorMsg = errorText(err, 'No se pudo buscar en línea');
    } finally {
      isSearching = false;
      searched = true;
    }
  }

  // Reinicia y, con una sola pista, lanza la búsqueda al abrir.
  $effect(() => {
    if (!open) return;
    includeCover = true;
    overwrite = false;
    writeToFile = true;
    query = '';
    candidates = [];
    selected = null;
    searched = false;
    progressDone = 0;
    batchResult = null;
    isApplying = false;
    errorMsg = null;
    if (tracks.length === 1) {
      void search();
    }
  });

  async function applySelected() {
    if (!single || selected === null) return;
    const candidate = candidates[selected];
    if (!candidate) return;
    isApplying = true;
    errorMsg = null;
    try {
      await trackMetadataApply(single.id, candidate, options());
      onApplied();
      onClose();
    } catch (err) {
      errorMsg = errorText(err, 'No se pudieron aplicar los metadatos');
    } finally {
      isApplying = false;
    }
  }

  async function runBatch() {
    isApplying = true;
    errorMsg = null;
    progressDone = 0;
    const unlisten = await listenMetadataProgress((e) => (progressDone = e.done));
    try {
      batchResult = await tracksMetadataAutofill(
        tracks.map((t) => t.id),
        options(),
      );
      if (batchResult.updated > 0) {
        onApplied();
      }
    } catch (err) {
      errorMsg = errorText(err, 'No se pudo completar el lote');
    } finally {
      unlisten();
      isApplying = false;
    }
  }

  function handleKeydown(e: KeyboardEvent) {
    if (open && e.key === 'Escape' && !isApplying) {
      e.stopPropagation();
      onClose();
    }
  }

  function close() {
    if (!isApplying) onClose();
  }

  function detailLine(c: MetadataCandidate): string {
    return [c.album, c.year, c.genre].filter((v) => v !== null && v !== '').join(' · ');
  }

  function sourceLabel(c: MetadataCandidate): string {
    return c.source === 'deezer' ? 'Deezer' : 'iTunes';
  }

  const progressPct = $derived(
    tracks.length > 0 ? Math.round((progressDone / tracks.length) * 100) : 0,
  );
</script>

<svelte:window onkeydown={handleKeydown} />

{#if open && tracks.length > 0}
  <div class="modal-backdrop" role="presentation" onclick={close}>
    <div
      class="modal-dialog"
      role="dialog"
      aria-modal="true"
      aria-label="Buscar metadatos en línea"
      onclick={(e) => e.stopPropagation()}
      onkeydown={handleKeydown}
      tabindex="-1"
    >
      <header class="modal-header">
        <div class="header-title-row">
          <Icon name="search" size={18} class="header-icon" />
          <h2 class="modal-title">
            {single ? 'Buscar metadatos en línea' : `Completar metadatos (${tracks.length} pistas)`}
          </h2>
        </div>
        <NeuIconButton size="sm" ariaLabel="Cerrar" onclick={close}>
          <Icon name="close" size={15} />
        </NeuIconButton>
      </header>

      <div class="modal-body">
        {#if single}
          <p class="modal-description">
            <span class="current-title">{single.title || 'Pista sin título'}</span>
            <span class="current-artist">{single.artist || 'Artista desconocido'}</span>
          </p>

          <form
            class="search-row"
            onsubmit={(e) => {
              e.preventDefault();
              void search();
            }}
          >
            <input
              type="search"
              class="neu-input"
              placeholder="Otra búsqueda: artista y título (opcional)…"
              bind:value={query}
              aria-label="Búsqueda manual"
            />
            <NeuButton variant="default" size="sm" type="submit" disabled={isSearching}>
              <Icon name="search" size={14} />
              <span>{isSearching ? 'Buscando…' : 'Buscar'}</span>
            </NeuButton>
          </form>

          <div class="candidate-list" role="radiogroup" aria-label="Resultados">
            {#if isSearching}
              <p class="muted-text">Buscando en Deezer e iTunes…</p>
            {:else if searched && candidates.length === 0 && !errorMsg}
              <p class="muted-text">Sin resultados. Prueba con otra búsqueda.</p>
            {/if}
            {#each candidates as c, i (c.source + c.sourceId)}
              <button
                type="button"
                class="candidate-row"
                class:is-selected={selected === i}
                role="radio"
                aria-checked={selected === i}
                onclick={() => (selected = i)}
              >
                <span class="candidate-thumb">
                  {#if c.thumbUrl}
                    <img src={c.thumbUrl} alt="" loading="lazy" referrerpolicy="no-referrer" />
                  {:else}
                    <Icon name="music" size={18} />
                  {/if}
                </span>
                <span class="candidate-text">
                  <span class="candidate-title">{c.title}</span>
                  <span class="candidate-sub">{c.artist}</span>
                  <span class="candidate-sub">{detailLine(c) || 'Sin datos de álbum'}</span>
                </span>
                <span class="candidate-meta">
                  <span class="source-tag">{sourceLabel(c)}</span>
                  <span
                    class="score mono-num"
                    class:is-good={c.score >= METADATA_AUTOFILL_MIN_SCORE}
                    title="Parecido con tu pista"
                  >
                    {Math.round(c.score * 100)} %
                  </span>
                </span>
              </button>
            {/each}
          </div>
        {:else}
          <p class="modal-description">
            Busca cada pista en Deezer e iTunes y aplica solo las coincidencias seguras (≥ {Math.round(
              METADATA_AUTOFILL_MIN_SCORE * 100,
            )} %). El título y el artista no se cambian salvo que marques "Reemplazar".
          </p>

          {#if isApplying || batchResult}
            <div class="progress-block">
              <div class="progress-track" aria-hidden="true">
                <div class="progress-fill" style="width: {batchResult ? 100 : progressPct}%"></div>
              </div>
              <span class="mono-num progress-label">
                {batchResult ? tracks.length : progressDone} / {tracks.length}
              </span>
            </div>
          {/if}

          {#if batchResult}
            <ul class="result-list">
              <li><span class="mono-num">{batchResult.updated}</span> actualizadas</li>
              <li><span class="mono-num">{batchResult.unchanged}</span> ya estaban completas</li>
              <li>
                <span class="mono-num">{batchResult.notFound}</span> sin coincidencia segura
                {#if batchResult.notFound > 0}
                  <span class="muted-inline">(búscalas una a una desde el menú contextual)</span>
                {/if}
              </li>
              {#if batchResult.failed > 0}
                <li class="is-error">
                  <span class="mono-num">{batchResult.failed}</span> con error de red o escritura
                </li>
              {/if}
            </ul>
          {/if}
        {/if}

        <div class="options-block">
          <label class="checkbox-container">
            <input type="checkbox" class="neu-checkbox" bind:checked={includeCover} />
            <span class="field-title">Incluir portada</span>
          </label>
          <label class="checkbox-container">
            <input type="checkbox" class="neu-checkbox" bind:checked={overwrite} />
            <span class="field-title">Reemplazar datos existentes (incluye título y artista)</span>
          </label>
          <label class="checkbox-container">
            <input type="checkbox" class="neu-checkbox" bind:checked={writeToFile} />
            <span class="field-title">Escribir también en el archivo de audio</span>
          </label>
        </div>

        {#if errorMsg}
          <div class="error-banner" role="alert">
            <Icon name="alert-triangle" size={15} />
            <span>{errorMsg}</span>
          </div>
        {/if}
      </div>

      <footer class="modal-footer">
        <NeuButton variant="default" size="sm" onclick={close} disabled={isApplying}>
          {batchResult ? 'Cerrar' : 'Cancelar'}
        </NeuButton>
        {#if single}
          <NeuButton
            variant="accent"
            size="sm"
            onclick={applySelected}
            disabled={isApplying || selected === null}
          >
            <Icon name="check" size={14} />
            <span>{isApplying ? 'Aplicando…' : 'Aplicar'}</span>
          </NeuButton>
        {:else if !batchResult}
          <NeuButton variant="accent" size="sm" onclick={runBatch} disabled={isApplying}>
            <Icon name="check" size={14} />
            <span>{isApplying ? 'Completando…' : `Completar ${tracks.length} pistas`}</span>
          </NeuButton>
        {/if}
      </footer>
    </div>
  </div>
{/if}

<style>
  .modal-backdrop {
    position: fixed;
    inset: 0;
    background-color: var(--surface-overlay);
    backdrop-filter: blur(4px);
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 1000;
    padding: var(--space-4);
    box-sizing: border-box;
  }

  .modal-dialog {
    width: 100%;
    max-width: 620px;
    background-color: var(--surface);
    border-radius: var(--radius-panel);
    box-shadow: var(--neu-raised);
    display: flex;
    flex-direction: column;
    overflow: hidden;
    box-sizing: border-box;
  }

  .modal-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: var(--space-4) var(--space-5);
    border-bottom: 1px solid var(--divider);
  }

  .header-title-row {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  :global(.header-icon) {
    color: var(--brand-magenta);
  }

  .modal-title {
    font-size: var(--fs-lg);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
    margin: 0;
  }

  .modal-body {
    padding: var(--space-5);
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
    max-height: calc(85vh - 140px);
    overflow-y: auto;
  }

  .modal-description {
    display: flex;
    flex-direction: column;
    gap: 2px;
    font-size: var(--fs-xs);
    color: var(--text-secondary);
    margin: 0;
    line-height: 1.5;
  }

  .current-title {
    font-size: var(--fs-md);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
  }

  .current-artist {
    font-size: var(--fs-sm);
  }

  .search-row {
    display: grid;
    grid-template-columns: 1fr auto;
    gap: var(--space-3);
    align-items: center;
  }

  .neu-input {
    height: 36px;
    padding: 0 var(--space-3);
    background-color: var(--surface);
    color: var(--text-primary);
    border: none;
    outline: none;
    border-radius: var(--radius-control);
    box-shadow: var(--neu-inset);
    font-family: var(--font-sans);
    font-size: var(--fs-sm);
    box-sizing: border-box;
  }

  .neu-input:focus-visible {
    box-shadow: var(--glow-active);
  }

  .candidate-list {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    min-height: 64px;
  }

  .muted-text {
    margin: 0;
    padding: var(--space-3) 0;
    font-size: var(--fs-sm);
    color: var(--text-muted);
  }

  /* Filas planas (--neu-flat); la seleccionada solo cambia de fondo */
  .candidate-row {
    display: grid;
    grid-template-columns: 48px 1fr auto;
    gap: var(--space-3);
    align-items: center;
    width: 100%;
    padding: var(--space-2);
    background-color: var(--surface);
    box-shadow: var(--neu-flat);
    border: none;
    border-radius: var(--radius-control);
    color: var(--text-primary);
    text-align: left;
    cursor: pointer;
    transition: background-color var(--dur-fast) var(--ease-out);
  }

  .candidate-row:hover {
    background-color: var(--surface-row-hover);
  }

  .candidate-row.is-selected {
    background-color: var(--surface-row-active);
    outline: 1.5px solid var(--brand-magenta);
    outline-offset: -1.5px;
  }

  .candidate-row:focus-visible {
    box-shadow: var(--glow-active);
  }

  .candidate-thumb {
    width: 48px;
    height: 48px;
    border-radius: var(--radius-sm);
    overflow: hidden;
    display: flex;
    align-items: center;
    justify-content: center;
    background-color: var(--surface-row-hover);
    color: var(--text-muted);
  }

  .candidate-thumb img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }

  .candidate-text {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }

  .candidate-title {
    font-size: var(--fs-sm);
    font-weight: var(--fw-bold);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .candidate-sub {
    font-size: var(--fs-xs);
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .candidate-meta {
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    gap: 4px;
  }

  .source-tag {
    font-family: var(--font-mono);
    font-size: var(--fs-xs);
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--text-muted);
  }

  .score {
    font-size: var(--fs-xs);
    color: var(--text-secondary);
  }

  .score.is-good {
    color: var(--text-accent);
    font-weight: var(--fw-bold);
  }

  .mono-num {
    font-family: var(--font-mono);
    font-variant-numeric: tabular-nums;
  }

  .progress-block {
    display: flex;
    align-items: center;
    gap: var(--space-3);
  }

  .progress-track {
    flex: 1;
    height: 8px;
    border-radius: var(--radius-round);
    box-shadow: var(--neu-inset);
    overflow: hidden;
  }

  .progress-fill {
    height: 100%;
    background-color: var(--brand-magenta);
    transition: width var(--dur-normal) var(--ease-out);
  }

  .progress-label {
    font-size: var(--fs-xs);
    color: var(--text-secondary);
  }

  .result-list {
    margin: 0;
    padding: 0;
    list-style: none;
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    font-size: var(--fs-sm);
    color: var(--text-primary);
  }

  .result-list .is-error {
    color: var(--status-danger);
  }

  .muted-inline {
    font-size: var(--fs-xs);
    color: var(--text-muted);
  }

  .options-block {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    padding-top: var(--space-3);
    border-top: 1px solid var(--divider);
  }

  .checkbox-container {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    cursor: pointer;
    user-select: none;
  }

  .neu-checkbox {
    width: 18px;
    height: 18px;
    accent-color: var(--brand-magenta);
    cursor: pointer;
  }

  .field-title {
    font-size: var(--fs-sm);
    font-weight: var(--fw-medium);
    color: var(--text-primary);
  }

  .error-banner {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-control);
    background-color: var(--surface-row-hover);
    color: var(--status-danger);
    font-size: var(--fs-xs);
  }

  .modal-footer {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: var(--space-3);
    padding: var(--space-4) var(--space-5);
    border-top: 1px solid var(--divider);
  }

  /* Retro JP: bordes nítidos sin relieve blando */
  :global([data-style='retro-jp']) .modal-dialog {
    background-color: var(--surface-elevated);
    border: var(--border-retro);
    box-shadow: 4px 4px 0 0 var(--shadow-hard);
  }

  :global([data-style='retro-jp']) .modal-title {
    font-family: var(--font-mono);
    font-size: var(--fs-md);
    text-transform: uppercase;
    letter-spacing: 0.06em;
  }

  :global([data-style='retro-jp']) .neu-input,
  :global([data-style='retro-jp']) .progress-track {
    box-shadow: none;
    border: var(--control-border);
    border-color: var(--text-secondary);
    border-radius: var(--radius-sm);
  }

  :global([data-style='retro-jp']) .candidate-row {
    box-shadow: none;
    border-radius: var(--radius-sm);
  }

  /* B&W: modal editorial con borde 1px y filas wireframe */
  :global([data-style='bw']) .modal-backdrop {
    backdrop-filter: none;
  }

  :global([data-style='bw']) .modal-dialog {
    background-color: var(--surface-elevated);
    border: 1px solid var(--border-contrast);
    box-shadow: none;
  }

  :global([data-style='bw']) .modal-title {
    font-family: var(--font-mono);
    font-size: var(--fs-md);
    text-transform: uppercase;
    letter-spacing: 0.06em;
  }

  :global([data-style='bw']) .neu-input,
  :global([data-style='bw']) .progress-track {
    box-shadow: none;
    border: 1px solid var(--divider);
    border-radius: var(--radius-sm);
  }

  :global([data-style='bw']) .candidate-row {
    box-shadow: none;
    border: 1px solid var(--divider);
    border-radius: var(--radius-sm);
    transition: none;
  }

  :global([data-style='bw']) .candidate-row.is-selected {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    outline: none;
  }

  :global([data-style='bw']) .candidate-row.is-selected .candidate-sub,
  :global([data-style='bw']) .candidate-row.is-selected .source-tag,
  :global([data-style='bw']) .candidate-row.is-selected .score {
    color: var(--text-on-contrast);
  }

  :global([data-style='bw']) .progress-fill {
    background-color: var(--surface-contrast);
  }
</style>
