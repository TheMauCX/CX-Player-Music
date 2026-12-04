<script lang="ts">
  import type { TrackPatch } from '../ipc/types';
  import { trackBatchUpdate } from '../ipc';
  import { libraryStore } from '../stores';
  import StarRating from './StarRating.svelte';
  import Icon from './Icon.svelte';
  import NeuButton from './NeuButton.svelte';
  import NeuIconButton from './NeuIconButton.svelte';

  interface Props {
    open: boolean;
    trackIds: number[];
    onClose: () => void;
    onSaved: (updatedCount: number) => void;
  }

  let { open, trackIds = [], onClose, onSaved }: Props = $props();

  // Flags para determinar qué campos sobrescribir
  let overwriteArtist = $state(false);
  let artistValue = $state('');

  let overwriteAlbum = $state(false);
  let albumValue = $state('');

  let overwriteAlbumArtist = $state(false);
  let albumArtistValue = $state('');

  let overwriteYear = $state(false);
  let yearValue = $state<string>('');

  let overwriteGenre = $state(false);
  let genreValue = $state('');

  let overwriteCustomTags = $state(false);
  let customTagsValue = $state('');

  // WP45: valoración y etiquetas de ordenación
  let overwriteRating = $state(false);
  let ratingValue = $state<number | null>(null);

  let overwriteArtistSort = $state(false);
  let artistSortValue = $state('');

  let overwriteAlbumSort = $state(false);
  let albumSortValue = $state('');

  let overwriteAlbumArtistSort = $state(false);
  let albumArtistSortValue = $state('');

  let writeToFile = $state(false);
  let isSaving = $state(false);
  let errorMsg = $state<string | null>(null);

  // Reiniciar estado al abrir
  $effect(() => {
    if (open) {
      overwriteRating = false;
      ratingValue = null;
      overwriteArtistSort = false;
      artistSortValue = '';
      overwriteAlbumSort = false;
      albumSortValue = '';
      overwriteAlbumArtistSort = false;
      albumArtistSortValue = '';
      overwriteArtist = false;
      artistValue = '';
      overwriteAlbum = false;
      albumValue = '';
      overwriteAlbumArtist = false;
      albumArtistValue = '';
      overwriteYear = false;
      yearValue = '';
      overwriteGenre = false;
      genreValue = '';
      overwriteCustomTags = false;
      customTagsValue = '';
      writeToFile = false;
      isSaving = false;
      errorMsg = null;
    }
  });

  const hasAnyFieldChecked = $derived(
    overwriteArtist ||
      overwriteAlbum ||
      overwriteAlbumArtist ||
      overwriteYear ||
      overwriteGenre ||
      overwriteCustomTags ||
      overwriteRating ||
      overwriteArtistSort ||
      overwriteAlbumSort ||
      overwriteAlbumArtistSort,
  );

  async function handleSave() {
    if (!hasAnyFieldChecked) {
      errorMsg = 'Marca al menos una casilla para modificar en lote';
      return;
    }

    if (trackIds.length === 0) {
      errorMsg = 'No hay pistas seleccionadas';
      return;
    }

    const patch: TrackPatch = {};

    if (overwriteArtist) {
      patch.artist = artistValue.trim() || null;
    }
    if (overwriteAlbum) {
      patch.album = albumValue.trim() || null;
    }
    if (overwriteAlbumArtist) {
      patch.albumArtist = albumArtistValue.trim() || null;
    }
    if (overwriteYear) {
      const parsedYear = parseInt(yearValue.trim(), 10);
      patch.year = !isNaN(parsedYear) && parsedYear > 0 ? parsedYear : null;
    }
    if (overwriteGenre) {
      patch.genre = genreValue.trim() || null;
    }
    if (overwriteCustomTags) {
      const tags = customTagsValue
        .split(',')
        .map((s) => s.trim())
        .filter(Boolean);
      patch.customTags = tags;
    }
    // Etiquetas de ordenación (v3): `null` borra la etiqueta.
    if (overwriteArtistSort) {
      patch.artistSort = artistSortValue.trim() || null;
    }
    if (overwriteAlbumSort) {
      patch.albumSort = albumSortValue.trim() || null;
    }
    if (overwriteAlbumArtistSort) {
      patch.albumArtistSort = albumArtistSortValue.trim() || null;
    }

    isSaving = true;
    errorMsg = null;

    try {
      let updatedCount = 0;
      if (Object.keys(patch).length > 0) {
        updatedCount = await trackBatchUpdate(trackIds, patch, writeToFile);
      }
      // La valoración usa `track_set_rating` (admite `null` para quitarla) pista a pista.
      if (overwriteRating) {
        await Promise.all(trackIds.map((id) => libraryStore.setRating(id, ratingValue)));
        updatedCount = Math.max(updatedCount, trackIds.length);
      }
      onSaved(updatedCount);
      onClose();
    } catch (err) {
      errorMsg = (err as Error)?.message || 'Error al aplicar cambios en lote';
    } finally {
      isSaving = false;
    }
  }

  function handleOverlayKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.stopPropagation();
      onClose();
    }
  }
