<script module lang="ts">
  /** Destinos de navegación del menú lateral (WP45 añade géneros, años, historial y estadísticas). */
  export type SidebarNav =
    | 'home'
    | 'all'
    | 'albums'
    | 'artists'
    | 'genres'
    | 'years'
    | 'folders'
    | 'favorites'
    | 'history'
    | 'stats'
    | 'discover'
    | 'wrapped'
    | 'visualizer'
    | 'explore'
    | 'downloads'
    | number
    | 'showcase'
    | 'settings';
</script>

<script lang="ts">
  import type { Playlist, SmartPlaylistRules } from '../ipc/types';
  import { playlistsStore } from '../stores/playlists.svelte';
  import { settingsStore } from '../stores/settings.svelte';
  import Icon from './Icon.svelte';
  import Toast from './Toast.svelte';
  import SmartPlaylistModal from './SmartPlaylistModal.svelte';

  interface Props {
    activeNav?: SidebarNav;
    playlists?: Playlist[];
    favoritesCount?: number;
    totalTracksCount?: number;
    albumsCount?: number;
    artistsCount?: number;
    foldersCount?: number;
    activeDownloadsCount?: number;
    collapsed?: boolean;
    onToggleCollapse?: () => void;
    onSelectNav?:
      | ((nav: SidebarNav) => void)
      | ((nav: 'all' | 'favorites' | number | 'showcase' | 'settings') => void);
    onCreatePlaylist?: (name: string) => Promise<Playlist>;
    onCreateSmartPlaylist?: (
      name: string,
      rules: SmartPlaylistRules,
      folderName: string | null,
    ) => Promise<Playlist>;
    onRenamePlaylist?: (id: number, name: string) => Promise<Playlist>;
    onDeletePlaylist?: (id: number) => Promise<void>;
    onAddTrackToPlaylist?: (playlistId: number, trackId: number) => Promise<void>;
    onRestorePlaylist?: (name: string, trackIds: number[]) => Promise<Playlist>;
    onImportM3u8?: () => Promise<Playlist | null>;
    onExportM3u8?: (id: number) => Promise<string | null>;
  }

  let {
    activeNav = 'all',
    playlists = [],
    favoritesCount = 0,
    totalTracksCount = 5000,
    albumsCount,
    artistsCount,
    foldersCount,
    activeDownloadsCount = 0,
    collapsed = false,
    onToggleCollapse,
    onSelectNav,
    onCreatePlaylist,
    onCreateSmartPlaylist,
    onRenamePlaylist,
    onDeletePlaylist,
    onAddTrackToPlaylist,
    onRestorePlaylist,
    onImportM3u8,
    onExportM3u8,
  }: Props = $props();

  function selectNav(nav: SidebarNav) {
    if (onSelectNav) {
      (onSelectNav as (n: unknown) => void)(nav);
    }
  }

  // Estado para creación rápida inline
  let isCreating = $state(false);
  let newName = $state('');

  // Estado para renombrado inline
  let editingId = $state<number | null>(null);
  let editName = $state('');

  // Estado para drag & drop target
  let dragTargetId = $state<number | null>(null);

  // Estado del Toast con Deshacer
  let toastVisible = $state(false);
  let toastMessage = $state('');

  // Estado para modal de Smart Playlist
  let showSmartModal = $state(false);
  let editingSmartPlaylist = $state<Playlist | null>(null);

  // Estado de carpetas de playlists colapsadas
  let collapsedFolders = $state<Set<string>>(new Set());

  // Grupo colapsable por hover y clic para Álbumes / Artistas / Géneros / Años
  let catalogPinned = $state(false);
  let catalogHovered = $state(false);
  let catalogCollapsedOverride = $state(false);
  const isCatalogChildActive = $derived(
    activeNav === 'albums' ||
      activeNav === 'artists' ||
      activeNav === 'genres' ||
      activeNav === 'years',
  );
  const isCatalogExpanded = $derived(
    !catalogCollapsedOverride && (catalogPinned || catalogHovered || isCatalogChildActive),
  );

  function handleCatalogTriggerClick() {
    if (isCatalogExpanded) {
      catalogPinned = false;
      catalogCollapsedOverride = true;
    } else {
      catalogCollapsedOverride = false;
      catalogPinned = true;
    }
  }

  // Agrupamiento de playlists por carpeta
  const rootPlaylists = $derived(
    playlists.filter((p) => !p.folderName || p.folderName.trim() === ''),
  );

  const folderGroups = $derived.by(() => {
    const map = new Map<string, Playlist[]>();
    for (const p of playlists) {
      const f = p.folderName?.trim();
      if (f) {
        const list = map.get(f) ?? [];
        list.push(p);
        map.set(f, list);
      }
    }
    return Array.from(map.entries()).map(([folder, items]) => ({
      folder,
      items,
    }));
  });

  function focusInput(node: HTMLElement) {
    node.focus();
  }

  function startCreating() {
    isCreating = true;
    newName = '';
  }

  async function commitCreate() {
    const trimmed = newName.trim();
    if (trimmed.length > 0) {
      try {
        let created: Playlist;
        if (onCreatePlaylist) {
          created = await onCreatePlaylist(trimmed);
        } else {
          created = await playlistsStore.create(trimmed);
        }
        selectNav(created.id);
      } catch (err) {
        console.error('Error creando playlist:', err);
      }
    }
    isCreating = false;
    newName = '';
  }

  function cancelCreate() {
    isCreating = false;
    newName = '';
  }

  function handleCreateKeydown(e: KeyboardEvent) {
    if (e.key === 'Enter') {
      e.preventDefault();
      void commitCreate();
    } else if (e.key === 'Escape') {
      e.preventDefault();
      cancelCreate();
    }
  }

  function startRenaming(pl: Playlist, e?: MouseEvent) {
    if (e) e.stopPropagation();
    editingId = pl.id;
    editName = pl.name;
  }

  async function commitRename(id: number) {
    const trimmed = editName.trim();
    const current = playlists.find((p) => p.id === id);
    if (trimmed.length > 0 && current && trimmed !== current.name) {
      try {
        if (onRenamePlaylist) {
          await onRenamePlaylist(id, trimmed);
        } else {
          await playlistsStore.rename(id, trimmed);
        }
      } catch (err) {
        console.error('Error renombrando playlist:', err);
      }
    }
    editingId = null;
    editName = '';
  }

  function cancelRename() {
    editingId = null;
    editName = '';
  }

  function handleRenameKeydown(e: KeyboardEvent, id: number) {
    if (e.key === 'Enter') {
      e.preventDefault();
      void commitRename(id);
    } else if (e.key === 'Escape') {
      e.preventDefault();
      cancelRename();
    }
  }

  async function handleDelete(pl: Playlist, e: MouseEvent) {
    e.stopPropagation();
    try {
      if (onDeletePlaylist) {
        await onDeletePlaylist(pl.id);
      } else {
        await playlistsStore.deleteWithUndo(pl.id);
      }
      toastMessage = `Playlist "${pl.name}" eliminada`;
      toastVisible = true;
    } catch (err) {
      console.error('Error eliminando playlist:', err);
    }
  }

  async function handleUndoDelete() {
    toastVisible = false;
    try {
      let restored: Playlist | null = null;
      if (onRestorePlaylist && playlistsStore.lastDeletedSnapshot) {
        const snap = playlistsStore.lastDeletedSnapshot;
        restored = await onRestorePlaylist(snap.name, snap.trackIds);
        playlistsStore.clearSnapshot();
      } else {
        restored = await playlistsStore.undoDelete();
      }
      if (restored) {
        selectNav(restored.id);
      }
    } catch (err) {
      console.error('Error al deshacer eliminación de playlist:', err);
    }
  }

  function handleDismissToast() {
    toastVisible = false;
    playlistsStore.clearSnapshot();
  }

  // Creación y guardado de Smart Playlist
  async function handleSaveSmartPlaylist(
    name: string,
    rules: SmartPlaylistRules,
    folderName: string | null,
  ) {
    try {
      let created: Playlist;
      if (onCreateSmartPlaylist) {
        created = await onCreateSmartPlaylist(name, rules, folderName);
      } else if (editingSmartPlaylist) {
        created = await playlistsStore.updateSmart(
          editingSmartPlaylist.id,
          name,
          rules,
          folderName,
        );
      } else {
        created = await playlistsStore.createSmart(name, rules, folderName);
      }
      selectNav(created.id);
    } catch (err) {
      console.error('Error guardando smart playlist:', err);
    }
  }

  // Importar / Exportar M3U8
  async function handleImportM3u8() {
    try {
      let pl: Playlist | null = null;
      if (onImportM3u8) {
        pl = await onImportM3u8();
      } else {
        pl = await playlistsStore.importM3u8();
      }
      if (pl) {
        selectNav(pl.id);
      }
    } catch (err) {
      console.error('Error importando playlist .m3u8:', err);
    }
  }

  async function handleExportM3u8(pl: Playlist, e: MouseEvent) {
    e.stopPropagation();
    try {
      if (onExportM3u8) {
        await onExportM3u8(pl.id);
      } else {
        await playlistsStore.exportM3u8(pl.id);
      }
    } catch (err) {
      console.error('Error exportando playlist .m3u8:', err);
    }
  }

  function toggleFolder(folder: string) {
    const next = new Set(collapsedFolders);
    if (next.has(folder)) {
      next.delete(folder);
    } else {
      next.add(folder);
    }
    collapsedFolders = next;
  }

  // HTML5 Drag and Drop
  function handleDragOver(e: DragEvent, id: number) {
    e.preventDefault();
    if (e.dataTransfer) {
      e.dataTransfer.dropEffect = 'copy';
    }
    dragTargetId = id;
  }

  function handleDragLeave(id: number) {
    if (dragTargetId === id) {
      dragTargetId = null;
    }
  }

  async function handleDrop(e: DragEvent, playlistId: number) {
    e.preventDefault();
    dragTargetId = null;

    let trackId: number | null = null;
    const json = e.dataTransfer?.getData('application/json');
    if (json) {
      try {
        const parsed = JSON.parse(json);
        if (typeof parsed.trackId === 'number') {
          trackId = parsed.trackId;
        }
      } catch {
        // Ignora error de JSON
      }
    }

    if (trackId === null) {
      const text = e.dataTransfer?.getData('text/plain');
      if (text && !isNaN(Number(text))) {
        trackId = Number(text);
      }
    }

    if (trackId !== null) {
      try {
        if (onAddTrackToPlaylist) {
          await onAddTrackToPlaylist(playlistId, trackId);
        } else {
          await playlistsStore.addTracks(playlistId, [trackId]);
        }
      } catch (err) {
        console.error('Error añadiendo pista a playlist por drop:', err);
      }
    }
  }
