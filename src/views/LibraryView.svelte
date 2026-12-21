<script lang="ts">
  import type { LibraryScanEvent, Playlist, SortDir, SortKey, TrackRow } from '../lib/ipc/types';
  import { trackDeleteFile } from '../lib/ipc';
  import { formatDuration } from '../lib/mock/data';
  import { formatFileDate, type DateFilterState } from '../lib/date-filter';
  import DateFilterBar from '../lib/components/DateFilterBar.svelte';
  import VirtualList from '../lib/components/VirtualList.svelte';
  import StarIndicator from '../lib/components/StarIndicator.svelte';
  import StarRating from '../lib/components/StarRating.svelte';
  import { libraryStore } from '../lib/stores';
  import { tableColumnsStore } from '../lib/stores/table-columns.svelte';
  import NeuButton from '../lib/components/NeuButton.svelte';
  import NeuIconButton from '../lib/components/NeuIconButton.svelte';
  import Icon from '../lib/components/Icon.svelte';
  import ContextMenu from '../lib/components/ContextMenu.svelte';
  import ScanProgressBanner from '../lib/components/ScanProgressBanner.svelte';
  import OnboardingModal from '../lib/components/OnboardingModal.svelte';
  import BatchEditModal from '../lib/components/BatchEditModal.svelte';
  import MetadataLookupModal from '../lib/components/MetadataLookupModal.svelte';

  interface Props {
    title?: string;
    tracks?: TrackRow[];
    currentTrackId?: number | null;
    isPlaying?: boolean;
    sortKey?: SortKey;
    sortDir?: SortDir;
    playlists?: Playlist[];
    isScanning?: boolean;
    scanProgress?: LibraryScanEvent | null;
    rootsCount?: number;
    failedTrackIds?: Set<number>;
    offlineNotice?: string | null;
    playlistId?: number | null;
    /** Muestra las columnas Modificado/Creado y la barra de filtro por fecha (vista de carpeta). */
    showDateTools?: boolean;
    dateFilter?: DateFilterState;
    onDateFilterChange?: (next: DateFilterState) => void;
    onSelectTrack?: (track: TrackRow) => void;
    onPlayTrack?: (track: TrackRow, index: number) => void;
    onToggleFavorite?: (trackId: number) => void;
    onSort?: (key: SortKey) => void;
    onGoToSettings?: () => void;
    onOpenFiles?: () => Promise<void>;
    onAddLocalFolder?: () => Promise<void>;
    onAddDriveFolder?: () => Promise<void>;
    onAddToQueue?: (trackId: number, mode: 'next' | 'end') => void;
    onAddToPlaylist?: (trackId: number, playlistId: number) => void;
    onBatchAddToPlaylist?: (trackIds: number[], playlistId: number) => Promise<void> | void;
    onRemoveFromPlaylist?: (trackId: number) => void;
    onMoveTrack?: (trackId: number, newPosition: number) => void;
    onEditTrack?: (trackId: number) => void;
    onBatchSaved?: () => void;
    /** Filtro "valoración mínima" (0 = sin filtro). La barra de filtros v3 solo aparece si hay callbacks. */
    minRating?: number;
    onMinRatingChange?: (value: number) => void;
    /** Filtro "solo perdidas" (pistas con `missing`). */
    missingOnly?: boolean;
    onMissingOnlyChange?: (value: boolean) => void;
    /** `true` cuando la búsqueda no tuvo resultados exactos y se muestran resultados aproximados. */
    fuzzyActive?: boolean;
    /** Texto buscado, para el indicador de resultados aproximados. */
    searchTerm?: string;
    /** Se invoca tras cambiar una valoración (para reordenar/refiltrar). */
    onRatingChanged?: (trackId: number, value: number | null) => void;
  }

  let {
    title = 'Biblioteca',
    tracks = [],
    currentTrackId = null,
    isPlaying = false,
    sortKey = 'title',
    sortDir = 'asc',
    playlists = [],
    isScanning = false,
    scanProgress = null,
    rootsCount = 1,
    failedTrackIds = new Set<number>(),
    offlineNotice = null,
    playlistId = null,
    showDateTools = false,
    dateFilter,
    onDateFilterChange,
    onSelectTrack,
    onPlayTrack,
    onToggleFavorite,
    onSort,
    onGoToSettings,
    onOpenFiles,
    onAddLocalFolder,
    onAddDriveFolder,
    onAddToQueue,
    onAddToPlaylist,
    onBatchAddToPlaylist,
    onRemoveFromPlaylist,
    onMoveTrack,
    onEditTrack,
    onBatchSaved,
    minRating = 0,
    onMinRatingChange,
    missingOnly = false,
    onMissingOnlyChange,
    fuzzyActive = false,
    searchTerm = '',
    onRatingChanged,
  }: Props = $props();

  const hasV3Filters = $derived(Boolean(onMinRatingChange || onMissingOnlyChange));
  const visCols = $derived(tableColumnsStore.visible);

  // Columnas redimensionables (persistidas en localStorage)
  type ResizableCol =
    | 'title'
    | 'artist'
    | 'album'
    | 'year'
    | 'playCount'
    | 'rating'
    | 'durationMs'
    | 'mtime'
    | 'ctime';

  const COL_WIDTHS_STORAGE_KEY = 'cx-library-col-widths';
  const COL_MIN_WIDTHS: Record<ResizableCol, number> = {
    title: 140,
    artist: 90,
    album: 90,
    year: 46,
    playCount: 48,
    rating: 72,
    durationMs: 60,
    mtime: 84,
    ctime: 84,
  };

  function loadSavedColWidths(): Partial<Record<ResizableCol, number>> {
    try {
      const raw = localStorage.getItem(COL_WIDTHS_STORAGE_KEY);
      if (!raw) return {};
      const parsed = JSON.parse(raw) as Record<string, unknown>;
      const out: Partial<Record<ResizableCol, number>> = {};
      for (const key of Object.keys(COL_MIN_WIDTHS) as ResizableCol[]) {
        const val = parsed[key];
        if (typeof val === 'number' && Number.isFinite(val)) {
          out[key] = Math.max(COL_MIN_WIDTHS[key], Math.min(800, Math.round(val)));
        }
      }
      return out;
    } catch {
      return {};
    }
  }

  function saveColWidths(next: Partial<Record<ResizableCol, number>>) {
    try {
      localStorage.setItem(COL_WIDTHS_STORAGE_KEY, JSON.stringify(next));
    } catch {
      // Ignora si localStorage no está disponible
    }
  }

  let colWidths = $state<Partial<Record<ResizableCol, number>>>(loadSavedColWidths());
  let resizingCol = $state<ResizableCol | null>(null);

  function colStyle(col: ResizableCol): string | undefined {
    const w = colWidths[col];
    if (typeof w !== 'number') return undefined;
    return `width: ${w}px; min-width: ${COL_MIN_WIDTHS[col]}px; flex: 0 0 ${w}px;`;
  }

  function startColResize(e: PointerEvent, col: ResizableCol) {
    e.preventDefault();
    e.stopPropagation();
    const handle = e.currentTarget as HTMLElement | null;
    const cell = handle?.parentElement;
    if (!cell) return;
    const startX = e.clientX;
    const startWidth = cell.getBoundingClientRect().width;
    resizingCol = col;

    const onMove = (ev: PointerEvent) => {
      const nextWidth = Math.max(
        COL_MIN_WIDTHS[col],
        Math.min(800, Math.round(startWidth + (ev.clientX - startX))),
      );
      colWidths = { ...colWidths, [col]: nextWidth };
    };

    const onUp = () => {
      window.removeEventListener('pointermove', onMove);
      window.removeEventListener('pointerup', onUp);
      resizingCol = null;
      saveColWidths(colWidths);
    };

    window.addEventListener('pointermove', onMove);
    window.addEventListener('pointerup', onUp);
  }

  function resetColWidth(e: MouseEvent, col: ResizableCol) {
    e.preventDefault();
    e.stopPropagation();
    const next = { ...colWidths };
    delete next[col];
    colWidths = next;
    saveColWidths(next);
  }

  /** Valoración vigente de una pista (la editada en esta sesión tiene prioridad). */
  function ratingOf(track: TrackRow): number | null {
    return libraryStore.ratingFor(track.id, track.rating);
  }

  async function handleSetRating(track: TrackRow, value: number | null) {
    try {
      await libraryStore.setRating(track.id, value);
      onRatingChanged?.(track.id, value);
    } catch (err) {
      console.error('Error guardando la valoración:', err);
    }
  }

  // Estado de selección múltiple y edición en lote
  let selectedTrackIds = $state<Set<number>>(new Set());
  let lastSelectedIndex = $state<number | null>(null);
  let showBatchModal = $state(false);
  /** v5: pistas abiertas en el buscador de metadatos (vacío = cerrado). */
  let metadataTracks = $state<TrackRow[]>([]);
  let showBatchPlaylistMenu = $state(false);
  let batchPlaylistFeedback = $state<string | null>(null);
  let batchPlaylistFeedbackTimer: ReturnType<typeof setTimeout> | null = null;
  let batchPlaylistAnchor = $state<HTMLDivElement | null>(null);

  const manualPlaylists = $derived(playlists.filter((p) => !p.rulesJson));

  $effect(() => {
    if (selectedTrackIds.size <= 1) {
      showBatchPlaylistMenu = false;
    }
  });

  $effect(() => {
    if (!showBatchPlaylistMenu || typeof document === 'undefined') return;
    function onDocPointerDown(e: PointerEvent) {
      if (batchPlaylistAnchor && !batchPlaylistAnchor.contains(e.target as Node)) {
        showBatchPlaylistMenu = false;
      }
    }
    function onDocKeyDown(e: KeyboardEvent) {
      if (e.key === 'Escape') {
        showBatchPlaylistMenu = false;
      }
    }
    document.addEventListener('pointerdown', onDocPointerDown);
    document.addEventListener('keydown', onDocKeyDown);
    return () => {
      document.removeEventListener('pointerdown', onDocPointerDown);
      document.removeEventListener('keydown', onDocKeyDown);
    };
  });

  // Estado del menú contextual neumórfico
  let contextMenuVisible = $state(false);
  let contextMenuX = $state(0);
  let contextMenuY = $state(0);
  let contextMenuTrack = $state<TrackRow | null>(null);
  let deleteConfirmTrack = $state<TrackRow | null>(null);
  let deletingFile = $state(false);
  let deleteError = $state<string | null>(null);

  async function confirmDeleteFile() {
    if (!deleteConfirmTrack || deletingFile) return;
    deletingFile = true;
    deleteError = null;
    try {
      await trackDeleteFile(deleteConfirmTrack.id);
      const deletedId = deleteConfirmTrack.id;
      deleteConfirmTrack = null;
      if (selectedTrackIds.has(deletedId)) {
        const nextSel = new Set(selectedTrackIds);
        nextSel.delete(deletedId);
        selectedTrackIds = nextSel;
      }
      onBatchSaved?.();
    } catch (err) {
      deleteError =
        err instanceof Error
          ? err.message
          : typeof err === 'object' && err && 'message' in err
            ? String((err as { message: unknown }).message)
            : 'No se pudo eliminar el archivo del disco.';
    } finally {
      deletingFile = false;
    }
  }

  // Modal de Onboarding para añadir carpetas
  let showOnboardingModal = $state(false);

  function openContextMenu(e: MouseEvent, track: TrackRow) {
    e.preventDefault();
    e.stopPropagation();
    contextMenuTrack = track;
    contextMenuX = e.clientX;
    contextMenuY = e.clientY;
    contextMenuVisible = true;
  }

  function openContextMenuFromButton(e: MouseEvent, track: TrackRow) {
    e.stopPropagation();
    const btn = e.currentTarget as HTMLElement;
    const rect = btn.getBoundingClientRect();
    contextMenuTrack = track;
    contextMenuX = rect.left - 180;
    contextMenuY = rect.bottom + 4;
    contextMenuVisible = true;
  }

  function closeContextMenu() {
    contextMenuVisible = false;
    contextMenuTrack = null;
  }

  function handleRowDblClick(track: TrackRow, index: number) {
    onPlayTrack?.(track, index);
  }

  function handleRowClick(e: MouseEvent, track: TrackRow, index: number) {
    if (e.ctrlKey || e.metaKey) {
      const next = new Set(selectedTrackIds);
      if (next.has(track.id)) {
        next.delete(track.id);
      } else {
        next.add(track.id);
      }
      selectedTrackIds = next;
      lastSelectedIndex = index;
    } else if (e.shiftKey && lastSelectedIndex !== null) {
      const start = Math.min(lastSelectedIndex, index);
      const end = Math.max(lastSelectedIndex, index);
      const next = new Set(selectedTrackIds);
      for (let i = start; i <= end; i++) {
        if (tracks[i]) next.add(tracks[i].id);
      }
      selectedTrackIds = next;
    } else {
      if (selectedTrackIds.size > 0 && !selectedTrackIds.has(track.id)) {
        selectedTrackIds = new Set([track.id]);
      }
      lastSelectedIndex = index;
    }
    onSelectTrack?.(track);
  }

  function handleBatchPlay() {
    const ids = Array.from(selectedTrackIds);
    if (ids.length === 0) return;
    const firstTrack = tracks.find((t) => t.id === ids[0]);
    if (firstTrack) {
      const idx = tracks.findIndex((t) => t.id === firstTrack.id);
      onPlayTrack?.(firstTrack, idx >= 0 ? idx : 0);
    }
    for (let i = 1; i < ids.length; i++) {
      onAddToQueue?.(ids[i], 'end');
    }
  }

  function handleBatchAddToQueue() {
    for (const id of selectedTrackIds) {
      onAddToQueue?.(id, 'end');
    }
  }

  async function handleBatchAddToPlaylistSelect(targetPlaylistId: number) {
    const ids = Array.from(selectedTrackIds);
    if (ids.length === 0) return;
    showBatchPlaylistMenu = false;

    if (onBatchAddToPlaylist) {
      await onBatchAddToPlaylist(ids, targetPlaylistId);
    } else if (onAddToPlaylist) {
      for (const id of ids) {
        onAddToPlaylist(id, targetPlaylistId);
      }
    }

    const plName = manualPlaylists.find((p) => p.id === targetPlaylistId)?.name;
    batchPlaylistFeedback = plName ? `En «${plName}»` : 'Añadido';
    if (batchPlaylistFeedbackTimer) clearTimeout(batchPlaylistFeedbackTimer);
    batchPlaylistFeedbackTimer = setTimeout(() => {
      batchPlaylistFeedback = null;
      batchPlaylistFeedbackTimer = null;
    }, 2200);
  }

  function handlePlayNow(track: TrackRow) {
    const idx = tracks.findIndex((t) => t.id === track.id);
    onPlayTrack?.(track, idx >= 0 ? idx : 0);
  }

  function handlePlayNext(track: TrackRow) {
    onAddToQueue?.(track.id, 'next');
  }

  function handleAddToQueueEnd(track: TrackRow) {
    onAddToQueue?.(track.id, 'end');
  }

  function handleAddToPlaylist(track: TrackRow, playlistId: number) {
    onAddToPlaylist?.(track.id, playlistId);
  }

  function isTrackUnavailable(track: TrackRow): boolean {
    return track.missing || failedTrackIds.has(track.id);
  }

  // Estado y lógica para Drag & Drop y reordenamiento de playlist
  let draggedTrack = $state<TrackRow | null>(null);
  let reorderTargetIndex = $state<number | null>(null);
  let trackPositions = $state<Map<number, number>>(new Map());

  function getPositionOfIndex(idx: number): number {
    if (idx < 0 || idx >= tracks.length) return 0;
    const t = tracks[idx];
    return trackPositions.get(t.id) ?? (idx + 1) * 1000;
  }

  function handleDragStart(e: DragEvent, track: TrackRow) {
    draggedTrack = track;
    if (e.dataTransfer) {
      e.dataTransfer.setData('application/json', JSON.stringify({ trackId: track.id }));
      e.dataTransfer.setData('text/plain', String(track.id));
      e.dataTransfer.effectAllowed = 'copyMove';
    }
  }

  function handleDragEnd() {
    draggedTrack = null;
    reorderTargetIndex = null;
  }

  function handleRowDragOver(e: DragEvent, idx: number) {
    if (!playlistId) return;
    e.preventDefault();
    if (e.dataTransfer) {
      e.dataTransfer.dropEffect = 'move';
    }
    reorderTargetIndex = idx;
  }

  function handleRowDrop(e: DragEvent, targetIdx: number) {
    if (!playlistId) return;
    e.preventDefault();
    reorderTargetIndex = null;

    let trackId = draggedTrack ? draggedTrack.id : null;
    if (trackId === null) {
      const json = e.dataTransfer?.getData('application/json');
      if (json) {
        try {
          const p = JSON.parse(json);
          if (typeof p.trackId === 'number') trackId = p.trackId;
        } catch {
          // Ignora payload JSON no válido
        }
      }
    }

    if (trackId === null) {
      const text = e.dataTransfer?.getData('text/plain');
      if (text && !isNaN(Number(text))) {
        trackId = Number(text);
      }
    }

    if (trackId === null) return;

    const fromIdx = tracks.findIndex((t) => t.id === trackId);
    if (fromIdx === -1 || fromIdx === targetIdx) return;

    let newPos: number;
    if (targetIdx < fromIdx) {
      const prevPos = targetIdx > 0 ? getPositionOfIndex(targetIdx - 1) : 0;
      const nextPos = getPositionOfIndex(targetIdx);
      newPos = (prevPos + nextPos) / 2;
    } else {
      const prevPos = getPositionOfIndex(targetIdx);
      const nextPos =
        targetIdx < tracks.length - 1 ? getPositionOfIndex(targetIdx + 1) : prevPos + 2000;
      newPos = (prevPos + nextPos) / 2;
    }

    trackPositions.set(trackId, newPos);
    onMoveTrack?.(trackId, newPos);
  }

  function handleMoveUp(e: MouseEvent, track: TrackRow, idx: number) {
    e.stopPropagation();
    if (!playlistId || idx <= 0) return;
    const prevPos = idx > 1 ? getPositionOfIndex(idx - 2) : 0;
    const nextPos = getPositionOfIndex(idx - 1);
    const newPos = (prevPos + nextPos) / 2;
    trackPositions.set(track.id, newPos);
    onMoveTrack?.(track.id, newPos);
  }

  function handleMoveDown(e: MouseEvent, track: TrackRow, idx: number) {
    e.stopPropagation();
    if (!playlistId || idx >= tracks.length - 1) return;
    const prevPos = getPositionOfIndex(idx + 1);
    const nextPos = idx + 2 < tracks.length ? getPositionOfIndex(idx + 2) : prevPos + 2000;
    const newPos = (prevPos + nextPos) / 2;
    trackPositions.set(track.id, newPos);
    onMoveTrack?.(track.id, newPos);
  }

  function handleRemoveFromPlaylist(e: MouseEvent, track: TrackRow) {
    e.stopPropagation();
    onRemoveFromPlaylist?.(track.id);
  }
