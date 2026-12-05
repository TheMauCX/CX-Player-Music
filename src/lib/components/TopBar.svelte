<script lang="ts">
  import NeuInput from './NeuInput.svelte';
  import ThemeSwitch from './ThemeSwitch.svelte';
  import WindowControls from './WindowControls.svelte';
  import Icon from './Icon.svelte';
  import logoUrl from '../../../assets/brand/logo-mark.png';

  interface Props {
    searchQuery?: string;
    activeView?: string;
    onSearch?: (query: string) => void;
    onNavigate?: (view: string) => void;
  }

  let { searchQuery = '', activeView = 'library', onSearch, onNavigate }: Props = $props();

  let debounceTimer: ReturnType<typeof setTimeout> | null = null;

  function handleSearchInput(val: string) {
    if (debounceTimer) clearTimeout(debounceTimer);
    if (!val) {
      onSearch?.('');
      return;
    }
    debounceTimer = setTimeout(() => {
      onSearch?.(val);
    }, 120);
  }

  $effect(() => {
    return () => {
      if (debounceTimer) clearTimeout(debounceTimer);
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

  <!-- Center Search Bar (NeuInput inset) -->
  <div class="topbar-search">
    <NeuInput
      value={searchQuery}
      placeholder="Buscar canciones, artistas, álbumes… (ej. MauCX, Canción)"
      clearable
      ariaLabel="Buscar en biblioteca"
      oninput={handleSearchInput}
    >
      <Icon name="search" size={16} />
    </NeuInput>
  </div>

  <!-- Right Actions: View shortcuts, ThemeSwitch y controles de ventana -->
  <div class="topbar-actions" data-tauri-drag-region>
    <!-- Quick view switches -->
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

      <button
        type="button"
        class="view-pill-btn"
        class:is-active={activeView === 'mini-player'}
        onclick={() => onNavigate?.('mini-player')}
        aria-label="Vista Mini-player"
      >
        <Icon name="miniplayer" size={13} />
        <span>Mini</span>
      </button>
    </div>

    <!-- Theme Switch (Dualidad Luz / Sombra) -->
    <ThemeSwitch />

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

  .topbar-search {
    flex: 1;
    min-width: 160px;
    max-width: 520px;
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
