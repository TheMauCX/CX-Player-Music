<script lang="ts">
  import NeuInput from './NeuInput.svelte';
  import WindowControls from './WindowControls.svelte';
  import Icon from './Icon.svelte';
  import { loadSearchHistory, pushSearchHistory, removeSearchHistoryItem } from '../search-history';
  import logoUrl from '../../../assets/brand/logo-mark.png';

  const LIBRARY_SEARCH_HISTORY_KEY = 'cx-search-history-library';

  interface Props {
    searchQuery?: string;
    activeView?: string;
    canGoBack?: boolean;
    canGoForward?: boolean;
    onGoBack?: () => void;
    onGoForward?: () => void;
    onSearch?: (query: string) => void;
    onNavigate?: (view: string) => void;
  }

  let {
    searchQuery = '',
    activeView = 'library',
    canGoBack = false,
    canGoForward = false,
    onGoBack,
    onGoForward,
    onSearch,
    onNavigate,
  }: Props = $props();

  let debounceTimer: ReturnType<typeof setTimeout> | null = null;
  let historySaveTimer: ReturnType<typeof setTimeout> | null = null;
  let searchHistory = $state<string[]>(loadSearchHistory(LIBRARY_SEARCH_HISTORY_KEY));
  let historyOpen = $state(false);

  function handleSearchInput(val: string) {
    if (debounceTimer) clearTimeout(debounceTimer);
    if (historySaveTimer) clearTimeout(historySaveTimer);
    if (!val) {
      onSearch?.('');
      return;
    }
    debounceTimer = setTimeout(() => {
      onSearch?.(val);
    }, 120);
    if (val.trim().length >= 2) {
      historySaveTimer = setTimeout(() => {
        searchHistory = pushSearchHistory(LIBRARY_SEARCH_HISTORY_KEY, val);
      }, 900);
    }
  }

  function selectHistoryQuery(term: string) {
    if (debounceTimer) clearTimeout(debounceTimer);
    if (historySaveTimer) clearTimeout(historySaveTimer);
    searchHistory = pushSearchHistory(LIBRARY_SEARCH_HISTORY_KEY, term);
    historyOpen = false;
    onSearch?.(term);
  }

  function removeHistoryTerm(term: string) {
    searchHistory = removeSearchHistoryItem(LIBRARY_SEARCH_HISTORY_KEY, term);
  }

  $effect(() => {
    return () => {
      if (debounceTimer) clearTimeout(debounceTimer);
      if (historySaveTimer) clearTimeout(historySaveTimer);
    };
  });
</script>