</script>

<div class="library-view-container">
  <!-- Aviso flotante si una pista falló por OFFLINE_UNAVAILABLE -->
  {#if offlineNotice}
    <div class="offline-alert-banner" role="alert">
      <span class="alert-icon">
        <Icon name="alert-triangle" size={16} />
      </span>
      <span class="alert-text">{offlineNotice}</span>
    </div>
  {/if}

  <!-- Cabecera de la vista -->
  <header class="library-header">
    <div class="title-block">
      <h1 class="library-title">{title}</h1>
      <span class="track-count-badge">
        {tracks.length.toLocaleString('es-ES')} pistas
      </span>
    </div>

    <div class="header-actions">
      {#if onOpenFiles}
        <NeuButton
          variant="default"
          size="sm"
          onclick={() => void onOpenFiles()}
          ariaLabel="Abrir archivos de audio"
        >
          <Icon name="play" size={14} />
          <span>Abrir archivos…</span>
        </NeuButton>
      {/if}

      <!-- Botón para abrir Onboarding / Selección de carpetas -->
      <NeuButton
        variant="default"
        size="sm"
        onclick={() => (showOnboardingModal = true)}
        ariaLabel="Añadir carpeta a la biblioteca"
      >
        <Icon name="folder" size={14} />
        <span>Añadir carpeta…</span>
      </NeuButton>

      {#if onGoToSettings}
        <NeuIconButton ariaLabel="Ir a Ajustes de Biblioteca" size="sm" onclick={onGoToSettings}>
          <Icon name="gear" size={15} />
        </NeuIconButton>
      {/if}
    </div>
  </header>

  <!-- Banner de escaneo en vivo conectado a library://scan -->
  {#if isScanning || (scanProgress && scanProgress.phase !== 'done')}
    <ScanProgressBanner {isScanning} {scanProgress} />
  {/if}

  <!-- Filtro por fecha de modificación/creación (solo al explorar una carpeta) -->
  {#if showDateTools && dateFilter}
    <DateFilterBar filter={dateFilter} onChange={onDateFilterChange} />
  {/if}

  <!-- Filtros v3: valoración mínima, solo perdidas e indicador de búsqueda aproximada -->
  {#if hasV3Filters && !(tracks.length === 0 && rootsCount === 0)}
    <div class="v3-filter-bar" role="group" aria-label="Filtros de la biblioteca">
      {#if onMinRatingChange}
        <div class="filter-item">
          <span class="filter-label" id="min-rating-label">Valoración mínima</span>
          <StarRating
            value={minRating > 0 ? minRating : null}
            label="Valoración mínima"
            size={16}
            onChange={(v) => onMinRatingChange?.(v ?? 0)}
          />
          {#if minRating > 0}
            <span class="filter-value mono-tabular">≥ {minRating}</span>
            <button
              type="button"
              class="filter-clear-btn"
              onclick={() => onMinRatingChange?.(0)}
              aria-label="Quitar filtro de valoración mínima"
            >
              <Icon name="close" size={11} />
            </button>
          {/if}
        </div>
      {/if}

      {#if onMissingOnlyChange}
        <button
          type="button"
          class="filter-toggle-btn"
          class:is-active={missingOnly}
          aria-pressed={missingOnly}
          onclick={() => onMissingOnlyChange?.(!missingOnly)}
        >
          <Icon name="alert-triangle" size={13} />
          <span>Solo perdidas</span>
        </button>
      {/if}

      {#if fuzzyActive}
        <span class="fuzzy-indicator" role="status" data-fuzzy="true">
          <Icon name="search" size={13} />
          <span>
            Resultados aproximados{searchTerm.trim() ? ` para «${searchTerm.trim()}»` : ''}
          </span>
        </span>
      {/if}
    </div>
  {/if}

  {#if tracks.length === 0 && rootsCount === 0}
    <!-- Onboarding de 1 paso integrado cuando no hay raíces ni pistas (§WP09) -->
    <div class="onboarding-full-frame">
      <div class="onboarding-integrated-card">
        <div class="empty-icon-ring">
          <Icon name="music" size={44} />
        </div>
        <h2 class="empty-title">Elige tu carpeta de música (Local o Google Drive)</h2>
        <p class="empty-desc">
          CX Player reproduce tu colección en alta fidelidad y streaming sin duplicar
          almacenamiento. Añade una carpeta para comenzar a disfrutar de tu música con sonido puro.
        </p>

        <div class="onboarding-action-cards">
          <!-- Opción 1: Carpeta Local -->
          <div class="action-card">
            <div class="card-top">
              <span class="card-icon">
                <Icon name="folder" size={20} />
              </span>
              <span class="card-heading">Carpeta Local</span>
            </div>
            <p class="card-info">
              Indexa carpetas de tu equipo (FLAC, MP3, WAV, AAC) a máxima velocidad.
            </p>
            <NeuButton variant="accent" size="sm" onclick={onAddLocalFolder}>
              <Icon name="folder" size={14} />
              <span>Seleccionar carpeta local</span>
            </NeuButton>
          </div>

          <!-- Opción 2: Google Drive -->
          <div class="action-card">
            <div class="card-top">
              <span class="card-icon drive-accent">
                <Icon name="cloud" size={20} />
              </span>
              <span class="card-heading">Google Drive (G:\)</span>
            </div>
            <p class="card-info">
              Sincroniza y reproduce por streaming tu unidad en la nube sin descargar todo.
            </p>
            <NeuButton variant="default" size="sm" onclick={onAddDriveFolder}>
              <Icon name="cloud" size={14} />
              <span>Conectar Google Drive</span>
            </NeuButton>
          </div>
        </div>
      </div>
    </div>
  {:else if tracks.length === 0}
    <!-- Estado sin resultados de búsqueda o carpeta vacía -->
    <div class="empty-state-shell">
      <div class="empty-state-card">
        <div class="empty-icon-ring">
          <Icon name="search" size={36} />
        </div>
        <h2 class="empty-title">No se encontraron pistas</h2>
        <p class="empty-desc">
          Prueba con otro término de búsqueda o añade más carpetas en los Ajustes de CX Player.
        </p>
        <div class="empty-actions">
          <NeuButton variant="accent" onclick={() => (showOnboardingModal = true)}>
            <Icon name="folder" size={15} />
            <span>Añadir otra carpeta</span>
          </NeuButton>
        </div>
      </div>
    </div>
  {:else}
    <!-- Cabecera de columnas ordenables y redimensionables (§WP09: title, artist, album, durationMs, addedAt, year, playCount, mtime, ctime) -->
    <div class="columns-header" class:is-resizing={resizingCol !== null} role="row">
      <div class="col-num">#</div>

      <!-- Título -->
      <div class="col-slot col-title" style={colStyle('title')}>
        <button
          type="button"
          class="col-btn"
          onclick={() => onSort?.('title')}
          aria-label="Ordenar por título"
        >
          <span>Título</span>
          {#if sortKey === 'title'}
            <Icon name={sortDir === 'asc' ? 'arrow-up' : 'arrow-down'} size={12} />
          {/if}
        </button>
        <span
          class="col-resizer"
          class:is-active={resizingCol === 'title'}
          role="separator"
          aria-orientation="vertical"
          aria-label="Redimensionar columna Título"
          title="Arrastra para redimensionar · Doble clic para restablecer"
          onpointerdown={(e) => startColResize(e, 'title')}
          ondblclick={(e) => resetColWidth(e, 'title')}
        ></span>
      </div>

      <!-- Artista -->
      {#if visCols.artist}
        <div class="col-slot col-artist" style={colStyle('artist')}>
          <button
            type="button"
            class="col-btn"
            onclick={() => onSort?.('artist')}
            aria-label="Ordenar por artista"
          >
            <span>Artista</span>
            {#if sortKey === 'artist'}
              <Icon name={sortDir === 'asc' ? 'arrow-up' : 'arrow-down'} size={12} />
            {/if}
          </button>
          <span
            class="col-resizer"
            class:is-active={resizingCol === 'artist'}
            role="separator"
            aria-orientation="vertical"
            aria-label="Redimensionar columna Artista"
            title="Arrastra para redimensionar · Doble clic para restablecer"
            onpointerdown={(e) => startColResize(e, 'artist')}
            ondblclick={(e) => resetColWidth(e, 'artist')}
          ></span>
        </div>
      {/if}

      <!-- Álbum -->
      {#if visCols.album}
        <div class="col-slot col-album" style={colStyle('album')}>
          <button
            type="button"
            class="col-btn"
            onclick={() => onSort?.('album')}
            aria-label="Ordenar por álbum"
          >
            <span>Álbum</span>
            {#if sortKey === 'album'}
              <Icon name={sortDir === 'asc' ? 'arrow-up' : 'arrow-down'} size={12} />
            {/if}
          </button>
          <span
            class="col-resizer"
            class:is-active={resizingCol === 'album'}
            role="separator"
            aria-orientation="vertical"
            aria-label="Redimensionar columna Álbum"
            title="Arrastra para redimensionar · Doble clic para restablecer"
            onpointerdown={(e) => startColResize(e, 'album')}
            ondblclick={(e) => resetColWidth(e, 'album')}
          ></span>
        </div>
      {/if}

      <!-- Año -->
      {#if visCols.year}
        <div class="col-slot col-year" style={colStyle('year')}>
          <button
            type="button"
            class="col-btn col-btn-right"
            onclick={() => onSort?.('year')}
            aria-label="Ordenar por año"
          >
            <span>Año</span>
            {#if sortKey === 'year'}
              <Icon name={sortDir === 'asc' ? 'arrow-up' : 'arrow-down'} size={12} />
            {/if}
          </button>
          <span
            class="col-resizer"
            class:is-active={resizingCol === 'year'}
            role="separator"
            aria-orientation="vertical"
            aria-label="Redimensionar columna Año"
            title="Arrastra para redimensionar · Doble clic para restablecer"
            onpointerdown={(e) => startColResize(e, 'year')}
            ondblclick={(e) => resetColWidth(e, 'year')}
          ></span>
        </div>
      {/if}

      <!-- Reproducciones -->
      {#if visCols.playCount}
        <div class="col-slot col-plays" style={colStyle('playCount')}>
          <button
            type="button"
            class="col-btn col-btn-right"
            onclick={() => onSort?.('playCount')}
            aria-label="Ordenar por reproducciones"
          >
            <span>Repr.</span>
            {#if sortKey === 'playCount'}
              <Icon name={sortDir === 'asc' ? 'arrow-up' : 'arrow-down'} size={12} />
            {/if}
          </button>
          <span
            class="col-resizer"
            class:is-active={resizingCol === 'playCount'}
            role="separator"
            aria-orientation="vertical"
            aria-label="Redimensionar columna Reproducciones"
            title="Arrastra para redimensionar · Doble clic para restablecer"
            onpointerdown={(e) => startColResize(e, 'playCount')}
            ondblclick={(e) => resetColWidth(e, 'playCount')}
          ></span>
        </div>
      {/if}

      <!-- Valoración (v3) -->
      {#if visCols.rating}
        <div class="col-slot col-rating" style={colStyle('rating')}>
          <button
            type="button"
            class="col-btn col-btn-center"
            onclick={() => onSort?.('rating')}
            aria-label="Ordenar por valoración"
          >
            <span>Valor.</span>
            {#if sortKey === 'rating'}
              <Icon name={sortDir === 'asc' ? 'arrow-up' : 'arrow-down'} size={12} />
            {/if}
          </button>
          <span
            class="col-resizer"
            class:is-active={resizingCol === 'rating'}
            role="separator"
            aria-orientation="vertical"
            aria-label="Redimensionar columna Valoración"
            title="Arrastra para redimensionar · Doble clic para restablecer"
            onpointerdown={(e) => startColResize(e, 'rating')}
            ondblclick={(e) => resetColWidth(e, 'rating')}
          ></span>
        </div>
      {/if}

      <!-- Duración -->
      {#if visCols.durationMs}
        <div class="col-slot col-duration" style={colStyle('durationMs')}>
          <button
            type="button"
            class="col-btn col-btn-right"
            onclick={() => onSort?.('durationMs')}
            aria-label="Ordenar por duración"
          >
            <span>Duración</span>
            {#if sortKey === 'durationMs'}
              <Icon name={sortDir === 'asc' ? 'arrow-up' : 'arrow-down'} size={12} />
            {/if}
          </button>
          <span
            class="col-resizer"
            class:is-active={resizingCol === 'durationMs'}
            role="separator"
            aria-orientation="vertical"
            aria-label="Redimensionar columna Duración"
            title="Arrastra para redimensionar · Doble clic para restablecer"
            onpointerdown={(e) => startColResize(e, 'durationMs')}
            ondblclick={(e) => resetColWidth(e, 'durationMs')}
          ></span>
        </div>
      {/if}

      {#if showDateTools}
        <!-- Fecha de modificación -->
        {#if visCols.mtime}
          <div class="col-slot col-date" style={colStyle('mtime')}>
            <button
              type="button"
              class="col-btn col-btn-right"
              onclick={() => onSort?.('mtime')}
              aria-label="Ordenar por fecha de modificación"
            >
              <span>Modificado</span>
              {#if sortKey === 'mtime'}
                <Icon name={sortDir === 'asc' ? 'arrow-up' : 'arrow-down'} size={12} />
              {/if}
            </button>
            <span
              class="col-resizer"
              class:is-active={resizingCol === 'mtime'}
              role="separator"
              aria-orientation="vertical"
              aria-label="Redimensionar columna Modificado"
              title="Arrastra para redimensionar · Doble clic para restablecer"
              onpointerdown={(e) => startColResize(e, 'mtime')}
              ondblclick={(e) => resetColWidth(e, 'mtime')}
            ></span>
          </div>
        {/if}

        <!-- Fecha de creación -->
        {#if visCols.ctime}
          <div class="col-slot col-date" style={colStyle('ctime')}>
            <button
              type="button"
              class="col-btn col-btn-right"
              onclick={() => onSort?.('ctime')}
              aria-label="Ordenar por fecha de creación"
            >
              <span>Creado</span>
              {#if sortKey === 'ctime'}
                <Icon name={sortDir === 'asc' ? 'arrow-up' : 'arrow-down'} size={12} />
              {/if}
            </button>
            <span
              class="col-resizer"
              class:is-active={resizingCol === 'ctime'}
              role="separator"
              aria-orientation="vertical"
              aria-label="Redimensionar columna Creado"
              title="Arrastra para redimensionar · Doble clic para restablecer"
              onpointerdown={(e) => startColResize(e, 'ctime')}
              ondblclick={(e) => resetColWidth(e, 'ctime')}
            ></span>
          </div>
        {/if}
      {/if}

      <!-- Favorito -->
      {#if visCols.favorite}
        <div class="col-fav" aria-label="Favorito">
          <Icon name="heart" size={13} />
        </div>
      {/if}

      <!-- Menú de opciones (⋯) -->
      <div class="col-actions" class:is-playlist={Boolean(playlistId)} aria-label="Acciones"></div>
    </div>

    <!-- Lista virtualizada plana a 60 fps (sin sombras en filas) -->
    <div class="list-wrapper">
      <VirtualList items={tracks} itemHeight={44} overscan={8}>
        {#snippet children({ item, index })}
          {@const isActive = item.id === currentTrackId}
          {@const isUnavailable = isTrackUnavailable(item)}
          <div
            class="track-row"
            class:is-active={isActive}
            class:is-selected={selectedTrackIds.has(item.id)}
            class:is-unavailable={isUnavailable}
            class:is-reorder-target={reorderTargetIndex === index}
            draggable="true"
            ondragstart={(e) => handleDragStart(e, item)}
            ondragend={handleDragEnd}
            ondragover={(e) => (playlistId ? handleRowDragOver(e, index) : undefined)}
            ondrop={(e) => (playlistId ? handleRowDrop(e, index) : undefined)}
            role="button"
            tabindex="0"
            onclick={(e) => handleRowClick(e, item, index)}
            ondblclick={() => handleRowDblClick(item, index)}
            oncontextmenu={(e) => openContextMenu(e, item)}
            onkeydown={(e) => {
              if (e.key === 'Enter') {
                e.preventDefault();
                handleRowDblClick(item, index);
              } else if (e.key === ' ') {
                e.preventDefault();
                handleRowClick(e as unknown as MouseEvent, item, index);
              }
            }}
          >
            <!-- Columna # / PlayButton / StarIndicator -->
            <div class="cell-num">
              {#if isActive}
                <StarIndicator active={isPlaying} size={18} />
              {:else}
                <button
                  type="button"
                  class="row-play-btn"
                  onclick={(e) => {
                    e.stopPropagation();
                    onPlayTrack?.(item, index);
                  }}
                  aria-label="Reproducir pista"
                >
                  <Icon name="play" size={13} />
                </button>
                <span class="mono-num">{(index + 1).toString().padStart(2, '0')}</span>
              {/if}
            </div>

            <!-- Título + Badges (MauCX, No disponible) -->
            <div class="cell-title" style={colStyle('title')}>
              <span class="track-name" class:is-highlight={isActive} title={item.title}
                >{item.title}</span
              >
              {#if item.artist === 'MauCX'}
                <span class="maucx-tag">MauCX</span>
              {/if}
              {#if isUnavailable}
                <span class="unavailable-tag" title="Pista no disponible o sin conexión">
                  <Icon name="alert-triangle" size={11} />
                  <span>Sin conexión</span>
                </span>
              {/if}
            </div>

            <!-- Artista -->
            {#if visCols.artist}
              <div class="cell-artist" style={colStyle('artist')}>
                <span class="artist-name" title={item.artist || undefined}
                  >{item.artist || '—'}</span
                >
              </div>
            {/if}

            <!-- Álbum -->
            {#if visCols.album}
              <div class="cell-album" style={colStyle('album')}>
                <span class="album-name" title={item.album || undefined}>{item.album || '—'}</span>
              </div>
            {/if}

            <!-- Año -->
            {#if visCols.year}
              <div class="cell-year mono-tabular" style={colStyle('year')}>
                {item.year ?? '—'}
              </div>
            {/if}

            <!-- Reproducciones -->
            {#if visCols.playCount}
              <div class="cell-plays mono-tabular" style={colStyle('playCount')}>
                {item.playCount > 0 ? item.playCount.toLocaleString('es-ES') : '—'}
              </div>
            {/if}

            <!-- Valoración (v3): estrellas compactas editables -->
            {#if visCols.rating}
              <div class="cell-rating" style={colStyle('rating')}>
                <StarRating
                  compact
                  value={ratingOf(item)}
                  label="Valoración de {item.title ?? 'la pista'}"
                  onChange={(v) => handleSetRating(item, v)}
                />
              </div>
            {/if}

            <!-- Duración -->
            {#if visCols.durationMs}
              <div class="cell-duration mono-tabular" style={colStyle('durationMs')}>
                {formatDuration(item.durationMs)}
              </div>
            {/if}

            {#if showDateTools}
              {#if visCols.mtime}
                <div
                  class="cell-date mono-tabular"
                  style={colStyle('mtime')}
                  title="Fecha de modificación"
                >
                  {formatFileDate(item.mtime)}
                </div>
              {/if}
              {#if visCols.ctime}
                <div
                  class="cell-date mono-tabular"
                  style={colStyle('ctime')}
                  title="Fecha de creación"
                >
                  {formatFileDate(item.ctime ?? item.mtime)}
                </div>
              {/if}
            {/if}

            <!-- Botón Favorito -->
            {#if visCols.favorite}
              <div class="cell-fav">
                <button
                  type="button"
                  class="fav-btn"
                  class:is-active={item.favorite}
                  onclick={(e) => {
                    e.stopPropagation();
                    onToggleFavorite?.(item.id);
                  }}
                  aria-label={item.favorite ? 'Quitar favorito' : 'Añadir favorito'}
                >
                  <Icon name={item.favorite ? 'heart-fill' : 'heart'} size={14} />
                </button>
              </div>
            {/if}

            <!-- Botón contextual de 3 puntos (⋯) y controles de playlist -->
            <div class="cell-actions" class:is-playlist={Boolean(playlistId)}>
              {#if playlistId}
                <button
                  type="button"
                  class="action-icon-btn"
                  disabled={index === 0}
                  onclick={(e) => handleMoveUp(e, item, index)}
                  aria-label="Subir pista"
                  title="Subir pista"
                >
                  <Icon name="arrow-up" size={12} />
                </button>
                <button
                  type="button"
                  class="action-icon-btn"
                  disabled={index === tracks.length - 1}
                  onclick={(e) => handleMoveDown(e, item, index)}
                  aria-label="Bajar pista"
                  title="Bajar pista"
                >
                  <Icon name="arrow-down" size={12} />
                </button>
                <button
                  type="button"
                  class="action-icon-btn remove-btn"
                  onclick={(e) => handleRemoveFromPlaylist(e, item)}
                  aria-label="Quitar de la playlist"
                  title="Quitar de la playlist"
                >
                  <Icon name="trash" size={12} />
                </button>
              {/if}
              <button
                type="button"
                class="context-trigger-btn"
                onclick={(e) => openContextMenuFromButton(e, item)}
                aria-label="Más opciones"
              >
                <Icon name="dots" size={14} />
              </button>
            </div>
          </div>
        {/snippet}
      </VirtualList>
    </div>
  {/if}

  <!-- Barra flotante neumórfica de acciones en lote -->
  {#if selectedTrackIds.size > 1}
    <div class="batch-action-bar" role="toolbar" aria-label="Acciones en lote">
      <div class="batch-bar-count">
        <span class="batch-count-num mono-tabular">{selectedTrackIds.size}</span>
        <span class="batch-count-label">pistas seleccionadas</span>
      </div>

      <div class="batch-bar-buttons">
        <button
          type="button"
          class="batch-bar-btn"
          onclick={handleBatchPlay}
          aria-label="Reproducir pistas seleccionadas"
          title="Reproducir selección"
        >
          <Icon name="play" size={14} />
          <span>Reproducir</span>
        </button>

        <button
          type="button"
          class="batch-bar-btn"
          onclick={handleBatchAddToQueue}
          aria-label="Añadir selección a la cola"
          title="Añadir a cola"
        >
          <Icon name="queue" size={14} />
          <span>Añadir a cola</span>
        </button>

        <div class="batch-playlist-wrap" bind:this={batchPlaylistAnchor}>
          <button
            type="button"
            class="batch-bar-btn"
            class:is-open={showBatchPlaylistMenu}
            onclick={() => (showBatchPlaylistMenu = !showBatchPlaylistMenu)}
            aria-haspopup="menu"
            aria-expanded={showBatchPlaylistMenu}
            aria-label="Añadir selección a una playlist"
            title="Añadir a playlist"
          >
            <Icon name="music" size={14} />
            <span>{batchPlaylistFeedback ?? 'Añadir a playlist'}</span>
            <Icon name="arrow-down" size={11} />
          </button>

          {#if showBatchPlaylistMenu}
            <div class="batch-playlist-menu" role="menu" aria-label="Elegir playlist">
              {#if manualPlaylists.length === 0}
                <div class="batch-playlist-empty">Sin playlists creadas</div>
              {:else}
                {#each manualPlaylists as pl (pl.id)}
                  <button
                    type="button"
                    class="batch-playlist-option"
                    role="menuitem"
                    onclick={() => void handleBatchAddToPlaylistSelect(pl.id)}
                  >
                    <span class="batch-pl-name">{pl.name}</span>
                    <span class="batch-pl-count mono-tabular">{pl.trackCount}</span>
                  </button>
                {/each}
              {/if}
            </div>
          {/if}
        </div>

        <button
          type="button"
          class="batch-bar-btn"
          onclick={() => (metadataTracks = tracks.filter((t) => selectedTrackIds.has(t.id)))}
          aria-label="Completar metadatos en línea de la selección"
          title="Completar metadatos en línea (Deezer / iTunes)"
        >
          <Icon name="search" size={14} />
          <span>Completar metadatos</span>
        </button>

        <button
          type="button"
          class="batch-bar-btn batch-primary-btn"
          onclick={() => (showBatchModal = true)}
          aria-label="Editar metadatos en lote"
          title="Editar en lote"
        >
          <Icon name="pencil" size={14} />
          <span>Editar en lote ({selectedTrackIds.size})</span>
        </button>

        <button
          type="button"
          class="batch-bar-btn clear-btn"
          onclick={() => (selectedTrackIds = new Set())}
          aria-label="Limpiar selección"
          title="Limpiar selección"
        >
          <Icon name="close" size={14} />
          <span>Limpiar</span>
        </button>
      </div>
    </div>
  {/if}
</div>

<!-- Menú contextual neumórfico -->
<ContextMenu
  visible={contextMenuVisible}
  x={contextMenuX}
  y={contextMenuY}
  track={contextMenuTrack}
  {playlists}
  onPlayNow={handlePlayNow}
  onPlayNext={handlePlayNext}
  onAddToQueueEnd={handleAddToQueueEnd}
  onToggleFavorite={(t) => onToggleFavorite?.(t.id)}
  currentRating={contextMenuTrack ? ratingOf(contextMenuTrack) : null}
  onSetRating={(t, value) => void handleSetRating(t, value)}
  onAddToPlaylist={handleAddToPlaylist}
  onEditTrack={(t) => onEditTrack?.(t.id)}
  onLookupMetadata={(t) => (metadataTracks = [t])}
  onDeleteFile={(t) => {
    deleteError = null;
    deleteConfirmTrack = t;
  }}
  onClose={closeContextMenu}
/>

{#if deleteConfirmTrack}
  <div
    class="delete-confirm-backdrop"
    role="presentation"
    onclick={() => {
      if (!deletingFile) deleteConfirmTrack = null;
    }}
  >
    <div
      class="delete-confirm-modal"
      role="alertdialog"
      aria-modal="true"
      aria-labelledby="delete-confirm-title"
      tabindex="-1"
      onclick={(e) => e.stopPropagation()}
      onkeydown={(e) => {
        if (e.key === 'Escape' && !deletingFile) deleteConfirmTrack = null;
      }}
    >
      <div class="delete-confirm-head">
        <span class="delete-confirm-icon">
          <Icon name="trash" size={18} />
        </span>
        <h3 id="delete-confirm-title">¿Eliminar archivo del PC?</h3>
      </div>
      <p class="delete-confirm-body">
        Se borrará permanentemente del disco y se quitará de tu biblioteca y playlists:
      </p>
      <div class="delete-confirm-target">
        <strong>{deleteConfirmTrack.title || 'Sin título'}</strong>
        <span>{deleteConfirmTrack.artist || 'Artista desconocido'}</span>
      </div>
      {#if deleteError}
        <p class="delete-confirm-error">{deleteError}</p>
      {/if}
      <div class="delete-confirm-actions">
        <NeuButton
          variant="default"
          size="sm"
          disabled={deletingFile}
          onclick={() => (deleteConfirmTrack = null)}
        >
          <span>Cancelar</span>
        </NeuButton>
        <button
          type="button"
          class="delete-danger-btn"
          disabled={deletingFile}
          onclick={() => void confirmDeleteFile()}
        >
          <Icon name="trash" size={14} />
          <span>{deletingFile ? 'Eliminando…' : 'Eliminar del PC'}</span>
        </button>
      </div>
    </div>
  </div>
{/if}

<!-- Modal de Onboarding / Añadir carpeta -->
<OnboardingModal
  open={showOnboardingModal}
  {isScanning}
  {scanProgress}
  canClose
  onAddLocalFolder={async () => {
    await onAddLocalFolder?.();
    showOnboardingModal = false;
  }}
  onAddDriveFolder={async () => {
    await onAddDriveFolder?.();
    showOnboardingModal = false;
  }}
  onClose={() => (showOnboardingModal = false)}
/>

<!-- Modal de edición en lote -->
<BatchEditModal
  open={showBatchModal}
  trackIds={Array.from(selectedTrackIds)}
  onClose={() => (showBatchModal = false)}
  onSaved={() => {
    showBatchModal = false;
    selectedTrackIds = new Set();
    onBatchSaved?.();
  }}
/>

<!-- v5: búsqueda de metadatos en línea (una pista) o autocompletado (selección) -->
<MetadataLookupModal
  open={metadataTracks.length > 0}
  tracks={metadataTracks}
  onClose={() => (metadataTracks = [])}
  onApplied={() => onBatchSaved?.()}
/>

<style>
  .library-view-container {
    display: flex;
    flex-direction: column;
    height: 100%;
    width: 100%;
    background-color: var(--surface);
    box-sizing: border-box;
    overflow: hidden;
    position: relative;
  }

  .offline-alert-banner {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-2) var(--space-5);
    background-color: var(--brand-magenta-subtle);
    color: var(--status-warning);
    font-size: var(--fs-xs);
    font-weight: var(--fw-bold);
    border-bottom: 1px solid var(--divider);
    animation: banner-enter var(--dur-normal) var(--ease-out);
  }

  .alert-icon {
    display: inline-flex;
    align-items: center;
    color: var(--status-warning);
  }

  .library-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: var(--space-4) var(--space-5) var(--space-3);
    border-bottom: 1px solid var(--divider);
  }

  .title-block {
    display: flex;
    align-items: baseline;
    gap: var(--space-3);
  }

  .library-title {
    font-size: var(--fs-xl);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
    margin: 0;
  }

  .track-count-badge {
    font-family: var(--font-mono);
    font-size: var(--fs-xs);
    font-variant-numeric: tabular-nums;
    color: var(--text-muted);
  }

  .header-actions {
    display: flex;
    align-items: center;
    gap: var(--space-3);
  }

  /* Cabecera de columnas */
  .columns-header {
    display: flex;
    align-items: center;
    height: 38px;
    padding: 0 var(--space-5);
    border-bottom: 1px solid var(--divider);
    color: var(--text-muted);
    font-size: var(--fs-xs);
    font-weight: var(--fw-bold);
    text-transform: uppercase;
    letter-spacing: 0.05em;
    user-select: none;
    box-sizing: border-box;
    overflow: hidden;
  }

  .columns-header.is-resizing {
    cursor: col-resize;
  }

  .col-slot {
    position: relative;
    display: flex;
    align-items: center;
    height: 100%;
    min-width: 0;
    box-sizing: border-box;
  }

  .col-btn {
    border: none;
    outline: none;
    background: transparent;
    color: inherit;
    font-family: inherit;
    font-size: inherit;
    font-weight: inherit;
    text-transform: inherit;
    letter-spacing: inherit;
    cursor: pointer;
    display: flex;
    align-items: center;
    gap: var(--space-1);
    padding: 0 var(--space-2) 0 0;
    width: 100%;
    min-width: 0;
    overflow: hidden;
    text-align: left;
    transition: color var(--dur-fast) var(--ease-out);
  }

  .col-btn span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .col-btn-right {
    justify-content: flex-end;
    text-align: right;
  }

  .col-btn-center {
    justify-content: center;
    text-align: center;
  }

  .col-btn:hover {
    color: var(--text-primary);
  }

  .col-resizer {
    position: absolute;
    top: 6px;
    bottom: 6px;
    right: 0;
    width: 8px;
    cursor: col-resize;
    touch-action: none;
    z-index: 2;
  }

  .col-resizer::after {
    content: '';
    position: absolute;
    top: 0;
    bottom: 0;
    right: 3px;
    width: 2px;
    border-radius: 1px;
    background-color: transparent;
    transition: background-color var(--dur-fast) var(--ease-out);
  }

  .col-slot:hover .col-resizer::after {
    background-color: var(--divider);
  }

  .col-resizer:hover::after,
  .col-resizer.is-active::after {
    background-color: var(--brand-magenta-soft);
  }

  .col-num {
    width: 44px;
    text-align: center;
    flex-shrink: 0;
  }

  .col-title {
    flex: 2.2;
    min-width: 170px;
  }

  .col-artist {
    flex: 1.4;
    min-width: 120px;
  }

  .col-album {
    flex: 1.4;
    min-width: 120px;
  }

  .col-year {
    width: 58px;
    text-align: right;
    justify-content: flex-end;
    flex-shrink: 0;
  }

  .col-plays {
    width: 60px;
    text-align: right;
    justify-content: flex-end;
    flex-shrink: 0;
  }

  .col-rating {
    width: 84px;
    justify-content: center;
    flex-shrink: 0;
  }

  .col-duration {
    width: 74px;
    justify-content: flex-end;
    padding-right: var(--space-2);
    flex-shrink: 0;
  }

  .col-date {
    width: 98px;
    justify-content: flex-end;
    text-align: right;
    flex-shrink: 0;
  }

  .col-fav {
    width: 32px;
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .col-actions {
    width: 32px;
    flex-shrink: 0;
  }

  .col-actions.is-playlist {
    width: 108px;
  }

  /* Contenedor de la lista */
  .list-wrapper {
    flex: 1;
    min-height: 0;
    width: 100%;
    position: relative;
  }

  /* Fila de pista plana: PROHIBIDO BOX-SHADOW en filas según §AGENTS.md */
  .track-row {
    display: flex;
    align-items: center;
    height: 44px;
    padding: 0 var(--space-5);
    background-color: transparent;
    box-shadow: var(--neu-flat);
    cursor: pointer;
    user-select: none;
    box-sizing: border-box;
    transition: background-color var(--dur-fast) var(--ease-out);
    outline: none;
  }

  .track-row:hover {
    background-color: var(--surface-row-hover);
  }

  .track-row.is-active {
    background-color: var(--surface-row-active);
  }

  .track-row.is-selected {
    background-color: var(--surface-row-active);
    outline: 1px solid var(--brand-magenta);
    outline-offset: -1px;
  }

  .track-row.is-unavailable {
    opacity: 0.55;
  }

  .track-row:focus-visible {
    box-shadow: var(--glow-active);
  }

  /* Celdas individuales */
  .cell-num {
    width: 44px;
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    position: relative;
  }

  .mono-num {
    font-family: var(--font-mono);
    font-size: var(--fs-xs);
    font-variant-numeric: tabular-nums;
    color: var(--text-muted);
  }

  .row-play-btn {
    display: none;
    align-items: center;
    justify-content: center;
    background: transparent;
    border: none;
    outline: none;
    color: var(--brand-magenta-soft);
    cursor: pointer;
    padding: 0;
    transition: transform var(--dur-fast) var(--ease-out);
  }

  .row-play-btn:hover {
    transform: scale(1.2);
  }

  .track-row:hover .row-play-btn {
    display: flex;
  }

  .track-row:hover .mono-num {
    display: none;
  }

  .cell-title {
    flex: 2.2;
    min-width: 170px;
    display: flex;
    align-items: center;
    gap: var(--space-2);
    overflow: hidden;
  }

  .track-name {
    font-size: var(--fs-sm);
    font-weight: var(--fw-medium);
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .track-name.is-highlight {
    color: var(--brand-magenta-soft);
    font-weight: var(--fw-bold);
  }

  .maucx-tag {
    font-size: 10px;
    font-weight: var(--fw-bold);
    color: var(--brand-magenta-soft);
    background-color: var(--brand-magenta-subtle);
    padding: 1px 5px;
    border-radius: var(--radius-sm);
    flex-shrink: 0;
  }

  .unavailable-tag {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    font-size: 10px;
    font-weight: var(--fw-bold);
    color: var(--status-warning);
    background-color: var(--divider);
    padding: 1px 5px;
    border-radius: var(--radius-sm);
    flex-shrink: 0;
  }

  .cell-artist {
    flex: 1.4;
    min-width: 120px;
    overflow: hidden;
  }

  .artist-name {
    font-size: var(--fs-sm);
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .cell-album {
    flex: 1.4;
    min-width: 120px;
    overflow: hidden;
  }

  .album-name {
    font-size: var(--fs-xs);
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .cell-date {
    width: 98px;
    text-align: right;
    flex-shrink: 0;
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }

  .cell-year {
    width: 58px;
    text-align: right;
    flex-shrink: 0;
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }

  .cell-plays {
    width: 60px;
    text-align: right;
    flex-shrink: 0;
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }

  .cell-rating {
    width: 84px;
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  /* Barra de filtros v3 */
  .v3-filter-bar {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: var(--space-4);
    padding: var(--space-2) var(--space-5);
    border-bottom: 1px solid var(--divider);
    background-color: var(--surface);
  }

  .filter-item {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
  }

  .filter-label {
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
    color: var(--text-secondary);
  }

  .filter-value {
    font-size: var(--fs-xs);
    color: var(--text-accent);
  }

  .filter-clear-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 20px;
    height: 20px;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    border-radius: var(--radius-round);
    cursor: pointer;
  }

  .filter-clear-btn:hover {
    color: var(--text-primary);
  }

  .filter-clear-btn:focus-visible,
  .filter-toggle-btn:focus-visible {
    outline: none;
    box-shadow: var(--glow-active);
  }

  .filter-toggle-btn {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
    padding: var(--space-1) var(--space-3);
    border: var(--control-border);
    border-radius: var(--radius-control);
    background-color: var(--surface);
    box-shadow: var(--neu-raised-sm);
    color: var(--text-secondary);
    font-family: var(--font-sans);
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
    cursor: pointer;
    transition:
      background-color var(--dur-fast) var(--ease-out),
      color var(--dur-fast) var(--ease-out);
  }

  .filter-toggle-btn.is-active {
    box-shadow: var(--neu-inset);
    color: var(--text-accent);
    font-weight: var(--fw-bold);
  }

  .fuzzy-indicator {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
    padding: var(--space-1) var(--space-3);
    border-radius: var(--radius-control);
    background-color: var(--brand-magenta-subtle);
    color: var(--text-accent);
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
  }

  :global([data-style='retro-jp']) .filter-toggle-btn {
    box-shadow: none;
    border-color: var(--text-secondary);
    font-family: var(--font-mono);
  }

  :global([data-style='retro-jp']) .filter-toggle-btn.is-active {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
  }

  :global([data-style='retro-jp']) .fuzzy-indicator {
    border: 1.5px solid var(--brand-magenta);
    font-family: var(--font-mono);
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }

  :global([data-style='bw']) .v3-filter-bar {
    background-color: var(--surface-elevated);
  }

  :global([data-style='bw']) .filter-toggle-btn {
    box-shadow: none;
    border: 1px solid var(--divider);
    font-family: var(--font-mono);
    text-transform: uppercase;
    letter-spacing: 0.06em;
    transition: none;
  }

  :global([data-style='bw']) .filter-toggle-btn.is-active {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
  }

  :global([data-style='bw']) .fuzzy-indicator {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border-radius: var(--radius-sm);
    font-family: var(--font-mono);
    text-transform: uppercase;
    letter-spacing: 0.06em;
  }

  :global([data-style='bw']) .col-rating {
    font-family: var(--font-mono);
  }

  .cell-duration {
    width: 74px;
    text-align: right;
    padding-right: var(--space-2);
    flex-shrink: 0;
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }

  .mono-tabular {
    font-family: var(--font-mono);
    font-variant-numeric: tabular-nums;
  }

  .cell-fav {
    width: 32px;
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .fav-btn {
    border: none;
    outline: none;
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
    padding: var(--space-1);
    border-radius: var(--radius-round);
    display: flex;
    align-items: center;
    justify-content: center;
    opacity: 0.6;
    transition:
      color var(--dur-fast) var(--ease-out),
      opacity var(--dur-fast) var(--ease-out),
      transform var(--dur-fast) var(--ease-out);
  }

  .track-row:hover .fav-btn,
  .fav-btn.is-active {
    opacity: 1;
  }

  .fav-btn:hover {
    color: var(--brand-magenta);
    transform: scale(1.15);
  }

  .fav-btn.is-active {
    color: var(--brand-magenta);
  }

  .fav-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  .cell-actions {
    width: 32px;
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    gap: 2px;
  }

  .cell-actions.is-playlist {
    width: 108px;
    justify-content: flex-end;
  }

  .action-icon-btn {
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
    transition: color var(--dur-fast) var(--ease-out);
  }

  .action-icon-btn:disabled {
    opacity: 0.25;
    cursor: not-allowed;
  }

  .action-icon-btn:not(:disabled):hover {
    color: var(--brand-magenta-soft);
  }

  .action-icon-btn.remove-btn:hover {
    color: var(--status-danger);
  }

  .action-icon-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  .track-row.is-reorder-target {
    background-color: var(--surface-row-active);
    outline: 1px dashed var(--brand-magenta-soft);
  }

  .context-trigger-btn {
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
    opacity: 0;
    transition:
      color var(--dur-fast) var(--ease-out),
      opacity var(--dur-fast) var(--ease-out);
  }

  .track-row:hover .context-trigger-btn {
    opacity: 1;
  }

  .context-trigger-btn:hover {
    color: var(--text-primary);
  }

  .context-trigger-btn:focus-visible {
    opacity: 1;
    box-shadow: var(--glow-active);
  }

  /* Onboarding de 1 paso integrado */
  .onboarding-full-frame {
    flex: 1;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: var(--space-6);
  }

  .onboarding-integrated-card {
    max-width: 580px;
    width: 100%;
    text-align: center;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-4);
    padding: var(--space-6);
    border-radius: var(--radius-panel);
    background-color: var(--surface);
    box-shadow: var(--neu-raised);
    box-sizing: border-box;
  }

  .empty-icon-ring {
    width: 76px;
    height: 76px;
    border-radius: var(--radius-round);
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--brand-magenta);
  }

  .empty-title {
    font-size: var(--fs-lg);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
    margin: 0;
  }

  .empty-desc {
    font-size: var(--fs-xs);
    color: var(--text-secondary);
    line-height: 1.6;
    margin: 0;
  }

  .onboarding-action-cards {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: var(--space-4);
    width: 100%;
    margin-top: var(--space-2);
  }

  @media (max-width: 540px) {
    .onboarding-action-cards {
      grid-template-columns: 1fr;
    }
  }

  .action-card {
    display: flex;
    flex-direction: column;
    justify-content: space-between;
    gap: var(--space-3);
    padding: var(--space-4);
    border-radius: var(--radius-control);
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
    text-align: left;
    box-sizing: border-box;
  }

  .card-top {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  .card-icon {
    color: var(--brand-magenta);
  }

  .card-icon.drive-accent {
    color: var(--brand-magenta-soft);
  }

  .card-heading {
    font-size: var(--fs-sm);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
  }

  .card-info {
    font-size: 11px;
    color: var(--text-secondary);
    line-height: 1.5;
    margin: 0;
    flex: 1;
  }

  /* Estado vacío general */
  .empty-state-shell {
    flex: 1;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: var(--space-6);
  }

  .empty-state-card {
    max-width: 440px;
    text-align: center;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-4);
    padding: var(--space-6);
    border-radius: var(--radius-panel);
    background-color: var(--surface);
    box-shadow: var(--neu-raised);
  }

  .empty-actions {
    display: flex;
    gap: var(--space-3);
    margin-top: var(--space-2);
  }

  :global([data-contrast='high']) .columns-header {
    border-bottom: 1px solid var(--border-contrast);
  }

  :global([data-contrast='high']) .library-header {
    border-bottom: 1px solid var(--border-contrast);
  }

  :global([data-contrast='high']) .onboarding-integrated-card,
  :global([data-contrast='high']) .empty-state-card {
    border: 1px solid var(--border-contrast);
  }

  :global([data-contrast='high']) .action-card {
    border: 1px solid var(--border-contrast);
  }

  /* Barra flotante de acciones en lote */
  .batch-action-bar {
    position: absolute;
    bottom: var(--space-4);
    left: 50%;
    transform: translateX(-50%);
    width: max-content;
    max-width: calc(100% - var(--space-6));
    background-color: var(--surface);
    box-shadow: var(--neu-raised);
    border-radius: var(--radius-panel);
    padding: var(--space-2) var(--space-4);
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: center;
    gap: var(--space-3);
    z-index: 50;
    box-sizing: border-box;
  }

  .batch-bar-count {
    display: flex;
    align-items: baseline;
    gap: var(--space-2);
  }

  .batch-count-num {
    font-size: var(--fs-md);
    font-weight: var(--fw-bold);
    color: var(--brand-magenta);
    font-family: var(--font-mono);
  }

  .batch-count-label {
    font-size: var(--fs-xs);
    color: var(--text-secondary);
    white-space: nowrap;
  }

  .batch-bar-buttons {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: center;
    gap: var(--space-2);
  }

  .batch-bar-btn {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
    height: 32px;
    padding: 0 var(--space-3);
    border-radius: var(--radius-control);
    border: none;
    background-color: var(--surface);
    box-shadow: var(--neu-raised-sm);
    color: var(--text-primary);
    font-family: var(--font-sans);
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
    cursor: pointer;
    white-space: nowrap;
    transition:
      transform var(--dur-fast) var(--ease-out),
      background-color var(--dur-fast) var(--ease-out),
      color var(--dur-fast) var(--ease-out);
  }

  .batch-bar-btn:hover {
    background-color: var(--surface-row-hover);
    transform: translateY(-1px);
  }

  .batch-bar-btn:active {
    box-shadow: var(--neu-inset);
    transform: translateY(0);
  }

  .batch-bar-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  .batch-bar-btn.batch-primary-btn {
    background-color: var(--brand-magenta);
    color: var(--text-primary);
  }

  .batch-bar-btn.batch-primary-btn:hover {
    background-color: var(--brand-magenta-soft);
  }

  .batch-bar-btn.clear-btn {
    color: var(--text-muted);
  }

  .batch-bar-btn.clear-btn:hover {
    color: var(--status-danger);
  }

  .batch-playlist-wrap {
    position: relative;
    display: inline-flex;
  }

  .batch-bar-btn.is-open {
    color: var(--brand-magenta);
    box-shadow: var(--neu-inset);
  }

  .batch-playlist-menu {
    position: absolute;
    bottom: calc(100% + var(--space-2));
    left: 50%;
    transform: translateX(-50%);
    min-width: 210px;
    max-width: 280px;
    max-height: 240px;
    overflow-y: auto;
    padding: var(--space-1);
    background-color: var(--surface);
    box-shadow: var(--neu-raised);
    border-radius: var(--radius-control);
    border: 1px solid var(--divider);
    display: flex;
    flex-direction: column;
    gap: 2px;
    z-index: 60;
    box-sizing: border-box;
  }

  .batch-playlist-empty {
    padding: var(--space-2) var(--space-3);
    font-size: var(--fs-xs);
    color: var(--text-muted);
    text-align: center;
    white-space: nowrap;
  }

  .batch-playlist-option {
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    padding: var(--space-2) var(--space-3);
    border: none;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-primary);
    font-family: var(--font-sans);
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
    text-align: left;
    cursor: pointer;
    box-sizing: border-box;
  }

  .batch-playlist-option:hover,
  .batch-playlist-option:focus-visible {
    background-color: var(--surface-row-hover);
    color: var(--brand-magenta);
    outline: none;
  }

  .batch-pl-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .batch-pl-count {
    font-size: 11px;
    color: var(--text-muted);
    flex-shrink: 0;
  }

  :global([data-contrast='high']) .batch-action-bar,
  :global([data-contrast='high']) .batch-playlist-menu {
    border: 1px solid var(--border-contrast);
  }

  /* Retro JP: cabecera de telemetría, filas SIEMPRE planas (--neu-flat) y barra de lote en cápsula */
  :global([data-style='retro-jp']) .offline-alert-banner {
    background-color: var(--surface-elevated);
    border-bottom: 1.5px solid var(--status-warning);
    font-family: var(--font-mono);
    text-transform: uppercase;
    letter-spacing: 0.05em;
  }

  :global([data-style='retro-jp']) .library-header {
    background-color: var(--surface-elevated);
    border-bottom: 1.5px solid var(--divider);
  }

  :global([data-style='retro-jp']) .library-title {
    font-size: var(--fs-lg);
    text-transform: uppercase;
    letter-spacing: 0.05em;
  }

  :global([data-style='retro-jp']) .track-count-badge {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    padding: 2px 10px;
    border-radius: 999px;
    font-weight: var(--fw-bold);
    letter-spacing: 0.04em;
  }

  :global([data-style='retro-jp']) .columns-header {
    background-color: var(--surface-elevated);
    border-bottom: 1.5px solid var(--divider);
    font-family: var(--font-mono);
    font-size: 11px;
    letter-spacing: 0.09em;
    color: var(--text-secondary);
  }

  :global([data-style='retro-jp']) .col-btn:hover {
    color: var(--brand-magenta);
  }

  :global([data-style='retro-jp']) .col-btn:focus-visible {
    box-shadow: var(--glow-active);
    border-radius: var(--radius-sm);
  }

  :global([data-style='retro-jp']) .track-row {
    box-shadow: var(--neu-flat);
    border-bottom: 1px solid var(--divider);
    border-left: 3px solid transparent;
  }

  :global([data-style='retro-jp']) .track-row:hover {
    background-color: var(--surface-row-hover);
    box-shadow: var(--neu-flat);
  }

  :global([data-style='retro-jp']) .track-row.is-active {
    background-color: var(--surface-row-active);
    border-left-color: var(--brand-magenta);
    box-shadow: var(--neu-flat);
  }

  :global([data-style='retro-jp']) .track-row.is-selected {
    background-color: var(--surface-row-active);
    outline: 1.5px solid var(--brand-magenta);
    outline-offset: -1.5px;
  }

  :global([data-style='retro-jp']) .track-row:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='retro-jp']) .row-play-btn {
    color: var(--brand-magenta);
  }

  :global([data-style='retro-jp']) .row-play-btn:focus-visible {
    box-shadow: var(--glow-active);
    border-radius: var(--radius-sm);
  }

  :global([data-style='retro-jp']) .track-name.is-highlight {
    color: var(--text-accent);
  }

  :global([data-style='retro-jp']) .maucx-tag {
    border-radius: 999px;
    border: 1px solid var(--brand-magenta);
    font-family: var(--font-mono);
    text-transform: uppercase;
    letter-spacing: 0.06em;
    padding: 1px 7px;
    color: var(--text-accent);
  }

  :global([data-style='retro-jp']) .unavailable-tag {
    border-radius: 999px;
    border: 1px solid var(--status-warning);
    background-color: var(--surface-elevated);
    font-family: var(--font-mono);
    text-transform: uppercase;
    padding: 1px 7px;
  }

  :global([data-style='retro-jp']) .onboarding-integrated-card,
  :global([data-style='retro-jp']) .empty-state-card {
    background-color: var(--surface-elevated);
    border: var(--border-retro);
    box-shadow: 3px 3px 0 0 var(--shadow-hard);
  }

  :global([data-style='retro-jp']) .empty-icon-ring {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    box-shadow: none;
    border: 1.5px solid var(--divider);
  }

  :global([data-style='retro-jp']) .action-card {
    background-color: var(--surface);
    border: var(--border-retro);
    border-radius: var(--radius-panel);
    box-shadow: none;
  }

  :global([data-style='retro-jp']) .batch-action-bar {
    background-color: var(--surface-elevated);
    border: var(--border-retro);
    box-shadow: 3px 3px 0 0 var(--shadow-hard);
    border-radius: 999px;
    padding: var(--space-2) var(--space-4);
  }

  :global([data-style='retro-jp']) .batch-count-num {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    padding: 2px 9px;
    border-radius: 999px;
    font-size: var(--fs-xs);
  }

  :global([data-style='retro-jp']) .batch-bar-btn {
    border: var(--control-border);
    border-radius: 999px;
    background-color: var(--surface);
    box-shadow: none;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    transition:
      transform var(--dur-press) var(--ease-out),
      background-color var(--dur-fast) var(--ease-out),
      border-color var(--dur-fast) var(--ease-out),
      color var(--dur-fast) var(--ease-out);
  }

  :global([data-style='retro-jp']) .batch-bar-btn:hover {
    background-color: var(--surface-row-hover);
    border-color: var(--brand-magenta);
    transform: translateY(-1px);
  }

  :global([data-style='retro-jp']) .batch-bar-btn:active,
  :global([data-style='retro-jp']) .batch-bar-btn.is-open {
    box-shadow: none;
    border-color: var(--brand-magenta);
    background-color: var(--surface-row-active);
    color: var(--text-primary);
  }

  :global([data-style='retro-jp']) .batch-bar-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='retro-jp']) .batch-bar-btn.batch-primary-btn {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border-color: var(--surface-contrast);
  }

  :global([data-style='retro-jp']) .batch-bar-btn.batch-primary-btn:hover {
    background-color: var(--brand-magenta);
    color: var(--surface);
    border-color: var(--brand-magenta);
  }

  :global([data-style='retro-jp']) .batch-playlist-menu {
    background-color: var(--surface-elevated);
    border: var(--border-retro);
    box-shadow: 3px 3px 0 0 var(--shadow-hard);
    border-radius: var(--radius-panel);
  }

  :global([data-style='retro-jp']) .batch-playlist-option:hover,
  :global([data-style='retro-jp']) .batch-playlist-option:focus-visible {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
  }

  :global([data-style='retro-jp']) .batch-playlist-option:hover .batch-pl-count,
  :global([data-style='retro-jp']) .batch-playlist-option:focus-visible .batch-pl-count {
    color: var(--text-on-contrast);
  }

  /* B&W: filas SIEMPRE planas (--neu-flat), rejilla 1px, cabeceras editoriales e inversión binaria */
  :global([data-style='bw']) .offline-alert-banner {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border-bottom: 1px solid var(--divider);
    font-family: var(--font-mono);
    text-transform: uppercase;
    letter-spacing: 0.08em;
  }

  :global([data-style='bw']) .alert-icon {
    color: var(--text-on-contrast);
  }

  :global([data-style='bw']) .library-header {
    background-color: var(--surface);
    border-bottom: 1px solid var(--divider);
  }

  :global([data-style='bw']) .library-title {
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

  :global([data-style='bw'][data-contrast='high']) .library-title {
    -webkit-text-stroke: 0px transparent;
    -webkit-text-fill-color: var(--text-primary);
    color: var(--text-primary);
  }

  :global([data-style='bw']) .track-count-badge {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    padding: 2px 8px;
    border-radius: var(--radius-sm);
    font-family: var(--font-mono);
    font-weight: var(--fw-bold);
    text-transform: uppercase;
    letter-spacing: 0.06em;
  }

  :global([data-style='bw']) .columns-header {
    background-color: var(--surface-elevated);
    border-bottom: 1px solid var(--divider);
    font-family: var(--font-sans);
    font-size: 11px;
    font-weight: var(--fw-bold);
    text-transform: uppercase;
    letter-spacing: 0.08em;
    color: var(--text-secondary);
  }

  :global([data-style='bw']) .col-num,
  :global([data-style='bw']) .col-year,
  :global([data-style='bw']) .col-plays,
  :global([data-style='bw']) .col-duration,
  :global([data-style='bw']) .col-date {
    font-family: var(--font-mono);
    font-variant-numeric: tabular-nums;
  }

  :global([data-style='bw']) .col-btn {
    transition: none;
  }

  :global([data-style='bw']) .col-btn:hover {
    color: var(--text-primary);
    text-decoration: underline;
    text-underline-offset: 3px;
  }

  :global([data-style='bw']) .col-btn:focus-visible {
    box-shadow: var(--glow-active);
    border-radius: var(--radius-sm);
  }

  :global([data-style='bw']) .track-row {
    box-shadow: var(--neu-flat);
    border-bottom: 1px solid var(--divider);
    border-left: 3px solid transparent;
    transition: none;
  }

  :global([data-style='bw']) .track-row:hover {
    background-color: var(--surface-row-hover);
    box-shadow: var(--neu-flat);
  }

  :global([data-style='bw']) .track-row.is-active {
    background-color: var(--surface-row-active);
    border-left-color: var(--surface-contrast);
    box-shadow: var(--neu-flat);
  }

  :global([data-style='bw']) .track-row.is-selected {
    background-color: var(--surface-row-active);
    outline: 1px solid var(--border-contrast);
    outline-offset: -1px;
    box-shadow: var(--neu-flat);
  }

  :global([data-style='bw']) .track-row.is-reorder-target {
    background-color: var(--surface-row-active);
    outline: 1px dashed var(--border-contrast);
    box-shadow: var(--neu-flat);
  }

  :global([data-style='bw']) .track-row:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='bw']) .row-play-btn {
    color: var(--text-primary);
    padding: 3px;
    border-radius: var(--radius-sm);
    transition: none;
  }

  :global([data-style='bw']) .row-play-btn:hover {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    transform: none;
  }

  :global([data-style='bw']) .row-play-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='bw']) .track-name.is-highlight {
    color: var(--text-primary);
    font-weight: var(--fw-bold);
  }

  :global([data-style='bw']) .maucx-tag {
    border-radius: var(--radius-sm);
    border: 1px solid var(--surface-contrast);
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    font-family: var(--font-mono);
    text-transform: uppercase;
    letter-spacing: 0.06em;
    padding: 1px 6px;
  }

  :global([data-style='bw']) .unavailable-tag {
    border-radius: var(--radius-sm);
    border: 1px dashed var(--text-secondary);
    background-color: transparent;
    color: var(--text-secondary);
    font-family: var(--font-mono);
    text-transform: uppercase;
    padding: 1px 6px;
  }

  :global([data-style='bw']) .fav-btn {
    border-radius: var(--radius-sm);
    transition: none;
  }

  :global([data-style='bw']) .fav-btn:hover,
  :global([data-style='bw']) .fav-btn.is-active {
    color: var(--text-primary);
    transform: none;
  }

  :global([data-style='bw']) .fav-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='bw']) .action-icon-btn,
  :global([data-style='bw']) .context-trigger-btn {
    border-radius: var(--radius-sm);
    transition: none;
  }

  :global([data-style='bw']) .action-icon-btn:not(:disabled):hover,
  :global([data-style='bw']) .action-icon-btn.remove-btn:hover,
  :global([data-style='bw']) .context-trigger-btn:hover {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
  }

  :global([data-style='bw']) .action-icon-btn:focus-visible,
  :global([data-style='bw']) .context-trigger-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='bw']) .onboarding-integrated-card,
  :global([data-style='bw']) .empty-state-card {
    background-color: var(--surface-elevated);
    border: 1px solid var(--divider);
    border-radius: var(--radius-panel);
    box-shadow: none;
  }

  :global([data-style='bw']) .empty-icon-ring {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    box-shadow: none;
    border: 1px solid var(--surface-contrast);
    border-radius: var(--radius-sm);
  }

  :global([data-style='bw']) .action-card {
    background-color: var(--surface);
    border: 1px solid var(--divider);
    border-radius: var(--radius-panel);
    box-shadow: none;
  }

  :global([data-style='bw']) .card-icon,
  :global([data-style='bw']) .card-icon.drive-accent {
    color: var(--text-primary);
  }

  :global([data-style='bw']) .batch-action-bar {
    background-color: var(--surface-elevated);
    border: 1px solid var(--border-contrast);
    border-radius: var(--radius-panel);
    box-shadow: none;
    padding: var(--space-2) var(--space-4);
  }

  :global([data-style='bw']) .batch-count-num {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    padding: 2px 8px;
    border-radius: var(--radius-sm);
    font-size: var(--fs-xs);
  }

  :global([data-style='bw']) .batch-bar-btn {
    border: 1px solid var(--divider);
    border-radius: var(--radius-control);
    background-color: var(--surface);
    box-shadow: none;
    color: var(--text-primary);
    font-family: var(--font-mono);
    font-weight: var(--fw-bold);
    text-transform: uppercase;
    letter-spacing: 0.06em;
    transition: none;
  }

  :global([data-style='bw']) .batch-bar-btn:hover,
  :global([data-style='bw']) .batch-bar-btn.clear-btn:hover {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border-color: var(--surface-contrast);
    transform: none;
  }

  :global([data-style='bw']) .batch-bar-btn:active,
  :global([data-style='bw']) .batch-bar-btn.is-open {
    box-shadow: none;
    transform: none;
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border-color: var(--surface-contrast);
  }

  :global([data-style='bw']) .batch-bar-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='bw']) .batch-bar-btn.batch-primary-btn {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border-color: var(--surface-contrast);
  }

  :global([data-style='bw']) .batch-bar-btn.batch-primary-btn:hover {
    background-color: var(--surface);
    color: var(--text-primary);
    border-color: var(--border-contrast);
  }

  :global([data-style='bw']) .batch-playlist-menu {
    background-color: var(--surface-elevated);
    border: 1px solid var(--border-contrast);
    box-shadow: none;
    border-radius: var(--radius-panel);
  }

  :global([data-style='bw']) .batch-playlist-option {
    font-family: var(--font-mono);
    border-radius: var(--radius-sm);
  }

  :global([data-style='bw']) .batch-playlist-option:hover,
  :global([data-style='bw']) .batch-playlist-option:focus-visible {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
  }

  :global([data-style='bw']) .batch-playlist-option:hover .batch-pl-count,
  :global([data-style='bw']) .batch-playlist-option:focus-visible .batch-pl-count {
    color: var(--text-on-contrast);
  }

  .delete-confirm-backdrop {
    position: fixed;
    inset: 0;
    z-index: var(--z-modal);
    background-color: var(--surface-overlay);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: var(--space-4);
  }

  .delete-confirm-modal {
    width: 100%;
    max-width: 420px;
    background-color: var(--surface);
    border-radius: var(--radius-panel);
    box-shadow: var(--neu-raised);
    border: var(--border-retro);
    padding: var(--space-5);
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .delete-confirm-head {
    display: flex;
    align-items: center;
    gap: var(--space-3);
  }

  .delete-confirm-head h3 {
    margin: 0;
    font-size: var(--fs-md);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
  }

  .delete-confirm-icon {
    width: 34px;
    height: 34px;
    border-radius: var(--radius-round);
    background-color: color-mix(in srgb, var(--status-danger) 16%, transparent);
    color: var(--status-danger);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .delete-confirm-body {
    margin: 0;
    font-size: var(--fs-sm);
    color: var(--text-secondary);
    line-height: 1.45;
  }

  .delete-confirm-target {
    padding: var(--space-3);
    border-radius: var(--radius-control);
    background-color: var(--surface-elevated);
    box-shadow: var(--neu-inset);
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .delete-confirm-target strong {
    font-size: var(--fs-sm);
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .delete-confirm-target span {
    font-size: var(--fs-xs);
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .delete-confirm-error {
    margin: 0;
    font-size: var(--fs-xs);
    color: var(--status-danger);
  }

  .delete-confirm-actions {
    display: flex;
    justify-content: flex-end;
    align-items: center;
    gap: var(--space-2);
    margin-top: var(--space-1);
  }

  .delete-danger-btn {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-2) var(--space-4);
    border-radius: var(--radius-control);
    border: 1px solid var(--status-danger);
    background-color: color-mix(in srgb, var(--status-danger) 18%, var(--surface));
    color: var(--status-danger);
    font-family: var(--font-sans);
    font-size: var(--fs-xs);
    font-weight: var(--fw-bold);
    cursor: pointer;
    transition: background-color var(--dur-fast) var(--ease-out);
  }

  .delete-danger-btn:hover:not(:disabled) {
    background-color: color-mix(in srgb, var(--status-danger) 28%, var(--surface));
  }

  .delete-danger-btn:disabled {
    opacity: 0.55;
    cursor: not-allowed;
  }
</style>
