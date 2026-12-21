<script module lang="ts">
  /** Separadores peligrosos: dividirían nombres legítimos (AC/DC, Simon & Garfunkel). */
  const RISKY_SEPARATORS: Readonly<Record<string, string>> = {
    '/': 'Con «/» nombres como AC/DC se dividirían en dos artistas.',
    '&': 'Con «&» nombres como Simon & Garfunkel se dividirían en dos artistas.',
  };

  /** Avisos para los separadores de artista que contienen `/` o `&` (ignorando espacios). */
  export function artistSeparatorWarnings(separators: string[]): string[] {
    const warnings: string[] = [];
    for (const sep of separators) {
      const key = sep.trim();
      if (key in RISKY_SEPARATORS && !warnings.includes(RISKY_SEPARATORS[key])) {
        warnings.push(RISKY_SEPARATORS[key]);
      }
    }
    return warnings;
  }

  /** Añade un separador (los espacios cuentan) evitando vacíos y duplicados exactos. */
  export function addSeparator(list: string[], value: string): string[] {
    if (value.length === 0 || value.trim().length === 0) return list;
    if (list.includes(value)) return list;
    return [...list, value];
  }

  export function removeSeparator(list: string[], value: string): string[] {
    return list.filter((s) => s !== value);
  }

  /** Limita un número entero al rango indicado; valores no numéricos devuelven `fallback`. */
  export function clampInt(raw: string, min: number, max: number, fallback: number): number {
    const n = parseInt(raw, 10);
    if (Number.isNaN(n)) return fallback;
    return Math.min(max, Math.max(min, n));
  }
</script>

<script lang="ts">
  import { DEFAULT_SETTINGS, pickFolderDialog } from '../../ipc';
  import { settingsStore } from '../../stores';
  import { LIBRARY_COLUMN_OPTIONS, tableColumnsStore } from '../../stores/table-columns.svelte';
  import NeuPanel from '../NeuPanel.svelte';
  import NeuToggle from '../NeuToggle.svelte';
  import NeuButton from '../NeuButton.svelte';
  import Icon from '../Icon.svelte';
  import DuplicatesManager from '../DuplicatesManager.svelte';

  let showDuplicates = $state(false);
  let saveError = $state<string | null>(null);
  let newArtistSep = $state('');
  let newGenreSep = $state('');

  const settings = $derived(settingsStore.settings);
  const excluded = $derived(settings.libraryExcludedPaths ?? []);
  const artistSeparators = $derived(settings.artistSeparators ?? []);
  const genreSeparators = $derived(settings.genreSeparators ?? []);
  const warnings = $derived(artistSeparatorWarnings(artistSeparators));

  async function save(partial: Parameters<typeof settingsStore.update>[0]) {
    saveError = null;
    try {
      await settingsStore.update(partial);
    } catch (err) {
      saveError = (err as Error)?.message || 'No se pudo guardar el ajuste.';
    }
  }

  async function addExcludedFolder() {
    try {
      const folder = await pickFolderDialog();
      if (!folder || excluded.includes(folder)) return;
      await save({ libraryExcludedPaths: [...excluded, folder] });
    } catch (err) {
      saveError = (err as Error)?.message || 'No se pudo abrir el selector de carpetas.';
    }
  }

  function removeExcluded(path: string) {
    void save({ libraryExcludedPaths: excluded.filter((p) => p !== path) });
  }

  function addArtistSeparator() {
    const next = addSeparator(artistSeparators, newArtistSep);
    newArtistSep = '';
    if (next !== artistSeparators) void save({ artistSeparators: next });
  }

  function addGenreSeparator() {
    const next = addSeparator(genreSeparators, newGenreSep);
    newGenreSep = '';
    if (next !== genreSeparators) void save({ genreSeparators: next });
  }

  function handleSepKeydown(e: KeyboardEvent, add: () => void) {
    if (e.key === 'Enter') {
      e.preventDefault();
      add();
    }
  }

  function numberHandler(
    field: 'minTrackDurationS' | 'minTrackSizeKb' | 'playCountThresholdPct' | 'playCountMinSeconds',
    min: number,
    max: number,
  ) {
    return (e: Event) => {
      const input = e.currentTarget as HTMLInputElement;
      const fallback = (settings[field] ?? DEFAULT_SETTINGS[field] ?? 0) as number;
      const value = clampInt(input.value, min, max, fallback);
      input.value = String(value);
      void save({ [field]: value });
    };
  }
