<script lang="ts">
  import type { TrackRow } from '../ipc/types';
  import Icon, { type IconName } from './Icon.svelte';

  interface Props {
    open: boolean;
    tracks: TrackRow[];
    onClose: () => void;
    onPlayTrack: (track: TrackRow, index: number) => void;
    onNavigate: (target: string) => void;
    onAction: (actionId: string) => void;
  }

  interface PaletteCommand {
    type: 'command';
    id: string;
    label: string;
    category: string;
    icon: IconName;
    shortcut?: string;
    action: () => void;
  }

  interface PaletteTrack {
    type: 'track';
    id: string;
    track: TrackRow;
    originalIndex: number;
  }

  type PaletteItem = PaletteCommand | PaletteTrack;

  let { open, tracks = [], onClose, onPlayTrack, onNavigate, onAction }: Props = $props();

  let query = $state('');
  let selectedIndex = $state(0);
  let inputEl = $state<HTMLInputElement | null>(null);
  let resultsListEl = $state<HTMLDivElement | null>(null);

  // Lista estática de comandos de la aplicación
  const ALL_COMMANDS: PaletteCommand[] = [
    {
      type: 'command',
      id: 'nav:library',
      label: 'Ir a Canciones',
      category: 'Navegación',
      icon: 'music',
      action: () => onNavigate('library'),
    },
    {
      type: 'command',
      id: 'nav:albums',
      label: 'Ir a Álbumes',
      category: 'Navegación',
      icon: 'music',
      action: () => {
        onNavigate('library');
        onAction('nav:albums');
      },
    },
    {
      type: 'command',
      id: 'nav:artists',
      label: 'Ir a Artistas',
      category: 'Navegación',
      icon: 'star',
      action: () => {
        onNavigate('library');
        onAction('nav:artists');
      },
    },
    {
      type: 'command',
      id: 'nav:folders',
      label: 'Ir a Carpetas',
      category: 'Navegación',
      icon: 'folder',
      action: () => {
        onNavigate('library');
        onAction('nav:folders');
      },
    },
    {
      type: 'command',
      id: 'nav:genres',
      label: 'Ir a Géneros',
      category: 'Navegación',
      icon: 'tag',
      action: () => {
        onNavigate('library');
        onAction('nav:genres');
      },
    },
    {
      type: 'command',
      id: 'nav:years',
      label: 'Ir a Años y décadas',
      category: 'Navegación',
      icon: 'queue',
      action: () => {
        onNavigate('library');
        onAction('nav:years');
      },
    },
    {
      type: 'command',
      id: 'nav:history',
      label: 'Ir a Historial',
      category: 'Navegación',
      icon: 'refresh',
      action: () => {
        onNavigate('library');
        onAction('nav:history');
      },
    },
    {
      type: 'command',
      id: 'nav:stats',
      label: 'Ir a Estadísticas',
      category: 'Navegación',
      icon: 'sliders',
      action: () => {
        onNavigate('library');
        onAction('nav:stats');
      },
    },
    {
      type: 'command',
      id: 'nav:discover',
      label: 'Ir a Descubrir',
      category: 'Navegación',
      icon: 'sparkle',
      action: () => {
        onNavigate('library');
        onAction('nav:discover');
      },
    },
    {
      type: 'command',
      id: 'nav:wrapped',
      label: 'Ir a CX Wrapped',
      category: 'Navegación',
      icon: 'sparkle',
      action: () => {
        onNavigate('library');
        onAction('nav:wrapped');
      },
    },
    {
      type: 'command',
      id: 'nav:downloads',
      label: 'Ir a Descargas',
      category: 'Navegación',
      icon: 'download',
      action: () => {
        onNavigate('library');
        onAction('nav:downloads');
      },
    },
    {
      type: 'command',
      id: 'nav:favorites',
      label: 'Ir a Favoritos',
      category: 'Navegación',
      icon: 'heart',
      action: () => onAction('nav:favorites'),
    },
    {
      type: 'command',
      id: 'nav:now-playing',
      label: 'Abrir Ahora suena',
      category: 'Navegación',
      icon: 'expand',
      action: () => onNavigate('now-playing'),
    },
    {
      type: 'command',
      id: 'nav:mini-player',
      label: 'Activar Mini-Player',
      category: 'Navegación',
      icon: 'miniplayer',
      action: () => onNavigate('mini-player'),
    },
    {
      type: 'command',
      id: 'nav:settings',
      label: 'Abrir Ajustes',
      category: 'Navegación',
      icon: 'gear',
      action: () => onNavigate('settings'),
    },
    {
      type: 'command',
      id: 'player:toggle',
      label: 'Play / Pausa',
      category: 'Reproductor',
      icon: 'play',
      shortcut: 'Espacio',
      action: () => onAction('player:toggle'),
    },
    {
      type: 'command',
      id: 'player:next',
      label: 'Siguiente pista',
      category: 'Reproductor',
      icon: 'skip-forward',
      shortcut: 'Ctrl+→',
      action: () => onAction('player:next'),
    },
    {
      type: 'command',
      id: 'player:prev',
      label: 'Pista anterior',
      category: 'Reproductor',
      icon: 'skip-back',
      shortcut: 'Ctrl+←',
      action: () => onAction('player:prev'),
    },
    {
      type: 'command',
      id: 'settings:toggle-theme',
      label: 'Alternar Tema Oscuro / Claro',
      category: 'Ajustes',
      icon: 'sun',
      action: () => onAction('settings:toggle-theme'),
    },
    {
      type: 'command',
      id: 'settings:toggle-ui-style',
      label: 'Alternar Estilo Visual (Neumorfismo / Retro JP / B&W)',
      category: 'Ajustes',
      icon: 'sliders',
      action: () => onAction('settings:toggle-ui-style'),
    },
    {
      type: 'command',
      id: 'queue:toggle-shuffle',
      label: 'Alternar Reproducción Aleatoria (Shuffle)',
      category: 'Reproductor',
      icon: 'shuffle',
      action: () => onAction('queue:toggle-shuffle'),
    },
    {
      type: 'command',
      id: 'library:rescan',
      label: 'Reescanear Biblioteca Musical',
      category: 'Biblioteca',
      icon: 'refresh',
      action: () => onAction('library:rescan'),
    },
    {
      type: 'command',
      id: 'backup:export',
      label: 'Exportar Backup JSON',
      category: 'Copia de Seguridad',
      icon: 'cloud',
      action: () => onAction('backup:export'),
    },
  ];

  // Filtra comandos y hasta 8 pistas
  const filteredItems = $derived.by<PaletteItem[]>(() => {
    const q = query.trim().toLowerCase();
    const matchedCommands = q
      ? ALL_COMMANDS.filter(
          (c) => c.label.toLowerCase().includes(q) || c.category.toLowerCase().includes(q),
        )
      : ALL_COMMANDS;

    let matchedTracks: PaletteTrack[] = [];
    if (q) {
      const found: PaletteTrack[] = [];
      for (let i = 0; i < tracks.length; i++) {
        const t = tracks[i];
        const matchTitle = t.title?.toLowerCase().includes(q);
        const matchArtist = t.artist?.toLowerCase().includes(q);
        const matchAlbum = t.album?.toLowerCase().includes(q);
        if (matchTitle || matchArtist || matchAlbum) {
          found.push({
            type: 'track',
            id: `track:${t.id}`,
            track: t,
            originalIndex: i,
          });
          if (found.length >= 8) break;
        }
      }
      matchedTracks = found;
    }

    return [...matchedCommands, ...matchedTracks];
  });

  // Reajustar selectedIndex si se desborda
  $effect(() => {
    if (selectedIndex >= filteredItems.length) {
      selectedIndex = Math.max(0, filteredItems.length - 1);
    }
  });

  // Auto-foco al abrir el modal y reseteo de búsqueda
  $effect(() => {
    if (open) {
      query = '';
      selectedIndex = 0;
      setTimeout(() => {
        inputEl?.focus();
      }, 30);
    }
  });

  function executeItem(item: PaletteItem) {
    if (item.type === 'command') {
      item.action();
    } else {
      onPlayTrack(item.track, item.originalIndex);
    }
    onClose();
  }

  function handleKeyDown(event: KeyboardEvent) {
    if (!open) return;

    if (event.key === 'Escape') {
      event.preventDefault();
      onClose();
      return;
    }

    if (event.key === 'ArrowDown') {
      event.preventDefault();
      if (filteredItems.length > 0) {
        selectedIndex = (selectedIndex + 1) % filteredItems.length;
        scrollSelectedIntoView();
      }
      return;
    }

    if (event.key === 'ArrowUp') {
      event.preventDefault();
      if (filteredItems.length > 0) {
        selectedIndex = (selectedIndex - 1 + filteredItems.length) % filteredItems.length;
        scrollSelectedIntoView();
      }
      return;
    }

    if (event.key === 'Enter') {
      event.preventDefault();
      const current = filteredItems[selectedIndex];
      if (current) {
        executeItem(current);
      }
    }
  }

  function scrollSelectedIntoView() {
    setTimeout(() => {
      const activeEl = resultsListEl?.querySelector('.is-selected') as HTMLElement | null;
      if (activeEl) {
        activeEl.scrollIntoView({ block: 'nearest' });
      }
    }, 10);
  }

  function handleBackdropClick(event: MouseEvent) {
    if (event.target === event.currentTarget) {
      onClose();
    }
  }