</script>

{#if open}
  <div
    class="modal-backdrop"
    role="presentation"
    onclick={onClose}
    onkeydown={handleOverlayKeydown}
  >
    <div
      class="modal-dialog"
      role="dialog"
      aria-modal="true"
      aria-label="Editor de metadatos en lote"
      onclick={(e) => e.stopPropagation()}
      onkeydown={handleOverlayKeydown}
      tabindex="-1"
    >
      <!-- Cabecera -->
      <header class="modal-header">
        <div class="header-title-row">
          <Icon name="pencil" size={18} class="header-icon" />
          <h2 class="modal-title">
            Editar en lote ({trackIds.length}
            {trackIds.length === 1 ? 'pista' : 'pistas'})
          </h2>
        </div>
        <NeuIconButton size="sm" ariaLabel="Cerrar modal" onclick={onClose}>
          <Icon name="close" size={15} />
        </NeuIconButton>
      </header>

      <!-- Cuerpo del modal -->
      <div class="modal-body">
        <p class="modal-description">
          Marca únicamente los campos que desees sobrescribir en todas las pistas seleccionadas. Los
          campos no marcados conservarán su valor original.
        </p>

        <div class="fields-list">
          <!-- Artista -->
          <div class="field-row">
            <label class="checkbox-container">
              <input type="checkbox" class="neu-checkbox" bind:checked={overwriteArtist} />
              <span class="field-title">Artista</span>
            </label>
            <input
              type="text"
              class="neu-input"
              placeholder="Nombre del artista común…"
              bind:value={artistValue}
              disabled={!overwriteArtist}
              aria-label="Nuevo artista"
            />
          </div>

          <!-- Álbum -->
          <div class="field-row">
            <label class="checkbox-container">
              <input type="checkbox" class="neu-checkbox" bind:checked={overwriteAlbum} />
              <span class="field-title">Álbum</span>
            </label>
            <input
              type="text"
              class="neu-input"
              placeholder="Nombre del álbum común…"
              bind:value={albumValue}
              disabled={!overwriteAlbum}
              aria-label="Nuevo álbum"
            />
          </div>

          <!-- Artista del Álbum -->
          <div class="field-row">
            <label class="checkbox-container">
              <input type="checkbox" class="neu-checkbox" bind:checked={overwriteAlbumArtist} />
              <span class="field-title">Artista del Álbum</span>
            </label>
            <input
              type="text"
              class="neu-input"
              placeholder="Artista principal del álbum…"
              bind:value={albumArtistValue}
              disabled={!overwriteAlbumArtist}
              aria-label="Nuevo artista del álbum"
            />
          </div>

          <!-- Año -->
          <div class="field-row">
            <label class="checkbox-container">
              <input type="checkbox" class="neu-checkbox" bind:checked={overwriteYear} />
              <span class="field-title">Año</span>
            </label>
            <input
              type="number"
              min="1900"
              max="2099"
              class="neu-input mono-input"
              placeholder="Ej. 2024"
              bind:value={yearValue}
              disabled={!overwriteYear}
              aria-label="Nuevo año"
            />
          </div>

          <!-- Género -->
          <div class="field-row">
            <label class="checkbox-container">
              <input type="checkbox" class="neu-checkbox" bind:checked={overwriteGenre} />
              <span class="field-title">Género</span>
            </label>
            <input
              type="text"
              class="neu-input"
              placeholder="Ej. Synthwave, Rock, Jazz…"
              bind:value={genreValue}
              disabled={!overwriteGenre}
              aria-label="Nuevo género"
            />
          </div>

          <!-- Etiquetas personalizadas (customTags) -->
          <div class="field-row">
            <label class="checkbox-container">
              <input type="checkbox" class="neu-checkbox" bind:checked={overwriteCustomTags} />
              <span class="field-title">Etiquetas libres</span>
            </label>
            <input
              type="text"
              class="neu-input"
              placeholder="Etiquetas separadas por coma (ej. chill, noche, acústico)…"
              bind:value={customTagsValue}
              disabled={!overwriteCustomTags}
              aria-label="Nuevas etiquetas personalizadas"
            />
          </div>

          <!-- Valoración (v3) -->
          <div class="field-row">
            <label class="checkbox-container">
              <input type="checkbox" class="neu-checkbox" bind:checked={overwriteRating} />
              <span class="field-title">Valoración</span>
            </label>
            <div class="rating-field" class:is-disabled={!overwriteRating}>
              <StarRating
                value={ratingValue}
                readonly={!overwriteRating}
                size={20}
                label="Nueva valoración"
                onChange={(v) => (ratingValue = v)}
              />
              <span class="rating-hint">
                {ratingValue ? `${ratingValue} / 5` : 'Sin valoración (se quitará)'}
              </span>
            </div>
          </div>

          <!-- Etiquetas de ordenación (v3) -->
          <div class="field-row">
            <label class="checkbox-container">
              <input type="checkbox" class="neu-checkbox" bind:checked={overwriteArtistSort} />
              <span class="field-title">Artista (orden)</span>
            </label>
            <input
              type="text"
              class="neu-input"
              placeholder="Ej. Beatles, The"
              bind:value={artistSortValue}
              disabled={!overwriteArtistSort}
              aria-label="Nueva etiqueta de ordenación del artista"
            />
          </div>

          <div class="field-row">
            <label class="checkbox-container">
              <input type="checkbox" class="neu-checkbox" bind:checked={overwriteAlbumSort} />
              <span class="field-title">Álbum (orden)</span>
            </label>
            <input
              type="text"
              class="neu-input"
              placeholder="Etiqueta de ordenación del álbum…"
              bind:value={albumSortValue}
              disabled={!overwriteAlbumSort}
              aria-label="Nueva etiqueta de ordenación del álbum"
            />
          </div>

          <div class="field-row">
            <label class="checkbox-container">
              <input type="checkbox" class="neu-checkbox" bind:checked={overwriteAlbumArtistSort} />
              <span class="field-title">Art. álbum (orden)</span>
            </label>
            <input
              type="text"
              class="neu-input"
              placeholder="Etiqueta de ordenación del artista del álbum…"
              bind:value={albumArtistSortValue}
              disabled={!overwriteAlbumArtistSort}
              aria-label="Nueva etiqueta de ordenación del artista del álbum"
            />
          </div>
        </div>

        <!-- Casilla para escribir en los archivos de audio -->
        <div class="write-file-row">
          <label class="checkbox-container">
            <input type="checkbox" class="neu-checkbox" bind:checked={writeToFile} />
            <span class="field-title">Escribir también en los archivos de audio locales</span>
          </label>
          <span class="write-file-hint">
            Actualizará las etiquetas ID3/Vorbis usando Lofty directamente en los archivos.
          </span>
        </div>

        {#if errorMsg}
          <div class="error-banner" role="alert">
            <Icon name="alert-triangle" size={15} />
            <span>{errorMsg}</span>
          </div>
        {/if}
      </div>

      <!-- Pie del modal -->
      <footer class="modal-footer">
        <NeuButton variant="default" size="sm" onclick={onClose} disabled={isSaving}>
          Cancelar
        </NeuButton>
        <NeuButton
          variant="accent"
          size="sm"
          onclick={handleSave}
          disabled={isSaving || !hasAnyFieldChecked}
        >
          <Icon name="check" size={14} />
          <span>
            {isSaving ? 'Aplicando…' : `Aplicar a ${trackIds.length} pistas`}
          </span>
        </NeuButton>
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
    max-width: 600px;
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
    font-size: var(--fs-xs);
    color: var(--text-secondary);
    margin: 0;
    line-height: 1.5;
  }

  .fields-list {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .field-row {
    display: grid;
    grid-template-columns: 160px 1fr;
    align-items: center;
    gap: var(--space-3);
  }

  .rating-field {
    display: flex;
    align-items: center;
    gap: var(--space-3);
  }

  .rating-field.is-disabled {
    opacity: 0.55;
  }

  .rating-hint {
    font-size: var(--fs-xs);
    color: var(--text-secondary);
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
    transition: opacity var(--dur-fast) var(--ease-out);
  }

  .neu-input:disabled {
    opacity: 0.35;
    cursor: not-allowed;
  }

  .neu-input:focus-visible:not(:disabled) {
    box-shadow: var(--glow-active);
  }

  .mono-input {
    font-family: var(--font-mono);
    font-variant-numeric: tabular-nums;
  }

  .write-file-row {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding-top: var(--space-2);
    border-top: 1px solid var(--divider);
  }

  .write-file-hint {
    font-size: var(--fs-xs);
    color: var(--text-muted);
    margin-left: 26px;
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

  /* Retro JP: consola de edición en lote con bordes nítidos sin relieve blando */
  :global([data-style='retro-jp']) .modal-dialog {
    background-color: var(--surface-elevated);
    border: var(--border-retro);
    box-shadow: 4px 4px 0 0 var(--shadow-hard);
    border-radius: var(--radius-panel);
  }

  :global([data-style='retro-jp']) .modal-header {
    background-color: var(--surface);
    border-bottom: 1.5px solid var(--divider);
  }

  :global([data-style='retro-jp']) .modal-title {
    font-family: var(--font-mono);
    font-size: var(--fs-md);
    text-transform: uppercase;
    letter-spacing: 0.06em;
  }

  :global([data-style='retro-jp']) .modal-footer {
    background-color: var(--surface);
    border-top: 1.5px solid var(--divider);
  }

  :global([data-style='retro-jp']) .neu-input {
    box-shadow: none;
    border: var(--control-border);
    border-color: var(--text-secondary);
    background-color: var(--surface);
    border-radius: var(--radius-sm);
    transition:
      opacity var(--dur-fast) var(--ease-out),
      border-color var(--dur-fast) var(--ease-out);
  }

  :global([data-style='retro-jp']) .neu-input:focus-visible:not(:disabled) {
    box-shadow: var(--glow-active);
    border-color: var(--brand-magenta);
  }

  :global([data-style='retro-jp']) .neu-checkbox:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='retro-jp']) .write-file-row {
    border-top: 1.5px solid var(--divider);
  }

  :global([data-style='retro-jp']) .error-banner {
    background-color: var(--surface);
    border: 1.5px solid var(--status-danger);
    border-radius: var(--radius-sm);
  }

  /* B&W: modal editorial 0px con borde 1px y campos wireframe monocromos */
  :global([data-style='bw']) .modal-backdrop {
    backdrop-filter: none;
  }

  :global([data-style='bw']) .modal-dialog {
    background-color: var(--surface-elevated);
    border: 1px solid var(--border-contrast);
    box-shadow: none;
    border-radius: var(--radius-panel);
  }

  :global([data-style='bw']) .modal-header {
    background-color: var(--surface);
    border-bottom: 1px solid var(--divider);
  }

  :global([data-style='bw']) .modal-title {
    font-family: var(--font-mono);
    font-size: var(--fs-md);
    font-weight: var(--fw-bold);
    text-transform: uppercase;
    letter-spacing: 0.06em;
  }

  :global([data-style='bw']) .modal-footer {
    background-color: var(--surface);
    border-top: 1px solid var(--divider);
  }

  :global([data-style='bw']) .field-title {
    font-family: var(--font-mono);
    font-size: var(--fs-xs);
    text-transform: uppercase;
    letter-spacing: 0.05em;
  }

  :global([data-style='bw']) .neu-input {
    box-shadow: none;
    border: 1px solid var(--divider);
    background-color: var(--surface);
    border-radius: var(--radius-sm);
    transition: none;
  }

  :global([data-style='bw']) .neu-input:disabled {
    border-style: dashed;
  }

  :global([data-style='bw']) .neu-input:focus-visible:not(:disabled) {
    box-shadow: var(--glow-active);
    border-color: var(--border-contrast);
  }

  :global([data-style='bw']) .neu-checkbox:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='bw']) .write-file-row {
    border-top: 1px solid var(--divider);
  }

  :global([data-style='bw']) .error-banner {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border: 1px solid var(--surface-contrast);
    border-radius: var(--radius-sm);
    font-family: var(--font-mono);
  }
</style>