</script>

{#snippet playlistRow(pl: Playlist)}
  {#if editingId === pl.id}
    <!-- Renombrado inline -->
    <div class="inline-input-wrapper is-editing">
      <span class="playlist-dot"></span>
      <input
        type="text"
        class="inline-text-input"
        bind:value={editName}
        onkeydown={(e) => handleRenameKeydown(e, pl.id)}
        onblur={() => commitRename(pl.id)}
        use:focusInput
        aria-label="Editar nombre de la playlist"
      />
    </div>
  {:else}
    <div
      class="playlist-row-container"
      class:is-drag-target={dragTargetId === pl.id}
      ondragover={(e) => handleDragOver(e, pl.id)}
      ondragleave={() => handleDragLeave(pl.id)}
      ondrop={(e) => handleDrop(e, pl.id)}
      role="region"
      aria-label="Playlist {pl.name}"
    >
      <button
        type="button"
        class="nav-item-btn playlist-item"
        class:is-active={activeNav === pl.id}
        onclick={() => selectNav(pl.id)}
        ondblclick={(e) => startRenaming(pl, e)}
        aria-label="Seleccionar playlist {pl.name}"
      >
        {#if pl.rulesJson}
          <span class="playlist-smart-icon" title="Smart Playlist">
            <Icon name="sparkle" size={13} />
          </span>
        {:else}
          <span class="playlist-dot"></span>
        {/if}
        <span class="nav-label truncate" title={pl.name}>{pl.name}</span>
        <span class="nav-counter">{pl.trackCount}</span>
      </button>

      <!-- Acciones hover: Exportar .m3u8, Renombrar y Eliminar -->
      <div class="playlist-item-actions">
        <button
          type="button"
          class="pl-action-btn export-btn"
          onclick={(e) => handleExportM3u8(pl, e)}
          aria-label="Exportar playlist {pl.name} como .m3u8"
          title="Exportar como .m3u8"
        >
          <Icon name="download" size={12} />
        </button>
        <button
          type="button"
          class="pl-action-btn"
          onclick={(e) => startRenaming(pl, e)}
          aria-label="Renombrar playlist {pl.name}"
          title="Renombrar"
        >
          <Icon name="pencil" size={12} />
        </button>
        <button
          type="button"
          class="pl-action-btn delete-btn"
          onclick={(e) => handleDelete(pl, e)}
          aria-label="Eliminar playlist {pl.name}"
          title="Eliminar"
        >
          <Icon name="trash" size={12} />
        </button>
      </div>
    </div>
  {/if}
{/snippet}

<aside class="sidebar-shell" class:is-collapsed={collapsed} aria-label="Navegación principal">
  <!-- Un único scroll para biblioteca y playlists; el pie queda fijo -->
  <div class="sidebar-scroll">
    <!-- Sección Principal: Biblioteca / Vistas -->
    <div class="sidebar-group">
      <span class="group-heading">Biblioteca</span>
      <nav class="nav-list">
        <!-- Inicio (Home dashboard) -->
        <button
          type="button"
          class="nav-item-btn"
          class:is-active={activeNav === 'home'}
          onclick={() => selectNav('home')}
          title="Inicio"
        >
          <span class="nav-icon">
            <Icon name="home" size={18} />
          </span>
          <span class="nav-label">Inicio</span>
        </button>

        <!-- Explorar Online (v6, justo después de Inicio cuando onlineEnabled está activo) -->
        {#if settingsStore.onlineEnabled}
          <button
            type="button"
            class="nav-item-btn"
            class:is-active={activeNav === 'explore'}
            onclick={() => selectNav('explore')}
            title="Explorar Online"
          >
            <span class="nav-icon">
              <Icon name="cloud" size={18} />
            </span>
            <span class="nav-label">Explorar Online</span>
          </button>
        {/if}

        <!-- Canciones -->
        <button
          type="button"
          class="nav-item-btn"
          class:is-active={activeNav === 'all'}
          onclick={() => selectNav('all')}
          title="Canciones"
        >
          <span class="nav-icon">
            <Icon name="music" size={18} />
          </span>
          <span class="nav-label">Canciones</span>
          <span class="nav-counter">{totalTracksCount}</span>
        </button>

        <!-- Grupo fluido colapsable al pasar el mouse o hacer clic: Álbumes, Artistas, Géneros y Años -->
        <div
          class="catalog-hover-group"
          class:is-expanded={isCatalogExpanded}
          class:has-active-child={isCatalogChildActive}
          role="group"
          aria-label="Catálogo"
          onmouseenter={() => {
            catalogHovered = true;
          }}
          onmouseleave={() => {
            catalogHovered = false;
            catalogCollapsedOverride = false;
          }}
        >
          <button
            type="button"
            class="nav-item-btn catalog-group-trigger"
            class:is-active={isCatalogChildActive}
            onclick={handleCatalogTriggerClick}
            aria-expanded={isCatalogExpanded}
            title="Catálogo (Álbumes, Artistas, Géneros, Años)"
          >
            <span class="nav-icon">
              <Icon name="catalog" size={18} />
            </span>
            <span class="nav-label">Catálogo</span>
            <span class="catalog-chevron" aria-hidden="true">
              <Icon name="chevron-down" size={13} />
            </span>
          </button>

          <div class="catalog-sublist-wrap">
            <div class="catalog-sublist">
              <button
                type="button"
                class="nav-item-btn nav-subitem-btn"
                class:is-active={activeNav === 'albums'}
                onclick={() => selectNav('albums')}
                title="Álbumes"
              >
                <span class="nav-icon">
                  <Icon name="disc" size={16} />
                </span>
                <span class="nav-label">Álbumes</span>
                {#if albumsCount !== undefined}
                  <span class="nav-counter">{albumsCount}</span>
                {/if}
              </button>

              <button
                type="button"
                class="nav-item-btn nav-subitem-btn"
                class:is-active={activeNav === 'artists'}
                onclick={() => selectNav('artists')}
                title="Artistas"
              >
                <span class="nav-icon">
                  <Icon name="user" size={16} />
                </span>
                <span class="nav-label">Artistas</span>
                {#if artistsCount !== undefined}
                  <span class="nav-counter">{artistsCount}</span>
                {/if}
              </button>

              <button
                type="button"
                class="nav-item-btn nav-subitem-btn"
                class:is-active={activeNav === 'genres'}
                onclick={() => selectNav('genres')}
                title="Géneros"
              >
                <span class="nav-icon">
                  <Icon name="tag" size={16} />
                </span>
                <span class="nav-label">Géneros</span>
              </button>

              <button
                type="button"
                class="nav-item-btn nav-subitem-btn"
                class:is-active={activeNav === 'years'}
                onclick={() => selectNav('years')}
                title="Años"
              >
                <span class="nav-icon">
                  <Icon name="queue" size={16} />
                </span>
                <span class="nav-label">Años</span>
              </button>
            </div>
          </div>
        </div>

        <!-- Carpetas -->
        <button
          type="button"
          class="nav-item-btn"
          class:is-active={activeNav === 'folders'}
          onclick={() => selectNav('folders')}
          title="Carpetas"
        >
          <span class="nav-icon">
            <Icon name="folder" size={18} />
          </span>
          <span class="nav-label">Carpetas</span>
          {#if foldersCount !== undefined}
            <span class="nav-counter">{foldersCount}</span>
          {/if}
        </button>

        <!-- Favoritos -->
        <button
          type="button"
          class="nav-item-btn"
          class:is-active={activeNav === 'favorites'}
          onclick={() => selectNav('favorites')}
          title="Favoritos"
        >
          <span class="nav-icon heart-icon">
            <Icon name="heart-fill" size={18} />
          </span>
          <span class="nav-label">Favoritos</span>
          {#if favoritesCount > 0}
            <span class="nav-counter">{favoritesCount}</span>
          {/if}
        </button>

        <!-- Historial (v3) -->
        <button
          type="button"
          class="nav-item-btn"
          class:is-active={activeNav === 'history'}
          onclick={() => selectNav('history')}
          title="Historial"
        >
          <span class="nav-icon">
            <Icon name="refresh" size={18} />
          </span>
          <span class="nav-label">Historial</span>
        </button>

        <!-- Estadísticas (v3; Recap accesible desde Inicio y Estadísticas) -->
        <button
          type="button"
          class="nav-item-btn"
          class:is-active={activeNav === 'stats' || activeNav === 'wrapped'}
          onclick={() => selectNav('stats')}
          title="Estadísticas y Recap"
        >
          <span class="nav-icon">
            <Icon name="sliders" size={18} />
          </span>
          <span class="nav-label">Estadísticas</span>
        </button>

        <!-- Visualizador dedicado -->
        <button
          type="button"
          class="nav-item-btn"
          class:is-active={activeNav === 'visualizer'}
          onclick={() => selectNav('visualizer')}
          title="Visualizador"
        >
          <span class="nav-icon">
            <Icon name="visualizer" size={18} />
          </span>
          <span class="nav-label">Visualizador</span>
        </button>

        <!-- Descargas (WP54) -->
        <button
          type="button"
          class="nav-item-btn"
          class:is-active={activeNav === 'downloads'}
          onclick={() => selectNav('downloads')}
          title="Descargas"
        >
          <span class="nav-icon">
            <Icon name="download" size={18} />
          </span>
          <span class="nav-label">Descargas</span>
          {#if activeDownloadsCount > 0}
            <span class="nav-counter">{activeDownloadsCount}</span>
          {/if}
        </button>
      </nav>
    </div>

    <!-- Sección Playlists -->
    <div class="sidebar-group playlists-group">
      <div class="group-header-row">
        <div class="heading-with-count">
          <span class="group-heading">Playlists</span>
          <span class="playlists-count">{playlists.length}</span>
        </div>
        <div class="header-action-buttons">
          <button
            type="button"
            class="create-btn"
            onclick={handleImportM3u8}
            aria-label="Importar playlist .m3u8"
            title="Importar lista .m3u8"
          >
            <Icon name="upload" size={13} />
          </button>
          <button
            type="button"
            class="create-btn smart-btn"
            onclick={() => {
              editingSmartPlaylist = null;
              showSmartModal = true;
            }}
            aria-label="Crear Smart Playlist"
            title="Nueva Smart Playlist"
          >
            <Icon name="sparkle" size={13} />
          </button>
          <button
            type="button"
            class="create-btn"
            onclick={startCreating}
            aria-label="Crear nueva playlist"
            title="Crear nueva playlist"
          >
            <Icon name="plus" size={13} />
          </button>
        </div>
      </div>

      <!-- Input inline para crear playlist normal -->
      {#if isCreating}
        <div class="inline-input-wrapper">
          <span class="playlist-dot is-pending"></span>
          <input
            type="text"
            class="inline-text-input"
            placeholder="Nombre de playlist…"
            bind:value={newName}
            onkeydown={handleCreateKeydown}
            onblur={() => {
              if (newName.trim().length === 0) cancelCreate();
              else void commitCreate();
            }}
            use:focusInput
            aria-label="Nombre de la nueva playlist"
          />
        </div>
      {/if}

      <nav class="nav-list playlist-list">
        <!-- Playlists agrupadas por carpeta -->
        {#each folderGroups as group (group.folder)}
          {@const isCollapsed = collapsedFolders.has(group.folder)}
          <div class="playlist-folder-group">
            <button
              type="button"
              class="folder-group-header-btn"
              onclick={() => toggleFolder(group.folder)}
              aria-label="Carpeta {group.folder}, {isCollapsed ? 'colapsada' : 'expandida'}"
            >
              <span class="folder-chevron">
                <Icon name={isCollapsed ? 'caret-right' : 'caret-down'} size={12} />
              </span>
              <Icon name="folder" size={14} class="folder-icon" />
              <span class="folder-title truncate" title={group.folder}>{group.folder}</span>
              <span class="nav-counter">{group.items.length}</span>
            </button>

            {#if !isCollapsed}
              <div class="folder-items-container">
                {#each group.items as pl (pl.id)}
                  {@render playlistRow(pl)}
                {/each}
              </div>
            {/if}
          </div>
        {/each}

        <!-- Playlists sin carpeta (raíz) -->
        {#each rootPlaylists as pl (pl.id)}
          {@render playlistRow(pl)}
        {/each}
      </nav>
    </div>
  </div>

  <!-- Pie de navegación: Showcase y Ajustes -->
  <div class="sidebar-footer">
    <!-- Galería de componentes: solo visible en desarrollo -->
    {#if import.meta.env.DEV}
      <button
        type="button"
        class="nav-item-btn secondary-btn"
        class:is-active={activeNav === 'showcase'}
        onclick={() => selectNav('showcase')}
      >
        <span class="nav-icon">
          <Icon name="sliders" size={16} />
        </span>
        <span class="nav-label">Showcase UI</span>
      </button>
    {/if}

    <button
      type="button"
      class="nav-item-btn secondary-btn"
      class:is-active={activeNav === 'settings'}
      onclick={() => selectNav('settings')}
      title="Ajustes"
    >
      <span class="nav-icon">
        <Icon name="gear" size={16} />
      </span>
      <span class="nav-label">Ajustes</span>
    </button>

    {#if onToggleCollapse}
      <button
        type="button"
        class="nav-item-btn secondary-btn collapse-sidebar-btn"
        onclick={onToggleCollapse}
        aria-label={collapsed ? 'Expandir barra lateral' : 'Colapsar barra lateral'}
        aria-expanded={!collapsed}
        title={collapsed ? 'Expandir menú' : 'Colapsar menú'}
      >
        <span class="nav-icon">
          <Icon name="sidebar" size={16} />
        </span>
        <span class="nav-label">{collapsed ? 'Expandir menú' : 'Colapsar menú'}</span>
      </button>
    {/if}
  </div>
</aside>

<!-- Modal constructor de Smart Playlists -->
<SmartPlaylistModal
  open={showSmartModal}
  editingPlaylist={editingSmartPlaylist}
  onClose={() => {
    showSmartModal = false;
    editingSmartPlaylist = null;
  }}
  onSave={handleSaveSmartPlaylist}
/>

<!-- Toast neumórfico con botón Deshacer para borrado de playlist -->
<Toast
  visible={toastVisible}
  message={toastMessage}
  durationMs={6000}
  onUndo={handleUndoDelete}
  onDismiss={handleDismissToast}
/>

<style>
  .sidebar-shell {
    width: 220px;
    height: 100%;
    background-color: var(--surface);
    border-right: 1px solid var(--divider);
    display: flex;
    flex-direction: column;
    padding: var(--space-4) var(--space-3);
    box-sizing: border-box;
    user-select: none;
    flex-shrink: 0;
    overflow: hidden;
    transition: width var(--dur-normal) var(--ease-out);
  }

  .sidebar-shell.is-collapsed {
    width: 68px;
    padding: var(--space-4) var(--space-2);
  }

  .sidebar-shell.is-collapsed .group-heading,
  .sidebar-shell.is-collapsed .playlists-group,
  .sidebar-shell.is-collapsed .nav-label,
  .sidebar-shell.is-collapsed .nav-counter,
  .sidebar-shell.is-collapsed .catalog-chevron {
    display: none;
  }

  /* Grupo colapsable fluido por hover para Álbumes, Artistas, Géneros y Años */
  .catalog-hover-group {
    display: flex;
    flex-direction: column;
  }

  .catalog-chevron {
    display: inline-flex;
    align-items: center;
    color: var(--text-muted);
    transition: transform var(--dur-normal) var(--ease-out);
  }

  .catalog-hover-group.is-expanded .catalog-chevron {
    transform: rotate(180deg);
  }

  .catalog-sublist-wrap {
    display: grid;
    grid-template-rows: 0fr;
    opacity: 0;
    transition:
      grid-template-rows var(--dur-normal) var(--ease-out),
      opacity var(--dur-fast) var(--ease-out);
  }

  .catalog-hover-group.is-expanded .catalog-sublist-wrap {
    grid-template-rows: 1fr;
    opacity: 1;
  }

  .catalog-sublist {
    overflow: hidden;
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding-left: var(--space-3);
    margin-left: var(--space-3);
    border-left: 1px solid var(--divider);
  }

  .nav-subitem-btn {
    padding: 6px var(--space-2);
    font-size: var(--fs-xs);
  }

  .sidebar-shell.is-collapsed .catalog-sublist {
    padding-left: 0;
    margin-left: 0;
    border-left: none;
  }

  .sidebar-shell.is-collapsed .nav-item-btn {
    justify-content: center;
    padding: var(--space-2);
  }

  /* El margen negativo lleva el scroll al borde y deja sitio al anillo de foco */
  .sidebar-scroll {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    margin: calc(-1 * var(--space-1)) calc(-1 * var(--space-3)) 0;
    padding: var(--space-1) var(--space-3) var(--space-2);
    overflow-y: auto;
    overflow-x: hidden;
    scrollbar-width: thin;
    scrollbar-color: var(--divider) transparent;
  }

  .sidebar-group {
    display: flex;
    flex-direction: column;
    flex-shrink: 0;
    gap: var(--space-2);
  }

  .playlists-group {
    margin-top: var(--space-4);
  }

  .group-header-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 0 var(--space-2);
  }

  .heading-with-count {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  .group-heading {
    font-size: var(--fs-xs);
    font-weight: var(--fw-bold);
    color: var(--text-muted);
    text-transform: uppercase;
    letter-spacing: 0.08em;
  }

  .playlists-count {
    font-family: var(--font-mono);
    font-size: var(--fs-xs);
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }

  .header-action-buttons {
    display: flex;
    align-items: center;
    gap: 2px;
  }

  .create-btn {
    border: none;
    outline: none;
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
    padding: var(--space-1);
    border-radius: var(--radius-sm);
    display: flex;
    align-items: center;
    justify-content: center;
    transition:
      color var(--dur-fast) var(--ease-out),
      background-color var(--dur-fast) var(--ease-out);
  }

  .create-btn:hover {
    color: var(--brand-magenta-soft);
    background-color: var(--surface-row-hover);
  }

  .create-btn.smart-btn:hover {
    color: var(--brand-magenta);
  }

  .create-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  .nav-list {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }

  .playlist-folder-group {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    margin-bottom: var(--space-1);
  }

  .folder-group-header-btn {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    width: 100%;
    padding: 4px var(--space-2);
    border: none;
    outline: none;
    background: transparent;
    border-radius: var(--radius-sm);
    color: var(--text-secondary);
    font-size: var(--fs-xs);
    font-weight: var(--fw-bold);
    cursor: pointer;
    text-align: left;
    transition: background-color var(--dur-fast) var(--ease-out);
  }

  .folder-group-header-btn:hover {
    background-color: var(--surface-row-hover);
    color: var(--text-primary);
  }

  .folder-chevron {
    color: var(--text-muted);
    display: flex;
    align-items: center;
  }

  :global(.folder-icon) {
    color: var(--brand-magenta-soft);
    flex-shrink: 0;
  }

  .folder-title {
    flex: 1;
    min-width: 0;
    text-transform: capitalize;
  }

  .folder-items-container {
    padding-left: var(--space-3);
    border-left: 1px solid var(--divider);
    margin-left: var(--space-2);
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }

  .playlist-row-container {
    position: relative;
    display: flex;
    align-items: center;
    border-radius: var(--radius-control);
    transition: background-color var(--dur-fast) var(--ease-out);
  }

  .playlist-row-container.is-drag-target {
    background-color: var(--brand-magenta-subtle);
    box-shadow: var(--glow-active);
  }

  .nav-item-btn {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    width: 100%;
    padding: var(--space-2) var(--space-3);
    border: none;
    outline: none;
    background: transparent;
    border-radius: var(--radius-control);
    color: var(--text-secondary);
    font-family: var(--font-sans);
    font-size: var(--fs-sm);
    font-weight: var(--fw-medium);
    cursor: pointer;
    text-align: left;
    transition:
      background-color var(--dur-fast) var(--ease-out),
      color var(--dur-fast) var(--ease-out);
    box-sizing: border-box;
  }

  .nav-item-btn:hover {
    background-color: var(--surface-row-hover);
    color: var(--text-primary);
  }

  .nav-item-btn.is-active {
    background-color: var(--surface-row-active);
    color: var(--brand-magenta-soft);
    font-weight: var(--fw-bold);
  }

  .nav-item-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  .nav-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .nav-item-btn:hover .nav-icon,
  .nav-item-btn.is-active .nav-icon {
    color: var(--brand-magenta);
  }

  .heart-icon {
    color: var(--brand-magenta-soft);
  }

  .playlist-dot {
    width: 8px;
    height: 8px;
    border-radius: var(--radius-round);
    background-color: var(--text-muted);
    flex-shrink: 0;
    transition: background-color var(--dur-fast) var(--ease-out);
  }

  .playlist-dot.is-pending {
    background-color: var(--brand-magenta-soft);
  }

  .playlist-smart-icon {
    color: var(--brand-magenta);
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .nav-item-btn:hover .playlist-dot,
  .nav-item-btn.is-active .playlist-dot {
    background-color: var(--brand-magenta);
  }

  .nav-label {
    flex: 1;
    min-width: 0;
  }

  .truncate {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .nav-counter {
    font-family: var(--font-mono);
    font-size: var(--fs-xs);
    font-variant-numeric: tabular-nums;
    color: var(--text-muted);
    padding: 2px 6px;
    border-radius: var(--radius-sm);
    background-color: var(--divider);
    transition: opacity var(--dur-fast) var(--ease-out);
  }

  /* Acciones flotantes al hacer hover sobre un item de playlist */
  .playlist-item-actions {
    position: absolute;
    right: var(--space-2);
    display: none;
    align-items: center;
    gap: 2px;
    background-color: var(--surface-row-hover);
    padding: 2px 4px;
    border-radius: var(--radius-sm);
  }

  .playlist-row-container:hover .playlist-item-actions {
    display: flex;
  }

  .playlist-row-container:hover .nav-counter {
    opacity: 0;
  }

  .pl-action-btn {
    border: none;
    outline: none;
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
    padding: 3px;
    border-radius: var(--radius-sm);
    display: flex;
    align-items: center;
    justify-content: center;
    transition: color var(--dur-fast) var(--ease-out);
  }

  .pl-action-btn:hover {
    color: var(--brand-magenta-soft);
  }

  .pl-action-btn.delete-btn:hover {
    color: var(--status-danger);
  }

  .pl-action-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  /* Input inline para crear o renombrar */
  .inline-input-wrapper {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-1) var(--space-3);
    background-color: var(--surface-row-active);
    border-radius: var(--radius-control);
    box-sizing: border-box;
    box-shadow: var(--neu-inset);
  }

  .inline-input-wrapper.is-editing {
    background-color: var(--surface-row-hover);
  }

  .inline-text-input {
    border: none;
    outline: none;
    background: transparent;
    color: var(--text-primary);
    font-family: var(--font-sans);
    font-size: var(--fs-sm);
    font-weight: var(--fw-medium);
    width: 100%;
    padding: var(--space-1) 0;
  }

  .inline-text-input::placeholder {
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }

  .sidebar-footer {
    display: flex;
    flex-direction: column;
    flex-shrink: 0;
    gap: var(--space-1);
    padding-top: var(--space-3);
    border-top: 1px solid var(--divider);
  }

  .secondary-btn {
    font-size: var(--fs-xs);
  }

  :global([data-contrast='high']) .sidebar-shell {
    border-right: 1px solid var(--border-contrast);
  }

  :global([data-contrast='high']) .sidebar-footer {
    border-top: 1px solid var(--border-contrast);
  }

  :global([data-contrast='high']) .inline-input-wrapper {
    border: 1px solid var(--border-contrast);
  }

  /* Retro JP: secciones modulares con separadores nítidos, contadores mono y bloque contrastado */
  :global([data-style='retro-jp']) .sidebar-shell {
    background-color: var(--surface-elevated);
    border-right: 1.5px solid var(--divider);
  }

  :global([data-style='retro-jp']) .sidebar-scroll {
    gap: var(--space-3);
  }

  :global([data-style='retro-jp']) .playlists-group {
    margin-top: var(--space-1);
    padding-top: var(--space-3);
    border-top: 1.5px solid var(--divider);
  }

  :global([data-style='retro-jp']) .group-heading {
    font-family: var(--font-mono);
    letter-spacing: 0.1em;
    color: var(--text-secondary);
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  :global([data-style='retro-jp']) .group-heading::before {
    content: '';
    display: inline-block;
    width: 6px;
    height: 6px;
    border-radius: 1px;
    background-color: var(--brand-magenta);
    flex-shrink: 0;
  }

  :global([data-style='retro-jp']) .playlists-count {
    background-color: var(--surface);
    color: var(--text-secondary);
    border: 1px solid var(--divider);
    border-radius: var(--radius-control);
    padding: 1px 7px;
    font-weight: var(--fw-bold);
  }

  :global([data-style='retro-jp']) .create-btn {
    background-color: var(--surface);
    border: 1px solid var(--divider);
    border-radius: var(--radius-sm);
    color: var(--text-secondary);
    transition:
      color var(--dur-fast) var(--ease-out),
      background-color var(--dur-fast) var(--ease-out),
      border-color var(--dur-fast) var(--ease-out);
  }

  :global([data-style='retro-jp']) .create-btn:hover {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border-color: var(--brand-magenta);
  }

  :global([data-style='retro-jp']) .create-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='retro-jp']) .folder-group-header-btn {
    font-family: var(--font-mono);
    letter-spacing: 0.04em;
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
  }

  :global([data-style='retro-jp']) .folder-group-header-btn:hover {
    border-color: var(--divider);
  }

  :global([data-style='retro-jp']) .folder-group-header-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='retro-jp']) .folder-items-container {
    border-left: 1.5px solid var(--divider);
  }

  :global([data-style='retro-jp']) .playlist-row-container {
    border-radius: var(--radius-sm);
    transition: background-color var(--dur-fast) var(--ease-out);
  }

  :global([data-style='retro-jp']) .playlist-row-container.is-drag-target {
    background-color: var(--brand-magenta-subtle);
    box-shadow: none;
    outline: 1.5px solid var(--brand-magenta);
  }

  :global([data-style='retro-jp']) .nav-item-btn {
    border-radius: var(--radius-sm);
    border: 1.5px solid transparent;
    padding: 7px var(--space-3);
    transition:
      background-color var(--dur-fast) var(--ease-out),
      color var(--dur-fast) var(--ease-out),
      border-color var(--dur-fast) var(--ease-out);
  }

  :global([data-style='retro-jp']) .nav-item-btn:hover:not(.is-active) {
    background-color: var(--surface-row-hover);
    border-color: var(--divider);
    color: var(--text-primary);
  }

  :global([data-style='retro-jp']) .nav-item-btn.is-active {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border-color: var(--brand-magenta);
    font-weight: var(--fw-bold);
  }

  :global([data-style='retro-jp']) .nav-item-btn.is-active .nav-icon {
    color: var(--brand-magenta);
  }

  :global([data-style='retro-jp']) .nav-item-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='retro-jp']) .playlist-dot {
    border-radius: 2px;
    background-color: var(--retro-taupe);
  }

  :global([data-style='retro-jp']) .nav-item-btn.is-active .playlist-dot {
    background-color: var(--brand-magenta);
  }

  :global([data-style='retro-jp']) .nav-counter {
    background-color: var(--surface);
    color: var(--text-secondary);
    border: 1px solid var(--divider);
    border-radius: var(--radius-control);
    padding: 1px 7px;
    font-weight: var(--fw-bold);
  }

  :global([data-style='retro-jp']) .nav-item-btn.is-active .nav-counter {
    background-color: var(--surface);
    color: var(--text-primary);
    border-color: var(--brand-magenta);
  }

  :global([data-style='retro-jp']) .playlist-item-actions {
    background-color: var(--surface);
    border: 1px solid var(--divider);
    border-radius: var(--radius-sm);
  }

  :global([data-style='retro-jp']) .inline-input-wrapper {
    background-color: var(--surface);
    box-shadow: none;
    border: 1.5px solid var(--brand-magenta);
    border-radius: var(--radius-sm);
  }

  :global([data-style='retro-jp']) .sidebar-footer {
    border-top: 1.5px solid var(--divider);
  }

  :global([data-style='retro-jp'][data-contrast='high']) .sidebar-shell {
    border-right: 2px solid var(--border-contrast);
  }

  :global([data-style='retro-jp'][data-contrast='high']) .playlists-group,
  :global([data-style='retro-jp'][data-contrast='high']) .sidebar-footer {
    border-top: 2px solid var(--border-contrast);
  }

  /* B&W: separadores wireframe 1px, tipografía editorial en mayúsculas, contadores mono e inversión binaria */
  :global([data-style='bw']) .sidebar-shell {
    background-color: var(--surface);
    border-right: 1px solid var(--divider);
  }

  :global([data-style='bw']) .sidebar-scroll {
    gap: var(--space-3);
  }

  :global([data-style='bw']) .playlists-group {
    margin-top: var(--space-1);
    padding-top: var(--space-3);
    border-top: 1px solid var(--divider);
  }

  :global([data-style='bw']) .group-heading {
    font-family: var(--font-display);
    font-size: 13px;
    font-weight: 800;
    letter-spacing: 0.14em;
    text-transform: uppercase;
    color: var(--text-primary);
    -webkit-text-stroke: 0.85px var(--text-primary);
    -webkit-text-fill-color: transparent;
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  :global([data-style='bw']) .group-heading::before {
    content: '';
    display: inline-block;
    width: 6px;
    height: 6px;
    border: 1px solid var(--text-primary);
    transform: rotate(45deg);
    flex-shrink: 0;
  }

  :global([data-style='bw']) .playlists-count {
    font-family: var(--font-mono);
    font-variant-numeric: tabular-nums;
    background-color: var(--surface);
    color: var(--text-primary);
    border: 1px solid var(--divider);
    border-radius: var(--radius-sm);
    padding: 1px 6px;
    font-weight: var(--fw-bold);
  }

  :global([data-style='bw']) .create-btn {
    background-color: var(--surface);
    border: 1px solid var(--divider);
    border-radius: var(--radius-sm);
    color: var(--text-primary);
    transition: none;
  }

  :global([data-style='bw']) .create-btn:hover,
  :global([data-style='bw']) .create-btn.smart-btn:hover {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border-color: var(--surface-contrast);
  }

  :global([data-style='bw']) .create-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='bw']) .folder-group-header-btn {
    font-family: var(--font-mono);
    letter-spacing: 0.06em;
    text-transform: uppercase;
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    transition: none;
  }

  :global([data-style='bw']) .folder-group-header-btn:hover {
    background-color: var(--surface-row-hover);
    border-color: var(--divider);
    color: var(--text-primary);
  }

  :global([data-style='bw']) .folder-group-header-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='bw']) .folder-items-container {
    border-left: 1px solid var(--divider);
  }

  :global([data-style='bw']) .playlist-row-container {
    border-radius: var(--radius-sm);
    transition: none;
  }

  :global([data-style='bw']) .playlist-row-container.is-drag-target {
    background-color: var(--surface-row-active);
    box-shadow: none;
    outline: 1px solid var(--border-contrast);
  }

  :global([data-style='bw']) .nav-item-btn {
    border-radius: var(--radius-sm);
    border: 1px solid transparent;
    padding: 7px var(--space-3);
    font-family: var(--font-sans);
    font-size: var(--fs-xs);
    font-weight: var(--fw-bold);
    letter-spacing: 0.05em;
    text-transform: uppercase;
    color: var(--text-secondary);
    transition: none;
  }

  :global([data-style='bw']) .nav-item-btn.playlist-item {
    text-transform: none;
    font-weight: var(--fw-medium);
    letter-spacing: 0.01em;
  }

  :global([data-style='bw']) .nav-item-btn:hover:not(.is-active) {
    background-color: var(--surface-row-hover);
    border-color: var(--divider);
    color: var(--text-primary);
  }

  :global([data-style='bw']) .nav-item-btn:hover:not(.is-active) .nav-icon {
    color: var(--text-primary);
  }

  :global([data-style='bw']) .nav-item-btn.is-active {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border-color: var(--surface-contrast);
    font-weight: var(--fw-bold);
  }

  :global([data-style='bw']) .nav-item-btn.is-active .nav-icon,
  :global([data-style='bw']) .nav-item-btn.is-active .heart-icon,
  :global([data-style='bw']) .nav-item-btn.is-active .playlist-smart-icon {
    color: var(--text-on-contrast);
  }

  :global([data-style='bw']) .nav-item-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='bw']) .heart-icon,
  :global([data-style='bw']) .playlist-smart-icon {
    color: var(--text-primary);
  }

  :global([data-style='bw']) .playlist-dot {
    width: 6px;
    height: 6px;
    border-radius: var(--radius-sm);
    background-color: var(--text-muted);
    transition: none;
  }

  :global([data-style='bw']) .nav-item-btn:hover .playlist-dot {
    background-color: var(--text-primary);
  }

  :global([data-style='bw']) .nav-item-btn.is-active .playlist-dot {
    background-color: var(--text-on-contrast);
  }

  :global([data-style='bw']) .nav-counter {
    font-family: var(--font-mono);
    font-variant-numeric: tabular-nums;
    background-color: var(--surface);
    color: var(--text-secondary);
    border: 1px solid var(--divider);
    border-radius: var(--radius-sm);
    padding: 1px 6px;
    font-weight: var(--fw-bold);
  }

  :global([data-style='bw']) .nav-item-btn.is-active .nav-counter {
    background-color: transparent;
    color: var(--text-on-contrast);
    border-color: var(--text-on-contrast);
  }

  :global([data-style='bw']) .playlist-item-actions {
    background-color: var(--surface);
    border: 1px solid var(--divider);
    border-radius: var(--radius-sm);
  }

  :global([data-style='bw']) .pl-action-btn {
    border-radius: var(--radius-sm);
    color: var(--text-primary);
    transition: none;
  }

  :global([data-style='bw']) .pl-action-btn:hover,
  :global([data-style='bw']) .pl-action-btn.delete-btn:hover {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
  }

  :global([data-style='bw']) .inline-input-wrapper {
    background-color: var(--surface);
    box-shadow: none;
    border: 1px solid var(--border-contrast);
    border-radius: var(--radius-sm);
  }

  :global([data-style='bw']) .sidebar-footer {
    border-top: 1px solid var(--divider);
  }

  :global([data-style='bw'][data-contrast='high']) .group-heading {
    -webkit-text-stroke: 0;
    -webkit-text-fill-color: var(--text-primary);
  }

  :global([data-style='bw'][data-contrast='high']) .group-heading::before {
    background-color: var(--text-primary);
  }

  :global([data-style='bw'][data-contrast='high']) .sidebar-shell {
    border-right: 2px solid var(--border-contrast);
  }

  :global([data-style='bw'][data-contrast='high']) .playlists-group,
  :global([data-style='bw'][data-contrast='high']) .sidebar-footer {
    border-top: 2px solid var(--border-contrast);
  }

  /* Ventanas poco altas: filas compactas para que asomen las playlists */
  @media (max-height: 820px) {
    .sidebar-shell {
      padding-top: var(--space-3);
      padding-bottom: var(--space-2);
    }

    .sidebar-scroll .nav-list {
      gap: 2px;
    }

    .sidebar-shell .sidebar-scroll .nav-item-btn,
    .sidebar-shell .sidebar-footer .nav-item-btn {
      padding-top: var(--space-1);
      padding-bottom: var(--space-1);
    }

    .sidebar-shell .playlists-group {
      margin-top: var(--space-2);
      padding-top: var(--space-2);
    }
  }
</style>
