<script lang="ts">
  import type { FolderNode } from '../lib/ipc/types';
  import Icon from '../lib/components/Icon.svelte';

  interface Props {
    folders: FolderNode[];
    onSelectFolder: (folderPath: string, folderName: string) => void;
    onPlayFolder?: (folderPath: string) => void;
  }

  let { folders = [], onSelectFolder, onPlayFolder }: Props = $props();

  let searchQuery = $state('');

  const filteredFolders = $derived(
    searchQuery.trim().length === 0
      ? folders
      : folders.filter(
          (f) =>
            f.name.toLowerCase().includes(searchQuery.toLowerCase()) ||
            f.path.toLowerCase().includes(searchQuery.toLowerCase()),
        ),
  );
</script>

<div class="folders-view-container">
  <!-- Cabecera de la vista -->
  <header class="folders-header">
    <div class="title-block">
      <h1 class="view-title">Carpetas</h1>
      <span class="count-badge">{filteredFolders.length} carpetas</span>
    </div>

    <!-- Barra de filtro rápido -->
    <div class="search-box">
      <Icon name="search" size={15} class="search-icon" />
      <input
        type="search"
        class="neu-search-input"
        placeholder="Buscar carpeta o ruta…"
        bind:value={searchQuery}
        aria-label="Buscar carpetas"
      />
      {#if searchQuery}
        <button
          type="button"
          class="clear-search-btn"
          onclick={() => (searchQuery = '')}
          aria-label="Limpiar búsqueda"
        >
          <Icon name="close" size={13} />
        </button>
      {/if}
    </div>
  </header>

  {#if filteredFolders.length === 0}
    <div class="empty-state">
      <div class="empty-icon-ring">
        <Icon name="folder" size={40} />
      </div>
      <h2 class="empty-title">
        {searchQuery ? 'No se encontraron carpetas' : 'No hay carpetas indexadas'}
      </h2>
      <p class="empty-desc">
        {searchQuery
          ? 'Prueba con otro término de búsqueda.'
          : 'Añade raíces locales o carpetas de Google Drive para indexar tu música.'}
      </p>
    </div>
  {:else}
    <!-- Lista neumórfica de carpetas -->
    <div class="folders-list" aria-label="Lista de carpetas indexadas">
      {#each filteredFolders as folder (folder.path)}
        {@const isDrive = folder.rootKind === 'drive'}
        <div
          class="folder-card"
          role="button"
          tabindex="0"
          onclick={() => onSelectFolder(folder.path, folder.name)}
          onkeydown={(e) => {
            if (e.key === 'Enter' || e.key === ' ') {
              e.preventDefault();
              onSelectFolder(folder.path, folder.name);
            }
          }}
          aria-label="Carpeta {folder.name}, {folder.trackCount} pistas, {isDrive
            ? 'Google Drive'
            : 'Local'}"
        >
          <!-- Icono de la carpeta -->
          <div class="folder-icon-frame" class:is-drive={isDrive}>
            <Icon name={isDrive ? 'cloud' : 'folder'} size={24} />
          </div>

          <!-- Información principal de la carpeta -->
          <div class="folder-details">
            <div class="folder-title-row">
              <span class="folder-name" title={folder.name}>{folder.name}</span>
              <span class="kind-badge" class:is-drive={isDrive}>
                {isDrive ? 'Google Drive' : 'Local'}
              </span>
            </div>
            <span class="folder-path mono-path" title={folder.path}>{folder.path}</span>
          </div>

          <!-- Conteo de pistas y botón de play -->
          <div class="folder-meta-actions">
            <span class="track-count-badge mono-num">
              {folder.trackCount}
              {folder.trackCount === 1 ? 'pista' : 'pistas'}
            </span>

            {#if onPlayFolder}
              <button
                type="button"
                class="play-folder-btn"
                onclick={(e) => {
                  e.stopPropagation();
                  onPlayFolder?.(folder.path);
                }}
                aria-label="Reproducir carpeta {folder.name}"
                title="Reproducir carpeta"
              >
                <Icon name="play" size={14} />
              </button>
            {/if}
          </div>
        </div>
      {/each}
    </div>
  {/if}
</div>

<style>
  .folders-view-container {
    display: flex;
    flex-direction: column;
    height: 100%;
    width: 100%;
    padding: var(--space-5) var(--space-6);
    box-sizing: border-box;
    overflow-y: auto;
    user-select: none;
    background-color: var(--surface);
  }

  .folders-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
    margin-bottom: var(--space-5);
    flex-wrap: wrap;
  }

  .title-block {
    display: flex;
    align-items: baseline;
    gap: var(--space-3);
  }

  .view-title {
    font-size: var(--fs-xl);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
    margin: 0;
    letter-spacing: -0.02em;
  }

  .count-badge {
    font-size: var(--fs-xs);
    font-family: var(--font-mono);
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }

  .search-box {
    display: flex;
    align-items: center;
    position: relative;
    width: 260px;
  }

  :global(.search-box .search-icon) {
    position: absolute;
    left: var(--space-3);
    color: var(--text-muted);
    pointer-events: none;
  }

  .neu-search-input {
    width: 100%;
    height: 36px;
    padding: 0 var(--space-6) 0 var(--space-6);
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

  .neu-search-input:focus-visible {
    box-shadow: var(--glow-active);
  }

  .clear-search-btn {
    position: absolute;
    right: var(--space-2);
    background: none;
    border: none;
    color: var(--text-muted);
    cursor: pointer;
    padding: var(--space-1);
    display: flex;
    align-items: center;
    justify-content: center;
    border-radius: var(--radius-round);
  }

  .clear-search-btn:hover {
    color: var(--text-primary);
  }

  /* Lista de tarjetas neumórficas */
  .folders-list {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    padding-bottom: var(--space-6);
  }

  .folder-card {
    display: flex;
    align-items: center;
    gap: var(--space-4);
    padding: var(--space-3) var(--space-4);
    background-color: var(--surface);
    border-radius: var(--radius-control);
    box-shadow: var(--neu-raised-sm);
    cursor: pointer;
    box-sizing: border-box;
    transition: transform var(--dur-fast) var(--ease-out);
  }

  .folder-card:hover {
    transform: translateY(-1px);
    background-color: var(--surface-row-hover);
  }

  .folder-card:focus-visible {
    outline: none;
    box-shadow: var(--glow-active);
  }

  .folder-icon-frame {
    width: 44px;
    height: 44px;
    border-radius: var(--radius-sm);
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--brand-magenta);
    flex-shrink: 0;
  }

  .folder-icon-frame.is-drive {
    color: var(--text-accent);
  }

  .folder-details {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    flex: 1;
    min-width: 0;
  }

  .folder-title-row {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  .folder-name {
    font-size: var(--fs-md);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .kind-badge {
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
    padding: 2px 8px;
    border-radius: var(--radius-sm);
    background-color: var(--surface-row-active);
    color: var(--text-secondary);
  }

  .kind-badge.is-drive {
    background-color: var(--brand-magenta-subtle);
    color: var(--brand-magenta);
  }

  .mono-path {
    font-family: var(--font-mono);
    font-size: var(--fs-xs);
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .folder-meta-actions {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    flex-shrink: 0;
  }

  .track-count-badge {
    font-family: var(--font-mono);
    font-size: var(--fs-xs);
    color: var(--text-secondary);
    background-color: var(--surface-row-hover);
    padding: 4px 10px;
    border-radius: var(--radius-sm);
    font-variant-numeric: tabular-nums;
  }

  .play-folder-btn {
    width: 32px;
    height: 32px;
    border-radius: var(--radius-round);
    border: none;
    background-color: var(--surface);
    box-shadow: var(--neu-raised-sm);
    color: var(--text-primary);
    display: flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    transition:
      transform var(--dur-fast) var(--ease-out),
      background-color var(--dur-fast) var(--ease-out);
  }

  .play-folder-btn:hover {
    background-color: var(--brand-magenta);
    color: var(--text-primary);
    transform: scale(1.08);
  }

  .play-folder-btn:active {
    transform: scale(0.95);
  }

  /* Estado vacío */
  .empty-state {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    margin: auto;
    padding: var(--space-7) var(--space-4);
    text-align: center;
  }

  .empty-icon-ring {
    width: 80px;
    height: 80px;
    border-radius: var(--radius-round);
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--text-muted);
    margin-bottom: var(--space-4);
  }

  .empty-title {
    font-size: var(--fs-lg);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
    margin: 0 0 var(--space-2) 0;
  }

  .empty-desc {
    font-size: var(--fs-sm);
    color: var(--text-secondary);
    max-width: 400px;
    margin: 0;
    line-height: 1.5;
  }

  /* Retro JP: cabecera técnica y filas planas sin box-shadow */
  :global([data-style='retro-jp']) .folders-header {
    padding-bottom: var(--space-4);
    border-bottom: 1.5px solid var(--divider);
  }

  :global([data-style='retro-jp']) .view-title {
    font-size: var(--fs-lg);
    text-transform: uppercase;
    letter-spacing: 0.05em;
  }

  :global([data-style='retro-jp']) .count-badge {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    padding: 2px 10px;
    border-radius: 999px;
    font-weight: var(--fw-bold);
    letter-spacing: 0.04em;
  }

  :global([data-style='retro-jp']) .neu-search-input {
    box-shadow: none;
    border: var(--control-border);
    border-color: var(--text-secondary);
    background-color: var(--surface-elevated);
    border-radius: 999px;
    transition: border-color var(--dur-fast) var(--ease-out);
  }

  :global([data-style='retro-jp']) .neu-search-input:focus-visible {
    box-shadow: var(--glow-active);
    border-color: var(--brand-magenta);
  }

  :global([data-style='retro-jp']) .clear-search-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='retro-jp']) .folders-list {
    gap: var(--space-2);
  }

  :global([data-style='retro-jp']) .folder-card {
    box-shadow: var(--neu-flat);
    background-color: var(--surface-elevated);
    border: var(--border-retro);
    border-radius: var(--radius-panel);
    transition:
      background-color var(--dur-fast) var(--ease-out),
      border-color var(--dur-fast) var(--ease-out);
  }

  :global([data-style='retro-jp']) .folder-card:hover {
    transform: none;
    background-color: var(--surface-row-hover);
    border-color: var(--brand-magenta);
    box-shadow: var(--neu-flat);
  }

  :global([data-style='retro-jp']) .folder-card:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='retro-jp']) .folder-icon-frame {
    box-shadow: none;
    border: var(--border-retro);
    background-color: var(--surface);
    border-radius: var(--radius-sm);
  }

  :global([data-style='retro-jp']) .folder-icon-frame.is-drive {
    border-color: var(--brand-magenta);
    color: var(--brand-magenta);
  }

  :global([data-style='retro-jp']) .kind-badge {
    border-radius: 999px;
    border: 1px solid var(--divider);
    background-color: var(--surface);
    font-family: var(--font-mono);
    text-transform: uppercase;
    letter-spacing: 0.05em;
    font-size: 10px;
  }

  :global([data-style='retro-jp']) .kind-badge.is-drive {
    background-color: var(--brand-magenta-subtle);
    border-color: var(--brand-magenta);
    color: var(--text-accent);
  }

  :global([data-style='retro-jp']) .track-count-badge {
    border-radius: 999px;
    border: 1px solid var(--divider);
    background-color: var(--surface);
    color: var(--text-secondary);
  }

  :global([data-style='retro-jp']) .play-folder-btn {
    box-shadow: none;
    border: 1.5px solid var(--surface-contrast);
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
  }

  :global([data-style='retro-jp']) .play-folder-btn:hover {
    background-color: var(--brand-magenta);
    border-color: var(--brand-magenta);
    color: var(--surface);
    transform: scale(1.06);
  }

  :global([data-style='retro-jp']) .play-folder-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='retro-jp']) .empty-icon-ring {
    box-shadow: none;
    border: var(--border-retro);
    background-color: var(--surface-elevated);
  }

  /* B&W: rejilla editorial 1px, filas SIEMPRE planas (--neu-flat) y contadores mono */
  :global([data-style='bw']) .folders-header {
    padding-bottom: var(--space-4);
    border-bottom: 1px solid var(--divider);
  }

  :global([data-style='bw']) .view-title {
    font-family: var(--font-display);
    font-size: 28px;
    font-weight: 800;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    line-height: 1.1;
    -webkit-text-stroke: var(--outline-stroke-width, 1.15px) var(--text-primary);
    -webkit-text-fill-color: transparent;
    color: transparent;
  }

  :global([data-style='bw'][data-contrast='high']) .view-title {
    -webkit-text-stroke: 0px transparent;
    -webkit-text-fill-color: var(--text-primary);
    color: var(--text-primary);
  }

  :global([data-style='bw']) .count-badge {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    padding: 2px 8px;
    border-radius: var(--radius-sm);
    font-family: var(--font-mono);
    font-weight: var(--fw-bold);
    text-transform: uppercase;
    letter-spacing: 0.06em;
  }

  :global([data-style='bw']) .neu-search-input {
    box-shadow: none;
    border: 1px solid var(--divider);
    background-color: var(--surface-elevated);
    border-radius: var(--radius-sm);
    font-family: var(--font-mono);
  }

  :global([data-style='bw']) .neu-search-input:focus-visible {
    box-shadow: var(--glow-active);
    border-color: var(--border-contrast);
  }

  :global([data-style='bw']) .clear-search-btn {
    border-radius: var(--radius-sm);
  }

  :global([data-style='bw']) .clear-search-btn:hover {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
  }

  :global([data-style='bw']) .clear-search-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='bw']) .folders-list {
    gap: 0;
    border-top: 1px solid var(--divider);
  }

  :global([data-style='bw']) .folder-card {
    box-shadow: var(--neu-flat);
    background-color: transparent;
    border: none;
    border-bottom: 1px solid var(--divider);
    border-left: 3px solid transparent;
    border-radius: var(--radius-sm);
    transition: none;
  }

  :global([data-style='bw']) .folder-card:hover {
    transform: none;
    background-color: var(--surface-row-hover);
    border-left-color: var(--surface-contrast);
    box-shadow: var(--neu-flat);
  }

  :global([data-style='bw']) .folder-card:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='bw']) .folder-icon-frame {
    box-shadow: none;
    border: 1px solid var(--divider);
    background-color: var(--surface-elevated);
    border-radius: var(--radius-sm);
    color: var(--text-primary);
  }

  :global([data-style='bw']) .folder-icon-frame.is-drive {
    border-color: var(--border-contrast);
    color: var(--text-primary);
  }

  :global([data-style='bw']) .kind-badge {
    border-radius: var(--radius-sm);
    border: 1px solid var(--divider);
    background-color: transparent;
    color: var(--text-secondary);
    font-family: var(--font-mono);
    text-transform: uppercase;
    letter-spacing: 0.06em;
    font-size: 10px;
  }

  :global([data-style='bw']) .kind-badge.is-drive {
    background-color: var(--surface-contrast);
    border-color: var(--surface-contrast);
    color: var(--text-on-contrast);
  }

  :global([data-style='bw']) .track-count-badge {
    border-radius: var(--radius-sm);
    border: 1px solid var(--divider);
    background-color: var(--surface-elevated);
    color: var(--text-primary);
    font-family: var(--font-mono);
    font-variant-numeric: tabular-nums;
  }

  :global([data-style='bw']) .play-folder-btn {
    box-shadow: none;
    border: 1px solid var(--surface-contrast);
    border-radius: var(--radius-control);
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    transition: none;
  }

  :global([data-style='bw']) .play-folder-btn:hover {
    background-color: var(--surface);
    border-color: var(--border-contrast);
    color: var(--text-primary);
    transform: none;
  }

  :global([data-style='bw']) .play-folder-btn:active {
    transform: none;
  }

  :global([data-style='bw']) .play-folder-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='bw']) .empty-icon-ring {
    box-shadow: none;
    border: 1px solid var(--divider);
    border-radius: var(--radius-sm);
    background-color: var(--surface-elevated);
    color: var(--text-primary);
  }
</style>