</script>

<section class="settings-section" id="settings-library" aria-labelledby="settings-library-title">
  <NeuPanel variant="raised" padding="md">
    <div class="section-title-wrap">
      <Icon name="folder" size={20} />
      <h2 class="section-title" id="settings-library-title">Biblioteca</h2>
    </div>

    {#if saveError}
      <div class="inline-error" role="alert">
        <Icon name="alert-triangle" size={14} />
        <span>{saveError}</span>
      </div>
    {/if}

    <!-- Exclusiones -->
    <div class="setting-block">
      <div class="setting-text">
        <span class="setting-name">Carpetas excluidas</span>
        <span class="setting-hint">
          El escáner ignora estas carpetas y todas sus subcarpetas. No se borra nada del disco.
        </span>
      </div>
      {#if excluded.length === 0}
        <p class="empty-hint">No hay carpetas excluidas.</p>
      {:else}
        <ul class="path-list">
          {#each excluded as path (path)}
            <li class="path-row">
              <span class="path-text" title={path}>{path}</span>
              <button
                type="button"
                class="icon-btn"
                onclick={() => removeExcluded(path)}
                aria-label="Quitar la exclusión de {path}"
                title="Quitar exclusión"
              >
                <Icon name="close" size={13} />
              </button>
            </li>
          {/each}
        </ul>
      {/if}
      <div class="block-actions">
        <NeuButton variant="default" size="sm" onclick={addExcludedFolder}>
          <Icon name="plus" size={13} />
          <span>Añadir carpeta a excluir…</span>
        </NeuButton>
      </div>
    </div>

    <!-- Mínimos de duración y tamaño -->
    <div class="setting-row">
      <div class="setting-text">
        <span class="setting-name">Duración mínima de pista (s)</span>
        <span class="setting-hint">0 = sin mínimo. Las pistas más cortas no se indexan.</span>
      </div>
      <input
        type="number"
        min="0"
        max="3600"
        class="neu-input num-input"
        value={settings.minTrackDurationS ?? 0}
        onchange={numberHandler('minTrackDurationS', 0, 3600)}
        aria-label="Duración mínima de pista en segundos"
      />
    </div>

    <div class="setting-row">
      <div class="setting-text">
        <span class="setting-name">Tamaño mínimo de archivo (KB)</span>
        <span class="setting-hint">0 = sin mínimo. Los archivos más pequeños no se indexan.</span>
      </div>
      <input
        type="number"
        min="0"
        max="1048576"
        class="neu-input num-input"
        value={settings.minTrackSizeKb ?? 0}
        onchange={numberHandler('minTrackSizeKb', 0, 1048576)}
        aria-label="Tamaño mínimo de archivo en kilobytes"
      />
    </div>

    <!-- Separadores de artistas -->
    <div class="setting-block">
      <div class="setting-text">
        <span class="setting-name">Separadores de artistas</span>
        <span class="setting-hint">
          Dividen «A feat. B» en varios artistas. Los espacios cuentan (p. ej. « feat. »).
        </span>
      </div>
      <ul class="chip-list" aria-label="Separadores de artistas actuales">
        {#each artistSeparators as sep (sep)}
          <li class="chip">
            <code class="chip-text">“{sep}”</code>
            <button
              type="button"
              class="chip-remove"
              onclick={() => save({ artistSeparators: removeSeparator(artistSeparators, sep) })}
              aria-label="Quitar el separador “{sep}”"
            >
              <Icon name="close" size={10} />
            </button>
          </li>
        {/each}
      </ul>
      {#if warnings.length > 0}
        <div class="warning-box" role="alert" data-warning="separators">
          <Icon name="alert-triangle" size={14} />
          <div class="warning-lines">
            {#each warnings as w (w)}
              <span>{w}</span>
            {/each}
            <span>Por defecto «/» y «&amp;» no están incluidos por esta razón.</span>
          </div>
        </div>
      {/if}
      <div class="add-row">
        <input
          type="text"
          class="neu-input"
          placeholder="Nuevo separador, p. ej. ' con '"
          bind:value={newArtistSep}
          onkeydown={(e) => handleSepKeydown(e, addArtistSeparator)}
          aria-label="Nuevo separador de artistas"
        />
        <NeuButton variant="default" size="sm" onclick={addArtistSeparator}>Añadir</NeuButton>
        <NeuButton
          variant="ghost"
          size="sm"
          onclick={() => save({ artistSeparators: [...DEFAULT_SETTINGS.artistSeparators!] })}
        >
          Restablecer
        </NeuButton>
      </div>
    </div>

    <!-- Separadores de géneros -->
    <div class="setting-block">
      <div class="setting-text">
        <span class="setting-name">Separadores de géneros</span>
        <span class="setting-hint">Dividen «Rock/Pop» en varios géneros normalizados.</span>
      </div>
      <ul class="chip-list" aria-label="Separadores de géneros actuales">
        {#each genreSeparators as sep (sep)}
          <li class="chip">
            <code class="chip-text">“{sep}”</code>
            <button
              type="button"
              class="chip-remove"
              onclick={() => save({ genreSeparators: removeSeparator(genreSeparators, sep) })}
              aria-label="Quitar el separador “{sep}”"
            >
              <Icon name="close" size={10} />
            </button>
          </li>
        {/each}
      </ul>
      <div class="add-row">
        <input
          type="text"
          class="neu-input"
          placeholder="Nuevo separador, p. ej. ' / '"
          bind:value={newGenreSep}
          onkeydown={(e) => handleSepKeydown(e, addGenreSeparator)}
          aria-label="Nuevo separador de géneros"
        />
        <NeuButton variant="default" size="sm" onclick={addGenreSeparator}>Añadir</NeuButton>
        <NeuButton
          variant="ghost"
          size="sm"
          onclick={() => save({ genreSeparators: [...DEFAULT_SETTINGS.genreSeparators!] })}
        >
          Restablecer
        </NeuButton>
      </div>
      <p class="setting-hint">
        Tras cambiar los separadores, vuelve a escanear la biblioteca para aplicarlos.
      </p>
    </div>

    <!-- Interruptores -->
    <div class="setting-row">
      <div class="setting-text">
        <span class="setting-name">Vigilar carpetas</span>
        <span class="setting-hint">
          Detecta archivos nuevos o cambiados al instante; el reescaneo periódico sigue de respaldo.
        </span>
      </div>
      <NeuToggle
        checked={settings.watchFolders ?? true}
        ariaLabel="Vigilar carpetas de la biblioteca"
        onchange={(v) => save({ watchFolders: v })}
      />
    </div>

    <div class="setting-row">
      <div class="setting-text">
        <span class="setting-name">Portadas de carpeta</span>
        <span class="setting-hint">
          Usa cover.jpg o folder.jpg cuando la pista no tiene portada incrustada.
        </span>
      </div>
      <NeuToggle
        checked={settings.useFolderCovers ?? true}
        ariaLabel="Usar portadas de carpeta"
        onchange={(v) => save({ useFolderCovers: v })}
      />
    </div>

    <div class="setting-row">
      <div class="setting-text">
        <span class="setting-name">Orden natural</span>
        <span class="setting-hint">Ordena «Pista 2» antes que «Pista 10».</span>
      </div>
      <NeuToggle
        checked={settings.naturalSort ?? true}
        ariaLabel="Orden natural de textos"
        onchange={(v) => save({ naturalSort: v })}
      />
    </div>

    <!-- Umbral de escucha -->
    <div class="setting-row">
      <div class="setting-text">
        <span class="setting-name">Umbral de escucha (% de la duración)</span>
        <span class="setting-hint">Una reproducción cuenta al alcanzar este porcentaje…</span>
      </div>
      <input
        type="number"
        min="1"
        max="100"
        class="neu-input num-input"
        value={settings.playCountThresholdPct ?? 50}
        onchange={numberHandler('playCountThresholdPct', 1, 100)}
        aria-label="Porcentaje de la duración para contar una escucha"
      />
    </div>

    <div class="setting-row">
      <div class="setting-text">
        <span class="setting-name">Umbral de escucha (segundos)</span>
        <span class="setting-hint"
          >…o estos segundos, lo que ocurra antes. Por debajo es un salto.</span
        >
      </div>
      <input
        type="number"
        min="1"
        max="600"
        class="neu-input num-input"
        value={settings.playCountMinSeconds ?? 30}
        onchange={numberHandler('playCountMinSeconds', 1, 600)}
        aria-label="Segundos de reproducción para contar una escucha"
      />
    </div>

    <!-- Columnas visibles en listas locales (Canciones, Carpetas, Playlists) -->
    <div class="setting-block setting-row-searchable">
      <div class="columns-header-row">
        <div class="setting-text">
          <span class="setting-name">Columnas visibles en listas</span>
          <span class="setting-hint">
            Elige qué columnas mostrar en Canciones, Carpetas, Favoritos y Playlists.
          </span>
        </div>
        <NeuButton variant="ghost" size="sm" onclick={() => tableColumnsStore.reset()}>
          Restablecer
        </NeuButton>
      </div>
      <div class="columns-toggle-grid" role="group" aria-label="Columnas visibles en listas">
        {#each LIBRARY_COLUMN_OPTIONS as col (col.key)}
          {@const active = tableColumnsStore.visible[col.key]}
          <button
            type="button"
            class="col-toggle-pill"
            class:is-active={active}
            aria-pressed={active}
            onclick={() => tableColumnsStore.toggle(col.key)}
          >
            <Icon name={active ? 'check' : 'plus'} size={12} />
            <span>{col.label}</span>
          </button>
        {/each}
      </div>
    </div>

    <!-- Duplicados y perdidas -->
    <div class="setting-row">
      <div class="setting-text">
        <span class="setting-name">Duplicados y archivos perdidos</span>
        <span class="setting-hint">
          Revisa pistas repetidas y purga las que ya no existen. Nunca se borran archivos del disco.
        </span>
      </div>
      <NeuButton variant="default" size="sm" onclick={() => (showDuplicates = true)}>
        <Icon name="refresh" size={13} />
        <span>Gestionar…</span>
      </NeuButton>
    </div>
  </NeuPanel>
</section>

<DuplicatesManager open={showDuplicates} onClose={() => (showDuplicates = false)} />

<style>
  .settings-section {
    width: 100%;
  }

  .section-title-wrap {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    color: var(--brand-magenta);
    margin-bottom: var(--space-3);
  }

  .section-title {
    font-size: var(--fs-md);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
    margin: 0;
  }

  .setting-row,
  .setting-block {
    padding: var(--space-3) 0;
    border-top: 1px solid var(--divider);
  }

  .setting-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
  }

  .setting-block {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .setting-text {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .setting-name {
    font-size: var(--fs-sm);
    font-weight: var(--fw-medium);
    color: var(--text-primary);
  }

  .setting-hint {
    font-size: var(--fs-xs);
    color: var(--text-secondary);
    margin: 0;
  }

  .empty-hint {
    margin: 0;
    font-size: var(--fs-xs);
    color: var(--text-secondary);
    font-style: italic;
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

  .num-input {
    width: 110px;
    flex-shrink: 0;
    text-align: right;
    font-family: var(--font-mono);
    font-variant-numeric: tabular-nums;
  }

  .path-list,
  .chip-list {
    list-style: none;
    margin: 0;
    padding: 0;
  }

  .path-list {
    display: flex;
    flex-direction: column;
  }

  /* Filas planas (--neu-flat) */
  .path-row {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-height: 34px;
    border-bottom: 1px solid var(--divider);
    box-shadow: var(--neu-flat);
  }

  .path-text {
    flex: 1;
    min-width: 0;
    font-family: var(--font-mono);
    font-size: var(--fs-xs);
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .icon-btn,
  .chip-remove {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    cursor: pointer;
    border-radius: var(--radius-round);
  }

  .icon-btn {
    width: 26px;
    height: 26px;
  }

  .icon-btn:hover,
  .chip-remove:hover {
    color: var(--status-danger);
  }

  .icon-btn:focus-visible,
  .chip-remove:focus-visible {
    outline: none;
    box-shadow: var(--glow-active);
  }

  .block-actions,
  .add-row {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    flex-wrap: wrap;
  }

  .add-row .neu-input {
    flex: 1;
    min-width: 160px;
  }

  .chip-list {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }

  .columns-header-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    flex-wrap: wrap;
  }

  .columns-toggle-grid {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    margin-top: var(--space-1);
  }

  .col-toggle-pill {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 5px 10px;
    border-radius: var(--radius-control);
    border: var(--control-border);
    background-color: var(--surface);
    box-shadow: var(--neu-raised-sm);
    color: var(--text-muted);
    font-family: var(--font-sans);
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
    cursor: pointer;
    transition:
      color var(--dur-fast) var(--ease-out),
      background-color var(--dur-fast) var(--ease-out),
      transform var(--dur-fast) var(--ease-out);
  }

  .col-toggle-pill:hover {
    color: var(--text-primary);
    transform: translateY(-1px);
  }

  .col-toggle-pill.is-active {
    color: var(--brand-magenta-soft);
    background-color: var(--brand-magenta-subtle);
    font-weight: var(--fw-bold);
  }

  :global([data-style='bw']) .col-toggle-pill {
    box-shadow: none;
    border: 1px solid var(--divider);
    border-radius: var(--radius-sm);
  }

  :global([data-style='bw']) .col-toggle-pill.is-active {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border-color: var(--surface-contrast);
  }

  .chip {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
    padding: 2px var(--space-2);
    border-radius: var(--radius-control);
    background-color: var(--surface-row-hover);
    border: var(--control-border);
  }

  .chip-text {
    font-family: var(--font-mono);
    font-size: var(--fs-xs);
    color: var(--text-primary);
    white-space: pre;
  }

  .chip-remove {
    width: 18px;
    height: 18px;
  }

  .warning-box,
  .inline-error {
    display: flex;
    align-items: flex-start;
    gap: var(--space-2);
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-control);
    background-color: var(--surface-row-hover);
    font-size: var(--fs-xs);
  }

  .warning-box {
    color: var(--status-warning);
  }

  .inline-error {
    color: var(--status-danger);
    margin-bottom: var(--space-2);
  }

  .warning-lines {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  :global([data-style='retro-jp']) .section-title {
    font-family: var(--font-mono);
    font-size: var(--fs-sm);
    text-transform: uppercase;
    letter-spacing: 0.07em;
  }

  :global([data-style='retro-jp']) .neu-input {
    box-shadow: none;
    border: var(--control-border);
    border-color: var(--text-secondary);
    border-radius: var(--radius-sm);
  }

  :global([data-style='retro-jp']) .chip {
    background-color: var(--surface);
    border-color: var(--text-secondary);
  }

  :global([data-style='bw']) .section-title-wrap {
    color: var(--text-primary);
  }

  :global([data-style='bw']) .section-title {
    font-family: var(--font-mono);
    font-size: var(--fs-sm);
    font-weight: var(--fw-bold);
    text-transform: uppercase;
    letter-spacing: 0.08em;
  }

  :global([data-style='bw']) .neu-input {
    box-shadow: none;
    border: 1px solid var(--divider);
    border-radius: var(--radius-sm);
  }

  :global([data-style='bw']) .chip {
    background-color: var(--surface);
    border: 1px solid var(--divider);
    border-radius: var(--radius-sm);
  }

  :global([data-style='bw']) .warning-box {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
  }
</style>