<header class="topbar-shell" data-tauri-drag-region>
  <!-- Brand logo and app name -->
  <div class="topbar-brand" data-tauri-drag-region>
    <button
      type="button"
      class="brand-button"
      onclick={() => onNavigate?.('library')}
      aria-label="Ir a la biblioteca"
    >
      <img src={logoUrl} alt="Logo CX Player" class="brand-logo-img" width="36" height="36" />
      <span class="brand-title">CX Player</span>
    </button>
  </div>

  <!-- Center Search Bar + Back/Forward history -->
  <div class="topbar-center">
    {#if onGoBack || onGoForward}
      <div class="nav-history-controls" role="group" aria-label="Historial de navegación">
        <button
          type="button"
          class="history-nav-btn"
          disabled={!canGoBack}
          onclick={() => onGoBack?.()}
          aria-label="Volver atrás (Alt+Izquierda)"
          title="Atrás (Alt+←)"
        >
          <Icon name="arrow-left" size={14} />
        </button>
        <button
          type="button"
          class="history-nav-btn"
          disabled={!canGoForward}
          onclick={() => onGoForward?.()}
          aria-label="Ir adelante (Alt+Derecha)"
          title="Adelante (Alt+→)"
        >
          <Icon name="arrow-right" size={14} />
        </button>
      </div>
    {/if}

    <div
      class="topbar-search"
      onfocusin={() => (historyOpen = true)}
      onfocusout={(e) => {
        const next = e.relatedTarget as Node | null;
        if (!next || !(e.currentTarget as HTMLElement).contains(next)) {
          historyOpen = false;
        }
      }}
    >
      <NeuInput
        value={searchQuery}
        placeholder="Buscar canciones, artistas, álbumes… (ej. MauCX, Canción)"
        clearable
        ariaLabel="Buscar en biblioteca"
        oninput={handleSearchInput}
      >
        <Icon name="search" size={16} />
      </NeuInput>

      {#if historyOpen && searchHistory.length > 0 && !searchQuery.trim()}
        <div class="search-history-dropdown" role="listbox" aria-label="Búsquedas recientes">
          <div class="history-dd-header">Recientes</div>
          {#each searchHistory as term (term)}
            <div class="history-dd-row">
              <button
                type="button"
                class="history-dd-item"
                onclick={() => selectHistoryQuery(term)}
              >
                <Icon name="refresh" size={13} />
                <span>{term}</span>
              </button>
              <button
                type="button"
                class="history-dd-remove"
                aria-label="Eliminar {term} del historial"
                onclick={() => removeHistoryTerm(term)}
              >
                <Icon name="close" size={12} />
              </button>
            </div>
          {/each}
        </div>
      {/if}
    </div>
  </div>

  <!-- Right Actions: View shortcuts y controles de ventana (tema en Ajustes) -->
  <div class="topbar-actions" data-tauri-drag-region>
    <!-- Quick view switch (Mini ya está en PlayerBar para evitar botones duplicados) -->
    <div class="view-toggles">
      <button
        type="button"
        class="view-pill-btn"
        class:is-active={activeView === 'now-playing'}
        onclick={() => onNavigate?.('now-playing')}
        aria-label="Vista Ahora suena"
      >
        <Icon name="play" size={13} />
        <span>Ahora suena</span>
      </button>
    </div>

    <WindowControls />
  </div>
</header>

<style>
  .topbar-shell {
    height: 64px;
    padding: 0 var(--space-4);
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
    background-color: var(--surface);
    border-bottom: 1px solid var(--divider);
    box-sizing: border-box;
    user-select: none;
    z-index: 10;
  }

  .topbar-brand {
    display: flex;
    align-items: center;
    min-width: 170px;
    flex-shrink: 0;
  }

  .brand-button {
    background: transparent;
    border: none;
    outline: none;
    cursor: pointer;
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-1) var(--space-2);
    border-radius: var(--radius-sm);
    color: var(--text-primary);
    transition: transform var(--dur-fast) var(--ease-out);
  }

  .brand-button:hover {
    transform: translateY(-1px);
  }

  .brand-button:focus-visible {
    box-shadow: var(--glow-active);
  }

  .brand-logo-img {
    display: block;
    border-radius: var(--radius-round);
  }

  .brand-title {
    font-size: var(--fs-lg);
    font-weight: var(--fw-bold);
    letter-spacing: -0.02em;
    color: var(--text-primary);
  }

  .topbar-center {
    flex: 1;
    min-width: 160px;
    max-width: 620px;
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  .nav-history-controls {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
    flex-shrink: 0;
  }

  .history-nav-btn {
    width: 32px;
    height: 32px;
    border-radius: var(--radius-control);
    border: var(--control-border);
    background-color: var(--surface);
    box-shadow: var(--neu-raised-sm);
    color: var(--text-secondary);
    cursor: pointer;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    transition:
      color var(--dur-fast) var(--ease-out),
      background-color var(--dur-fast) var(--ease-out);
  }

  .history-nav-btn:hover:not(:disabled) {
    color: var(--text-primary);
    background-color: var(--surface-row-hover);
  }

  .history-nav-btn:active:not(:disabled) {
    box-shadow: var(--neu-inset);
  }

  .history-nav-btn:disabled {
    opacity: 0.38;
    cursor: default;
  }

  .history-nav-btn:focus-visible {
    outline: none;
    box-shadow: var(--glow-active);
  }

  .topbar-search {
    position: relative;
    flex: 1;
    min-width: 140px;
  }

  .search-history-dropdown {
    position: absolute;
    top: calc(100% + 6px);
    left: 0;
    right: 0;
    z-index: 40;
    background-color: var(--surface-elevated);
    border: var(--control-border);
    box-shadow: var(--neu-raised);
    border-radius: var(--radius-md);
    padding: var(--space-2);
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .history-dd-header {
    padding: 2px var(--space-2) var(--space-1);
    font-size: 11px;
    font-weight: var(--fw-bold);
    letter-spacing: 0.04em;
    text-transform: uppercase;
    color: var(--text-muted);
  }

  .history-dd-row {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    border-radius: var(--radius-sm);
  }

  .history-dd-row:hover {
    background-color: var(--surface-row-hover);
  }

  .history-dd-item {
    flex: 1;
    min-width: 0;
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    padding: 6px var(--space-2);
    border: none;
    background: transparent;
    color: var(--text-secondary);
    font-family: var(--font-sans);
    font-size: var(--fs-xs);
    text-align: left;
    cursor: pointer;
    overflow: hidden;
  }

  .history-dd-item span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .history-dd-item:hover {
    color: var(--text-primary);
  }

  .history-dd-remove {
    width: 24px;
    height: 24px;
    flex-shrink: 0;
    border: none;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
  }

  .history-dd-remove:hover {
    color: var(--text-primary);
  }

  :global([data-style='retro-jp']) .history-nav-btn {
    box-shadow: none;
    border: 1.5px solid var(--divider);
  }

  :global([data-style='bw']) .history-nav-btn {
    box-shadow: none;
    border: 1px solid var(--divider);
    transition: none;
  }

  :global([data-style='bw']) .history-nav-btn:hover:not(:disabled) {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border-color: var(--surface-contrast);
  }

  .topbar-actions {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    flex-shrink: 0;
  }

  .view-toggles {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
    padding: 3px;
    border-radius: var(--radius-control);
  }

  .view-pill-btn {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-1) var(--space-3);
    border: none;
    outline: none;
    background: transparent;
    border-radius: var(--radius-sm);
    color: var(--text-secondary);
    font-family: var(--font-sans);
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
    cursor: pointer;
    transition:
      color var(--dur-fast) var(--ease-out),
      background-color var(--dur-fast) var(--ease-out);
  }

  .view-pill-btn:hover {
    color: var(--text-primary);
  }

  .view-pill-btn.is-active {
    background-color: var(--surface);
    color: var(--brand-magenta-soft);
    box-shadow: var(--neu-raised-sm);
  }

  .view-pill-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-contrast='high']) .topbar-shell {
    border-bottom: 1px solid var(--border-contrast);
  }

  :global([data-contrast='high']) .view-toggles {
    border: 1px solid var(--border-contrast);
  }

  /* Retro JP: cabecera de consola retro-espacial con bordes nítidos y pills contrastadas */
  :global([data-style='retro-jp']) .topbar-shell {
    background-color: var(--surface-elevated);
    border-bottom: 1.5px solid var(--divider);
  }

  :global([data-style='retro-jp']) .brand-button {
    border-radius: var(--radius-control);
    border: 1.5px solid transparent;
    padding: var(--space-1) var(--space-3) var(--space-1) var(--space-1);
    transition:
      background-color var(--dur-fast) var(--ease-out),
      border-color var(--dur-fast) var(--ease-out),
      transform var(--dur-fast) var(--ease-out);
  }

  :global([data-style='retro-jp']) .brand-button:hover {
    background-color: var(--surface);
    border-color: var(--divider);
    transform: translateY(0);
  }

  :global([data-style='retro-jp']) .brand-button:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='retro-jp']) .brand-logo-img {
    border: 1.5px solid var(--text-secondary);
    box-sizing: border-box;
  }

  :global([data-style='retro-jp']) .brand-title {
    font-family: var(--font-mono);
    font-size: var(--fs-md);
    letter-spacing: 0.08em;
    text-transform: uppercase;
  }

  :global([data-style='retro-jp']) .view-toggles {
    background-color: var(--surface);
    box-shadow: none;
    border: 1.5px solid var(--divider);
    border-radius: var(--radius-control);
    padding: 3px;
    gap: 3px;
  }

  :global([data-style='retro-jp']) .view-pill-btn {
    border-radius: var(--radius-control);
    font-family: var(--font-mono);
    font-size: 11px;
    font-weight: var(--fw-bold);
    letter-spacing: 0.05em;
    text-transform: uppercase;
    padding: var(--space-1) var(--space-3);
    border: 1px solid transparent;
  }

  :global([data-style='retro-jp']) .view-pill-btn:hover:not(.is-active) {
    background-color: var(--surface-row-hover);
    color: var(--text-primary);
  }

  :global([data-style='retro-jp']) .view-pill-btn.is-active {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border-color: var(--brand-magenta);
    box-shadow: none;
  }

  :global([data-style='retro-jp']) .view-pill-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='retro-jp'][data-contrast='high']) .topbar-shell {
    border-bottom: 2px solid var(--border-contrast);
  }

  :global([data-style='retro-jp'][data-contrast='high']) .view-toggles {
    border: 2px solid var(--border-contrast);
  }

  /* B&W: rejilla suiza 1px, esquinas afiladas e inversión binaria en estados activos y hover */
  :global([data-style='bw']) .topbar-shell {
    background-color: var(--surface);
    border-bottom: 1px solid var(--divider);
  }

  :global([data-style='bw']) .brand-button {
    border-radius: var(--radius-sm);
    border: 1px solid transparent;
    padding: var(--space-1) var(--space-2);
    transition: none;
  }

  :global([data-style='bw']) .brand-button:hover {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border-color: var(--surface-contrast);
    transform: none;
  }

  :global([data-style='bw']) .brand-button:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='bw']) .brand-logo-img {
    border-radius: var(--radius-sm);
    border: 1px solid var(--divider);
    box-sizing: border-box;
    filter: grayscale(1) contrast(1.2);
  }

  :global([data-style='bw']) .brand-title {
    font-family: var(--font-display);
    font-size: var(--fs-md);
    font-weight: var(--fw-bold);
    letter-spacing: 0.06em;
    text-transform: uppercase;
    display: inline-flex;
    align-items: center;
    gap: 8px;
  }

  :global([data-style='bw']) .brand-title::before {
    content: '';
    display: inline-block;
    width: 6px;
    height: 6px;
    background-color: var(--text-muted);
    transform: rotate(45deg);
    flex-shrink: 0;
  }

  :global([data-style='bw']) .brand-button:hover .brand-title {
    color: var(--text-on-contrast);
  }

  :global([data-style='bw']) .brand-button:hover .brand-title::before {
    background-color: var(--text-on-contrast);
  }

  :global([data-style='bw']) .view-toggles {
    background-color: var(--surface);
    box-shadow: none;
    border: 1px solid var(--divider);
    border-radius: var(--radius-sm);
    padding: 2px;
    gap: 2px;
  }

  :global([data-style='bw']) .view-pill-btn {
    border-radius: var(--radius-sm);
    font-family: var(--font-mono);
    font-size: 11px;
    font-weight: var(--fw-bold);
    letter-spacing: 0.06em;
    text-transform: uppercase;
    padding: var(--space-1) var(--space-3);
    border: 1px solid transparent;
    color: var(--text-secondary);
    transition: none;
  }

  :global([data-style='bw']) .view-pill-btn:hover,
  :global([data-style='bw']) .view-pill-btn.is-active {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border-color: var(--surface-contrast);
    box-shadow: none;
  }

  :global([data-style='bw']) .view-pill-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='bw'][data-contrast='high']) .topbar-shell {
    border-bottom: 2px solid var(--border-contrast);
  }

  :global([data-style='bw'][data-contrast='high']) .view-toggles {
    border: 2px solid var(--border-contrast);
  }
</style>