</script>

<svelte:window onkeydown={handleKeyDown} />

{#if open}
  <!-- Backdrop modal con capa semitransparente -->
  <div class="palette-backdrop" onclick={handleBackdropClick} role="presentation">
    <div
      class="palette-card"
      role="dialog"
      tabindex="-1"
      aria-modal="true"
      aria-label="Paleta de comandos"
    >
      <!-- Input de búsqueda superior -->
      <div class="palette-search-row">
        <Icon name="search" size={18} class="search-icon" />
        <input
          bind:this={inputEl}
          type="text"
          class="palette-input"
          placeholder="Escribe un comando o busca una canción…"
          bind:value={query}
          aria-autocomplete="list"
          aria-controls="palette-results-list"
        />
        <span class="palette-shortcut-badge">Esc para cerrar</span>
      </div>

      <!-- Lista de resultados desplazable -->
      <div id="palette-results-list" bind:this={resultsListEl} class="palette-results-list">
        {#if filteredItems.length === 0}
          <div class="empty-results-box">
            <Icon name="search" size={24} />
            <span>No se encontraron comandos ni canciones que coincidan</span>
          </div>
        {:else}
          {#each filteredItems as item, idx (item.id)}
            {@const isSelected = idx === selectedIndex}
            <button
              type="button"
              class="palette-item-row"
              class:is-selected={isSelected}
              onclick={() => executeItem(item)}
              onmouseenter={() => (selectedIndex = idx)}
            >
              {#if item.type === 'command'}
                <div class="item-icon-box">
                  <Icon name={item.icon} size={16} />
                </div>
                <div class="item-meta">
                  <span class="item-label">{item.label}</span>
                  <span class="item-category">{item.category}</span>
                </div>
                {#if item.shortcut}
                  <span class="item-shortcut">{item.shortcut}</span>
                {/if}
              {:else}
                <div class="item-icon-box track-icon">
                  <Icon name="music" size={16} />
                </div>
                <div class="item-meta">
                  <span class="item-label">{item.track.title ?? 'Sin título'}</span>
                  <span class="item-category">
                    {item.track.artist ?? 'Artista desconocido'} · {item.track.album ?? 'Álbum'}
                  </span>
                </div>
                <span class="item-play-tag">Reproducir</span>
              {/if}
            </button>
          {/each}
        {/if}
      </div>

      <!-- Pie de página informativo con atajos -->
      <div class="palette-footer">
        <div class="shortcut-tip">
          <kbd>↑</kbd><kbd>↓</kbd>
          <span>para navegar</span>
        </div>
        <div class="shortcut-tip">
          <kbd>Enter</kbd>
          <span>para seleccionar</span>
        </div>
        <div class="shortcut-tip">
          <kbd>Esc</kbd>
          <span>para salir</span>
        </div>
      </div>
    </div>
  </div>
{/if}

<style>
  .palette-backdrop {
    position: fixed;
    inset: 0;
    z-index: 1000;
    background-color: var(--surface-overlay);
    backdrop-filter: blur(4px);
    display: flex;
    align-items: flex-start;
    justify-content: center;
    padding-top: 10vh;
    animation: fade-in var(--dur-fast) var(--ease-out);
  }

  @keyframes fade-in {
    from {
      opacity: 0;
    }
    to {
      opacity: 1;
    }
  }

  .palette-card {
    width: 100%;
    max-width: 580px;
    background-color: var(--surface);
    box-shadow: var(--neu-raised);
    border-radius: var(--radius-panel);
    overflow: hidden;
    display: flex;
    flex-direction: column;
    box-sizing: border-box;
    max-height: 75vh;
  }

  .palette-search-row {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-3) var(--space-4);
    background-color: var(--surface);
    border-bottom: 1px solid var(--divider);
  }

  .palette-search-row :global(.search-icon) {
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .palette-input {
    flex: 1;
    border: none;
    outline: none;
    background: transparent;
    color: var(--text-primary);
    font-family: var(--font-sans);
    font-size: var(--fs-md);
  }

  .palette-input::placeholder {
    color: var(--text-muted);
  }

  .palette-shortcut-badge {
    font-family: var(--font-mono);
    font-size: 11px;
    color: var(--text-muted);
    background-color: var(--divider);
    padding: 2px 6px;
    border-radius: var(--radius-sm);
    flex-shrink: 0;
  }

  .palette-results-list {
    flex: 1;
    overflow-y: auto;
    padding: var(--space-2);
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .empty-results-box {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--space-2);
    padding: var(--space-6) var(--space-4);
    color: var(--text-muted);
    font-size: var(--fs-sm);
    text-align: center;
  }

  .palette-item-row {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-control);
    border: none;
    outline: none;
    background: transparent;
    cursor: pointer;
    text-align: left;
    width: 100%;
    color: var(--text-primary);
    transition:
      background-color var(--dur-fast) var(--ease-out),
      color var(--dur-fast) var(--ease-out);
  }

  .palette-item-row:hover {
    background-color: var(--surface-row-hover);
  }

  .palette-item-row.is-selected {
    background-color: var(--surface-row-active);
    box-shadow: var(--neu-raised-sm);
  }

  .item-icon-box {
    width: 28px;
    height: 28px;
    border-radius: var(--radius-sm);
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .palette-item-row.is-selected .item-icon-box {
    color: var(--brand-magenta-soft);
  }

  .item-icon-box.track-icon {
    color: var(--brand-magenta-soft);
  }

  .item-meta {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .item-label {
    font-size: var(--fs-sm);
    font-weight: var(--fw-medium);
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .palette-item-row.is-selected .item-label {
    color: var(--brand-magenta-soft);
    font-weight: var(--fw-bold);
  }

  .item-category {
    font-size: var(--fs-xs);
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .item-shortcut {
    font-family: var(--font-mono);
    font-size: 11px;
    color: var(--text-muted);
    background-color: var(--divider);
    padding: 2px 6px;
    border-radius: var(--radius-sm);
    flex-shrink: 0;
  }

  .item-play-tag {
    font-size: 11px;
    font-weight: var(--fw-bold);
    color: var(--brand-magenta-soft);
    background-color: var(--brand-magenta-subtle);
    padding: 2px 6px;
    border-radius: var(--radius-sm);
    flex-shrink: 0;
  }

  .palette-footer {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: var(--space-4);
    padding: var(--space-2) var(--space-4);
    background-color: var(--surface);
    border-top: 1px solid var(--divider);
    font-size: var(--fs-xs);
    color: var(--text-muted);
  }

  .shortcut-tip {
    display: flex;
    align-items: center;
    gap: 4px;
  }

  kbd {
    font-family: var(--font-mono);
    font-size: 10px;
    background-color: var(--surface);
    box-shadow: var(--neu-raised-sm);
    padding: 1px 4px;
    border-radius: 4px;
    color: var(--text-secondary);
  }

  :global([data-contrast='high']) .palette-card {
    border: 1px solid var(--border-contrast);
  }

  :global([data-contrast='high']) .palette-search-row {
    border-bottom: 1px solid var(--border-contrast);
  }

  :global([data-contrast='high']) .palette-footer {
    border-top: 1px solid var(--border-contrast);
  }
</style>
