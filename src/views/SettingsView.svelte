<script lang="ts">
  import {
    DEFAULT_CATALOG_URL,
    type LibraryScanEvent,
    type Root,
    type Settings,
    type UiStyle,
    type UpdateInfo,
    type UpdateProgressEvent,
    type VisualizerMode,
  } from '../lib/ipc/types';
  import { appCheckUpdate, appInstallUpdate, pickFolderDialog } from '../lib/ipc';
  import { libraryStore, playerStore, settingsStore } from '../lib/stores';
  import NeuPanel from '../lib/components/NeuPanel.svelte';
  import NeuButton from '../lib/components/NeuButton.svelte';
  import NeuInput from '../lib/components/NeuInput.svelte';
  import NeuToggle from '../lib/components/NeuToggle.svelte';
  import NeuSlider from '../lib/components/NeuSlider.svelte';
  import {
    getPreferredLyricsProvider,
    LYRICS_PROVIDERS,
    setPreferredLyricsProvider,
    type LyricsProviderId,
  } from '../lib/lyrics-provider';
  import ThemeSwitch from '../lib/components/ThemeSwitch.svelte';
  import Icon, { type IconName } from '../lib/components/Icon.svelte';
  import StarIndicator from '../lib/components/StarIndicator.svelte';
  import ScanProgressBanner from '../lib/components/ScanProgressBanner.svelte';
  import LibrarySettings from '../lib/components/settings/LibrarySettings.svelte';
  import AudioSettings from '../lib/components/settings/AudioSettings.svelte';
  import VisualSettings from '../lib/components/settings/VisualSettings.svelte';
  import IntegrationSettings from '../lib/components/settings/IntegrationSettings.svelte';
  import DownloadSettings from '../lib/components/settings/DownloadSettings.svelte';
  import logoUrl from '../../assets/brand/logo-mark.png';
  import pkg from '../../package.json';

  interface Props {
    settings: Settings;
    roots: Root[];
    isScanning?: boolean;
    scanProgress?: LibraryScanEvent | null;
    updateInfo?: UpdateInfo | null;
    updateProgress?: UpdateProgressEvent | null;
    isUpdating?: boolean;
    onUpdateSettings?: (patch: Partial<Settings>) => void;
    onAddLocalRoot?: () => Promise<void>;
    onAddDriveRoot?: () => Promise<void>;
    onRemoveRoot?: (id: number) => Promise<void>;
    onRescanRoot?: (id?: number) => Promise<void>;
    onUpdateFound?: (info: UpdateInfo) => void;
    onInstallUpdate?: () => Promise<void>;
    onClose?: () => void;
  }

  let {
    settings,
    roots = [],
    isScanning = false,
    scanProgress = null,
    updateInfo = null,
    updateProgress = null,
    isUpdating = false,
    onUpdateSettings,
    onAddLocalRoot,
    onAddDriveRoot,
    onRemoveRoot,
    onRescanRoot,
    onUpdateFound,
    onInstallUpdate,
    onClose,
  }: Props = $props();

  type SettingsCategory =
    | 'carpetas'
    | 'apariencia'
    | 'audio'
    | 'biblioteca'
    | 'online'
    | 'integraciones'
    | 'descargas'
    | 'sistema'
    | 'acerca';

  const SETTINGS_CATEGORIES: ReadonlyArray<{
    id: SettingsCategory;
    label: string;
    icon: IconName;
  }> = [
    { id: 'carpetas', label: 'Carpetas', icon: 'folder' },
    { id: 'apariencia', label: 'Apariencia', icon: 'sliders' },
    { id: 'audio', label: 'Audio y EQ', icon: 'volume' },
    { id: 'biblioteca', label: 'Biblioteca', icon: 'music' },
    { id: 'online', label: 'Online y Letras', icon: 'cloud' },
    { id: 'integraciones', label: 'Integraciones', icon: 'external-link' },
    { id: 'descargas', label: 'Descargas', icon: 'download' },
    { id: 'sistema', label: 'Sistema', icon: 'gear' },
    { id: 'acerca', label: 'Acerca de', icon: 'star' },
  ];

  let isAdding = $state(false);
  let activeCategory = $state<SettingsCategory>('carpetas');
  let settingsSearch = $state('');
  let settingsContentEl = $state<HTMLElement | null>(null);
  let settingsMatchCount = $state<number | null>(null);
  let preferredLyricsProvider = $state<LyricsProviderId>(getPreferredLyricsProvider());

  function selectPreferredLyricsProvider(provider: LyricsProviderId) {
    preferredLyricsProvider = provider;
    setPreferredLyricsProvider(provider);
  }

  function normalizeSearchText(raw: string): string {
    return raw
      .normalize('NFD')
      .replace(/[\u0300-\u036f]/g, '')
      .toLowerCase()
      .trim();
  }

  // Filtra por categoría activa del sidebar o busca en vivo entre TODAS las secciones.
  $effect(() => {
    const root = settingsContentEl;
    const term = normalizeSearchText(settingsSearch);
    const cat = activeCategory;
    if (!root) return;

    const sections = Array.from(root.querySelectorAll<HTMLElement>('.settings-section'));
    const wrappers = Array.from(root.querySelectorAll<HTMLElement>('.settings-cat-slot'));

    if (!term) {
      for (const w of wrappers) {
        w.hidden = w.dataset.settingsCat !== cat;
      }
      for (const sec of sections) {
        const ownerCat =
          sec.dataset.settingsCat ??
          sec.closest<HTMLElement>('.settings-cat-slot')?.dataset.settingsCat;
        sec.hidden = ownerCat !== undefined && ownerCat !== cat;
        for (const row of sec.querySelectorAll<HTMLElement>('.setting-row')) {
          row.hidden = false;
        }
      }
      settingsMatchCount = null;
      return;
    }

    for (const w of wrappers) {
      w.hidden = false;
    }

    let visibleSections = 0;
    for (const sec of sections) {
      const titleText = normalizeSearchText(sec.querySelector('.section-title')?.textContent ?? '');
      const sectionMatchesTitle = titleText.includes(term);
      const rows = Array.from(sec.querySelectorAll<HTMLElement>('.setting-row'));

      if (sectionMatchesTitle) {
        sec.hidden = false;
        for (const row of rows) row.hidden = false;
        visibleSections += 1;
        continue;
      }

      if (rows.length === 0) {
        const wholeText = normalizeSearchText(sec.textContent ?? '');
        const match = wholeText.includes(term);
        sec.hidden = !match;
        if (match) visibleSections += 1;
        continue;
      }

      let anyRowVisible = false;
      for (const row of rows) {
        const match = normalizeSearchText(row.textContent ?? '').includes(term);
        row.hidden = !match;
        if (match) anyRowVisible = true;
      }
      sec.hidden = !anyRowVisible;
      if (anyRowVisible) visibleSections += 1;
    }
    for (const w of wrappers) {
      const anyVisible = Array.from(w.querySelectorAll<HTMLElement>('.settings-section')).some(
        (s) => !s.hidden,
      );
      w.hidden = !anyVisible;
    }
    settingsMatchCount = visibleSections;
  });

  function selectCategory(id: SettingsCategory) {
    activeCategory = id;
    if (settingsSearch.trim()) settingsSearch = '';
    if (settingsContentEl) settingsContentEl.scrollTop = 0;
  }

  function handleWindowKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.stopPropagation();
      onClose?.();
    }
  }

  // Estado de exportación/importación de paquetes de biblioteca
  const pack = $derived(libraryStore.pack);
  const packPercent = $derived(
    pack && pack.total > 0 ? Math.min(100, Math.round((pack.done / pack.total) * 100)) : 0,
  );
  const packTitle = $derived.by(() => {
    if (!pack) return '';
    const what = pack.operation === 'export' ? 'Exportando paquete' : 'Importando paquete';
    if (pack.phase === 'done') {
      return pack.operation === 'export' ? 'Paquete exportado' : 'Paquete importado';
    }
    if (pack.phase === 'error') return `Error: ${pack.message ?? 'operación fallida'}`;
    return `${what}… ${packPercent}%`;
  });
  const isPackBusy = $derived(pack?.phase === 'working');
  let backupStatusMsg = $state<string | null>(null);

  // Carga lista de dispositivos de audio al montar
  $effect(() => {
    void playerStore.loadDevices();
  });

  function toggleHighContrast(checked: boolean) {
    onUpdateSettings?.({ highContrast: checked });
    if (typeof document !== 'undefined') {
      if (checked) {
        document.documentElement.dataset.contrast = 'high';
      } else {
        delete document.documentElement.dataset.contrast;
      }
    }
  }

  function toggleMaucxHalo(checked: boolean) {
    onUpdateSettings?.({ maucxHalo: checked });
  }

  function toggleCloseToTray(checked: boolean) {
    onUpdateSettings?.({ closeToTray: checked });
  }

  function setVisualizer(mode: VisualizerMode) {
    onUpdateSettings?.({ visualizerMode: mode });
  }

  function setRescan(minutes: number) {
    onUpdateSettings?.({ rescanIntervalMinutes: minutes });
  }

  // Audio y Normalización (v1.0)
  function handleDeviceChange(event: Event) {
    const target = event.target as HTMLSelectElement;
    const dev = target.value === '' ? null : target.value;
    void playerStore.setDevice(dev);
    onUpdateSettings?.({ audioDevice: dev });
  }

  function toggleReplaygain(checked: boolean) {
    onUpdateSettings?.({ replaygainEnabled: checked });
  }

  function handlePreampChange(val: number) {
    onUpdateSettings?.({ replaygainPreampDb: val });
  }

  // Escala de Interfaz y Mini-Player (v1.0)
  const scaleOptions = [
    { label: '85%', value: 0.85 },
    { label: '100%', value: 1.0 },
    { label: '110%', value: 1.1 },
    { label: '125%', value: 1.25 },
  ] as const;

  function handleSetUiScale(scale: number) {
    void settingsStore.setUiScale(scale);
    onUpdateSettings?.({ uiScale: scale });
  }

  const currentUiStyle = $derived<UiStyle>(settings.uiStyle ?? settingsStore.uiStyle);

  function handleSetUiStyle(style: UiStyle) {
    void settingsStore.setUiStyle(style);
  }

  function toggleAlwaysOnTop(checked: boolean) {
    void settingsStore.setMiniPlayerAlwaysOnTop(checked);
    onUpdateSettings?.({ miniPlayerAlwaysOnTop: checked });
  }

  function toggleMinimizeToMiniPlayer(checked: boolean) {
    void settingsStore.setMinimizeToMiniPlayer(checked);
    onUpdateSettings?.({ minimizeToMiniPlayer: checked });
  }

  function toggleOpenFileFocusNowPlaying(checked: boolean) {
    void settingsStore.setOpenFileFocusNowPlaying(checked);
    onUpdateSettings?.({ openFileFocusNowPlaying: checked });
  }

  // Backup y sincronización (v1.0)
  async function handleExportBackup() {
    try {
      const res = await settingsStore.exportBackup();
      if (res) {
        backupStatusMsg = `Copia de seguridad guardada con éxito`;
        setTimeout(() => (backupStatusMsg = null), 4000);
      }
    } catch {
      backupStatusMsg = 'Error al exportar la copia de seguridad';
      setTimeout(() => (backupStatusMsg = null), 4000);
    }
  }

  async function handleImportBackup() {
    try {
      const res = await settingsStore.importBackup();
      if (res) {
        backupStatusMsg = `Restauradas ${res.importedPlaylists} listas y ${res.updatedTracks} pistas`;
        setTimeout(() => (backupStatusMsg = null), 4000);
      }
    } catch {
      backupStatusMsg = 'Error al importar la copia de seguridad';
      setTimeout(() => (backupStatusMsg = null), 4000);
    }
  }

  function toggleAutoBackup(checked: boolean) {
    onUpdateSettings?.({ autoBackupDrive: checked });
  }

  async function handlePickBackupFolder() {
    try {
      const folder = await pickFolderDialog();
      if (folder) {
        onUpdateSettings?.({ backupPath: folder });
      }
    } catch (err) {
      console.error('Error al seleccionar carpeta de respaldo:', err);
    }
  }

  async function handleAddLocal() {
    if (isAdding) return;
    isAdding = true;
    try {
      await onAddLocalRoot?.();
    } finally {
      isAdding = false;
    }
  }

  async function handleAddDrive() {
    if (isAdding) return;
    isAdding = true;
    try {
      await onAddDriveRoot?.();
    } finally {
      isAdding = false;
    }
  }

  // Actualizaciones automáticas (WP30)
  type UpdateCheckState = 'idle' | 'checking' | 'up-to-date' | 'available' | 'error';
  let updateCheckState = $state<UpdateCheckState>('idle');
  let localUpdateInfo = $state<UpdateInfo | null>(null);
  let updateErrorMsg = $state<string | null>(null);
  let localInstalling = $state(false);

  function formatVersionTag(version: string | null | undefined): string {
    if (!version) return `v${pkg.version}`;
    return version.startsWith('v') || version.startsWith('V') ? version : `v${version}`;
  }

  const effectiveUpdateInfo = $derived(localUpdateInfo ?? updateInfo ?? null);
  const installedVersionLabel = $derived(formatVersionTag(effectiveUpdateInfo?.currentVersion));
  const availableVersionLabel = $derived(
    effectiveUpdateInfo?.version ? formatVersionTag(effectiveUpdateInfo.version) : '',
  );
  const updateStage = $derived(updateProgress?.stage ?? null);
  const isUpdateBusy = $derived(
    isUpdating ||
      localInstalling ||
      updateStage === 'downloading' ||
      updateStage === 'installing' ||
      updateStage === 'restarting',
  );
  const updateStageLabel = $derived.by(() => {
    if (updateStage === 'downloading') return 'Descargando…';
    if (updateStage === 'installing') return 'Instalando…';
    if (updateStage === 'restarting') return 'Reiniciando…';
    if (updateStage === 'error') {
      return updateProgress?.message?.trim() || 'No se pudo completar la actualización.';
    }
    return isUpdateBusy ? 'Descargando…' : '';
  });
  const updatePercent = $derived.by(() => {
    if (updateStage === 'installing' || updateStage === 'restarting') return 100;
    if (typeof updateProgress?.percent === 'number' && Number.isFinite(updateProgress.percent)) {
      return Math.min(100, Math.max(0, Math.round(updateProgress.percent)));
    }
    return null;
  });
  const isUpdateIndeterminate = $derived(
    isUpdateBusy &&
      (updateStage === null || (updateStage === 'downloading' && updatePercent === null)),
  );
  const showUpdateStatusBox = $derived(
    updateCheckState !== 'idle' ||
      Boolean(effectiveUpdateInfo?.available) ||
      isUpdateBusy ||
      updateProgress !== null,
  );

  function toggleAutoCheckUpdates(checked: boolean) {
    void settingsStore.setAutoCheckUpdates(checked);
  }

  async function handleCheckUpdates() {
    if (updateCheckState === 'checking' || isUpdateBusy) return;
    updateCheckState = 'checking';
    updateErrorMsg = null;
    try {
      const info = await appCheckUpdate();
      localUpdateInfo = info;
      onUpdateFound?.(info);
      updateCheckState = info.available ? 'available' : 'up-to-date';
    } catch {
      updateCheckState = 'error';
      updateErrorMsg =
        'No se pudieron buscar actualizaciones. Comprueba tu conexión a internet e inténtalo de nuevo.';
    }
  }

  async function handleInstallUpdateNow() {
    if (isUpdateBusy) return;
    updateErrorMsg = null;
    if (onInstallUpdate) {
      await onInstallUpdate();
      return;
    }
    localInstalling = true;
    try {
      await appInstallUpdate();
    } catch {
      updateCheckState = 'error';
      updateErrorMsg =
        'No se pudo descargar o instalar la actualización. Comprueba tu conexión e inténtalo de nuevo.';
    } finally {
      localInstalling = false;
    }
  }

  // Catálogo oficial sincronizable (WP37)
  let catalogAdvancedOpen = $state(false);
  let catalogUrlDraft = $state('');

  $effect(() => {
    catalogUrlDraft = settings.catalogUrl ?? '';
  });

  const catalogStatus = $derived(libraryStore.catalogStatus);
  const catalogSyncState = $derived(libraryStore.catalogSyncState);
  const catalogProgress = $derived(libraryStore.catalogProgress);
  const catalogError = $derived(libraryStore.catalogError);
  const isCatalogChecking = $derived(catalogSyncState === 'checking');
  const isCatalogSyncing = $derived(catalogSyncState === 'syncing');
  const isCatalogBusy = $derived(isCatalogChecking || isCatalogSyncing);

  const catalogPercent = $derived.by(() => {
    if (!isCatalogSyncing || !catalogProgress) return null;
    if (catalogProgress.phase === 'applying') return 100;
    if (catalogProgress.totalBytes > 0) {
      return Math.min(
        100,
        Math.max(
          0,
          Math.round((catalogProgress.downloadedBytes / catalogProgress.totalBytes) * 100),
        ),
      );
    }
    if (catalogProgress.totalFiles > 0) {
      return Math.min(
        100,
        Math.max(0, Math.round((catalogProgress.doneFiles / catalogProgress.totalFiles) * 100)),
      );
    }
    return null;
  });

  const catalogBadgeLabel = $derived.by(() => {
    if (isCatalogChecking) return 'Comprobando…';
    if (isCatalogSyncing) {
      const done = catalogProgress?.doneFiles ?? 0;
      const total = catalogProgress?.totalFiles ?? catalogStatus?.newOrUpdatedTracks ?? 0;
      return total > 0 ? `Sincronizando ${done}/${total}` : 'Sincronizando…';
    }
    if (catalogSyncState === 'error') return 'Error';
    if (catalogStatus) {
      if (!catalogStatus.upToDate && catalogStatus.newOrUpdatedTracks > 0) {
        const count = catalogStatus.newOrUpdatedTracks;
        return count === 1 ? '1 pista nueva' : `${count} pistas nuevas`;
      }
      return 'Al día';
    }
    if (catalogSyncState === 'done') return 'Al día';
    return 'Sin comprobar';
  });

  const catalogBadgeTone = $derived.by<'neutral' | 'accent' | 'error'>(() => {
    if (catalogSyncState === 'error') return 'error';
    if (
      isCatalogSyncing ||
      Boolean(catalogStatus && !catalogStatus.upToDate && catalogStatus.newOrUpdatedTracks > 0)
    ) {
      return 'accent';
    }
    return 'neutral';
  });

  function toggleCatalogAutoSync(checked: boolean) {
    void settingsStore.setCatalogAutoSync(checked);
  }

  async function handleCheckCatalog() {
    await libraryStore.checkCatalog(settings.catalogUrl ?? null);
  }

  async function handleSyncCatalog() {
    await libraryStore.syncCatalog({
      urlOverride: settings.catalogUrl ?? null,
      destDirOverride: settings.catalogDestDir ?? null,
    });
  }

  function handleCommitCatalogUrl() {
    void settingsStore.setCatalogUrl(catalogUrlDraft);
  }

  function handleResetCatalogUrl() {
    catalogUrlDraft = '';
    void settingsStore.setCatalogUrl(null);
  }

  async function handlePickCatalogDestDir() {
    try {
      const folder = await pickFolderDialog();
      if (folder) {
        await settingsStore.setCatalogDestDir(folder);
      }
    } catch (err) {
      console.error('Error al seleccionar carpeta de destino del catálogo:', err);
    }
  }

  function handleResetCatalogDestDir() {
    void settingsStore.setCatalogDestDir(null);
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

<div
  class="settings-modal-backdrop"
  role="presentation"
  onclick={(e) => {
    if (e.target === e.currentTarget) onClose?.();
  }}
>
  <div class="settings-shell" role="dialog" aria-modal="true" aria-label="Ajustes">
    <!-- Cabecera compacta de la ventana emergente de Ajustes -->
    <header class="settings-header">
      <div class="header-left">
        <span class="settings-header-icon" aria-hidden="true">
          <Icon name="gear" size={18} />
        </span>
        <h1 class="settings-main-title">Ajustes</h1>
      </div>
      <div class="header-right">
        <div class="settings-search-wrap">
          <NeuInput
            value={settingsSearch}
            placeholder="Buscar ajuste…"
            clearable
            ariaLabel="Buscar ajustes"
            oninput={(v) => (settingsSearch = v)}
          >
            <Icon name="search" size={15} />
          </NeuInput>
        </div>
        <button
          type="button"
          class="settings-close-btn"
          onclick={onClose}
          aria-label="Volver a la biblioteca"
          title="Cerrar ajustes (Esc)"
        >
          <Icon name="close" size={16} />
        </button>
      </div>
    </header>

    <!-- Cuerpo dividido: Sidebar propia + panel derecho desplazable -->
    <div class="settings-modal-body">
      <nav class="settings-sidebar" aria-label="Secciones de ajustes">
        {#each SETTINGS_CATEGORIES as cat (cat.id)}
          <button
            type="button"
            class="settings-nav-btn"
            class:is-active={!settingsSearch.trim() && activeCategory === cat.id}
            onclick={() => selectCategory(cat.id)}
          >
            <span class="settings-nav-icon">
              <Icon name={cat.icon} size={16} />
            </span>
            <span class="settings-nav-label">{cat.label}</span>
          </button>
        {/each}
      </nav>

      <!-- Contenido de Ajustes en secciones neumórficas -->
      <main class="settings-content" bind:this={settingsContentEl}>
        {#if settingsMatchCount === 0}
          <div class="settings-empty-search" role="status">
            <Icon name="search" size={20} />
            <span>No se encontraron ajustes para «{settingsSearch.trim()}».</span>
          </div>
        {/if}
        <!-- 1. Raíces de Biblioteca y Fuentes en la Nube -->
        <section class="settings-section" data-settings-cat="carpetas">
          <NeuPanel variant="raised" padding="md">
            <div class="section-heading-row">
              <div class="section-title-wrap">
                <Icon name="folder" size={20} />
                <h2 class="section-title">Carpetas y Fuentes de Música</h2>
              </div>
              <div class="header-root-buttons">
                <NeuButton
                  variant="default"
                  size="sm"
                  onclick={handleAddDrive}
                  ariaLabel="Añadir unidad Google Drive"
                >
                  <Icon name="cloud" size={14} />
                  <span>Google Drive…</span>
                </NeuButton>
                <NeuButton
                  variant="accent"
                  size="sm"
                  onclick={handleAddLocal}
                  ariaLabel="Añadir carpeta local de música"
                >
                  <Icon name="folder" size={14} />
                  <span>Añadir carpeta…</span>
                </NeuButton>
              </div>
            </div>

            <p class="section-desc">
              CX Player escanea carpetas locales y unidades de Google Drive en modo streaming para
              indexar tus archivos sin duplicar almacenamiento.
            </p>

            <!-- Banner de escaneo si está activo -->
            {#if isScanning || (scanProgress && scanProgress.phase !== 'done')}
              <div class="settings-scan-banner-wrap">
                <ScanProgressBanner {isScanning} {scanProgress} />
              </div>
            {/if}

            <div class="roots-list">
              {#if roots.length === 0}
                <div class="empty-roots-box">
                  <span class="empty-roots-text">No hay carpetas configuradas todavía.</span>
                  <NeuButton variant="accent" size="sm" onclick={handleAddLocal}>
                    <Icon name="folder" size={14} />
                    <span>Elegir carpeta ahora</span>
                  </NeuButton>
                </div>
              {:else}
                {#each roots as root (root.id)}
                  <div class="root-card">
                    <div class="root-left">
                      <span class="root-icon">
                        {#if root.kind === 'drive'}
                          <Icon name="cloud" size={18} />
                        {:else}
                          <Icon name="folder" size={18} />
                        {/if}
                      </span>
                      <span class="root-path mono-text">{root.path}</span>
                    </div>

                    <div class="root-actions">
                      <div class="root-badge" class:is-drive={root.kind === 'drive'}>
                        {#if root.kind === 'drive'}
                          <Icon name="cloud" size={13} />
                          <span>Google Drive (G:\)</span>
                        {:else}
                          <Icon name="folder" size={13} />
                          <span>Local</span>
                        {/if}
                      </div>

                      {#if root.kind === 'local'}
                        <button
                          type="button"
                          class="root-action-btn"
                          disabled={isPackBusy}
                          onclick={() => libraryStore.exportPack(root)}
                          aria-label="Exportar esta carpeta como paquete de biblioteca"
                          title="Exportar paquete (música + metadatos + imágenes)"
                        >
                          <Icon name="export" size={14} />
                        </button>
                      {/if}

                      {#if onRescanRoot}
                        <button
                          type="button"
                          class="root-action-btn"
                          onclick={() => onRescanRoot(root.id)}
                          aria-label="Re-escanear esta carpeta"
                          title="Re-escanear carpeta"
                        >
                          <Icon name="refresh" size={14} />
                        </button>
                      {/if}

                      {#if onRemoveRoot}
                        <button
                          type="button"
                          class="root-action-btn is-danger"
                          onclick={() => onRemoveRoot(root.id)}
                          aria-label="Eliminar carpeta de la biblioteca"
                          title="Eliminar carpeta"
                        >
                          <Icon name="trash" size={14} />
                        </button>
                      {/if}
                    </div>
                  </div>
                {/each}
              {/if}
            </div>

            <!-- Paquetes de biblioteca: compartir música + metadatos + imágenes propias -->
            <div class="setting-row sub-row">
              <div class="setting-text">
                <span class="setting-name">Paquete de biblioteca</span>
                <span class="setting-hint">
                  Exporta una carpeta (botón de exportar en cada carpeta local) con sus metadatos e
                  imágenes de álbum y artista, o importa un paquete recibido.
                </span>
              </div>
              <NeuButton
                variant="default"
                size="sm"
                disabled={isPackBusy}
                onclick={() => libraryStore.importPack()}
                ariaLabel="Importar paquete de biblioteca"
              >
                <Icon name="download" size={14} />
                <span>Importar paquete…</span>
              </NeuButton>
            </div>

            {#if pack}
              <div class="pack-status" class:is-error={pack.phase === 'error'} role="status">
                <div class="pack-status-row">
                  <span class="pack-status-title">{packTitle}</span>
                  {#if pack.phase !== 'working'}
                    <button
                      type="button"
                      class="root-action-btn"
                      onclick={() => libraryStore.dismissPack()}
                      aria-label="Cerrar aviso"
                    >
                      <Icon name="close" size={12} />
                    </button>
                  {/if}
                </div>
                {#if pack.phase === 'working'}
                  <div class="pack-bar" aria-hidden="true">
                    <div class="pack-bar-fill" style:width="{packPercent}%"></div>
                  </div>
                  {#if pack.message}
                    <span class="pack-current mono-text" title={pack.message}>{pack.message}</span>
                  {/if}
                {:else if pack.phase === 'done' && pack.message}
                  <span class="pack-current mono-text" title={pack.message}>{pack.message}</span>
                {/if}
              </div>
            {/if}

            <!-- Intervalo de re-escaneo -->
            <div class="setting-row sub-row">
              <div class="setting-text">
                <span class="setting-name">Intervalo de re-escaneo automático</span>
                <span class="setting-hint"
                  >Vigila cambios en carpetas locales y respaldo en Drive</span
                >
              </div>

              <div class="pills-selector">
                <button
                  type="button"
                  class="pill-choice"
                  class:is-active={settings.rescanIntervalMinutes === 15}
                  onclick={() => setRescan(15)}
                >
                  15 min
                </button>
                <button
                  type="button"
                  class="pill-choice"
                  class:is-active={settings.rescanIntervalMinutes === 30}
                  onclick={() => setRescan(30)}
                >
                  30 min
                </button>
                <button
                  type="button"
                  class="pill-choice"
                  class:is-active={settings.rescanIntervalMinutes === 60}
                  onclick={() => setRescan(60)}
                >
                  60 min
                </button>
              </div>
            </div>

            <!-- Sub-bloque: Catálogo Oficial Sincronizable (WP37) -->
            <div class="catalog-sync-block sub-row">
              <div class="catalog-sync-header">
                <div class="setting-text">
                  <div class="catalog-title-row">
                    <span class="setting-name">Catálogo Oficial Sincronizable</span>
                    <span
                      class="catalog-status-badge"
                      class:is-accent={catalogBadgeTone === 'accent'}
                      class:is-error={catalogBadgeTone === 'error'}
                      role="status"
                    >
                      {catalogBadgeLabel}
                    </span>
                  </div>
                  <span class="setting-hint">
                    Sincroniza automáticamente nuevas pistas, portadas y letras publicadas en el
                    catálogo oficial de CX Player.
                  </span>
                </div>

                <div class="catalog-sync-actions">
                  <NeuButton
                    variant="default"
                    size="sm"
                    disabled={isCatalogBusy}
                    onclick={handleCheckCatalog}
                    ariaLabel="Buscar pistas nuevas en el catálogo oficial"
                  >
                    <Icon name="refresh" size={14} />
                    <span>{isCatalogChecking ? 'Buscando…' : 'Buscar pistas nuevas'}</span>
                  </NeuButton>
                  <NeuButton
                    variant="accent"
                    size="sm"
                    disabled={isCatalogBusy}
                    onclick={handleSyncCatalog}
                    ariaLabel="Sincronizar catálogo oficial ahora"
                  >
                    <Icon name="download" size={14} />
                    <span>{isCatalogSyncing ? 'Sincronizando…' : 'Sincronizar ahora'}</span>
                  </NeuButton>
                </div>
              </div>

              <div class="setting-row catalog-autosync-row">
                <div class="setting-text">
                  <span class="setting-name">Sincronizar automáticamente al iniciar</span>
                  <span class="setting-hint">
                    Comprueba y descarga pistas nuevas en segundo plano al abrir CX Player
                  </span>
                </div>
                <NeuToggle
                  checked={settings.catalogAutoSync ?? settingsStore.catalogAutoSync}
                  ariaLabel="Sincronizar automáticamente al iniciar"
                  onchange={toggleCatalogAutoSync}
                />
              </div>

              {#if isCatalogSyncing || catalogSyncState === 'error'}
                <div
                  class="catalog-sync-status"
                  class:is-error={catalogSyncState === 'error'}
                  role="status"
                  aria-live="polite"
                >
                  {#if isCatalogSyncing}
                    <div class="catalog-sync-status-row">
                      <span class="catalog-sync-status-text">
                        {catalogProgress?.currentFile
                          ? `Descargando ${catalogProgress.currentFile}`
                          : catalogProgress?.phase === 'applying'
                            ? 'Aplicando pistas en la biblioteca…'
                            : 'Sincronizando catálogo…'}
                      </span>
                      {#if catalogPercent !== null}
                        <span class="catalog-sync-percent mono-text">{catalogPercent}%</span>
                      {/if}
                    </div>
                    <div
                      class="catalog-sync-bar"
                      role="progressbar"
                      aria-label="Progreso de sincronización del catálogo"
                      aria-valuemin={0}
                      aria-valuemax={100}
                      aria-valuenow={catalogPercent ?? undefined}
                    >
                      <div
                        class="catalog-sync-bar-fill"
                        class:is-indeterminate={catalogPercent === null}
                        style:width={catalogPercent === null ? undefined : `${catalogPercent}%`}
                      ></div>
                    </div>
                  {:else if catalogSyncState === 'error'}
                    <div class="catalog-sync-status-row">
                      <span class="catalog-sync-error-text">
                        {catalogError ?? 'No se pudo completar la sincronización del catálogo.'}
                      </span>
                    </div>
                  {/if}
                </div>
              {/if}

              <div class="catalog-advanced-wrap">
                <button
                  type="button"
                  class="catalog-advanced-toggle"
                  aria-expanded={catalogAdvancedOpen}
                  onclick={() => (catalogAdvancedOpen = !catalogAdvancedOpen)}
                >
                  <Icon name={catalogAdvancedOpen ? 'caret-down' : 'caret-right'} size={13} />
                  <span>Opciones avanzadas</span>
                </button>

                {#if catalogAdvancedOpen}
                  <div class="catalog-advanced-panel">
                    <div class="catalog-field-group">
                      <label class="catalog-field-label" for="catalog-url-input">
                        URL del catálogo
                      </label>
                      <div class="catalog-field-row">
                        <input
                          id="catalog-url-input"
                          type="url"
                          class="catalog-input mono-text"
                          placeholder={DEFAULT_CATALOG_URL}
                          bind:value={catalogUrlDraft}
                          onchange={handleCommitCatalogUrl}
                          aria-label="URL del catálogo"
                        />
                        <NeuButton
                          variant="default"
                          size="sm"
                          disabled={!settings.catalogUrl && !catalogUrlDraft}
                          onclick={handleResetCatalogUrl}
                          ariaLabel="Restablecer URL del catálogo a oficial"
                        >
                          <span>Restablecer a oficial</span>
                        </NeuButton>
                      </div>
                    </div>

                    <div class="catalog-field-group">
                      <span class="catalog-field-label">Carpeta de destino</span>
                      <div class="catalog-field-row">
                        <span class="catalog-dest-path mono-text">
                          {settings.catalogDestDir
                            ? settings.catalogDestDir
                            : 'Carpeta por defecto (datos de la aplicación)'}
                        </span>
                        <div class="catalog-field-actions">
                          <NeuButton
                            variant="default"
                            size="sm"
                            onclick={handlePickCatalogDestDir}
                            ariaLabel="Elegir carpeta de destino del catálogo"
                          >
                            <Icon name="folder" size={14} />
                            <span>Elegir carpeta…</span>
                          </NeuButton>
                          <NeuButton
                            variant="ghost"
                            size="sm"
                            disabled={!settings.catalogDestDir}
                            onclick={handleResetCatalogDestDir}
                            ariaLabel="Restablecer carpeta de destino por defecto"
                          >
                            <span>Restablecer por defecto</span>
                          </NeuButton>
                        </div>
                      </div>
                    </div>
                  </div>
                {/if}
              </div>
            </div>
          </NeuPanel>
        </section>

        <!-- 2. Audio y Normalización (v1.0) -->
        <section class="settings-section" data-settings-cat="audio">
          <NeuPanel variant="raised" padding="md">
            <div class="section-title-wrap">
              <Icon name="volume" size={20} />
              <h2 class="section-title">Audio y Normalización</h2>
            </div>

            <div class="settings-rows-group">
              <!-- Dispositivo de salida -->
              <div class="setting-row">
                <div class="setting-text">
                  <span class="setting-name">Dispositivo de salida de audio</span>
                  <span class="setting-hint"
                    >Selecciona la interfaz de sonido activa en Windows</span
                  >
                </div>

                <div class="device-select-wrap">
                  <select
                    class="neu-select"
                    value={settings.audioDevice ?? ''}
                    onchange={handleDeviceChange}
                    aria-label="Dispositivo de salida de audio"
                  >
                    <option value="">Predeterminado del sistema</option>
                    {#each playerStore.audioDevices as dev}
                      <option value={dev.name}>
                        {dev.name}
                        {dev.isDefault ? '(Predeterminado)' : ''}
                      </option>
                    {/each}
                  </select>
                </div>
              </div>

              <!-- Normalización ReplayGain -->
              <div class="setting-row">
                <div class="setting-text">
                  <span class="setting-name">Normalización de volumen (ReplayGain)</span>
                  <span class="setting-hint">
                    Ajusta el volumen automáticamente según los metadatos de ganancia de pista
                  </span>
                </div>
                <NeuToggle
                  checked={settings.replaygainEnabled ?? true}
                  ariaLabel="Normalización ReplayGain"
                  onchange={toggleReplaygain}
                />
              </div>

              <!-- Slider de Preamplificación ReplayGain (-12 dB a +12 dB) -->
              <div class="setting-row">
                <div class="setting-text">
                  <span class="setting-name">Preamplificación ReplayGain</span>
                  <span class="setting-hint">
                    Compensación adicional de ganancia para pistas normalizadas (-12 dB a +12 dB)
                  </span>
                </div>

                <div class="preamp-control-group">
                  <div class="preamp-slider-wrap">
                    <NeuSlider
                      value={settings.replaygainPreampDb ?? 0}
                      min={-12}
                      max={12}
                      step={1}
                      ariaLabel="Preamplificación ReplayGain"
                      onchange={handlePreampChange}
                    />
                  </div>
                  <span class="preamp-value mono-text">
                    {(settings.replaygainPreampDb ?? 0) >= 0
                      ? '+'
                      : ''}{settings.replaygainPreampDb ?? 0} dB
                  </span>
                </div>
              </div>
            </div>
          </NeuPanel>
        </section>

        <!-- 3. Apariencia, Escala y Sistema de Diseño -->
        <section class="settings-section" data-settings-cat="apariencia">
          <NeuPanel variant="raised" padding="md">
            <div class="section-title-wrap">
              <Icon name="sliders" size={20} />
              <h2 class="section-title">Apariencia y Escala de Interfaz</h2>
            </div>

            <div class="settings-rows-group">
              <!-- Escala de la interfaz UI -->
              <div class="setting-row">
                <div class="setting-text">
                  <span class="setting-name">Escala de la Interfaz (Zoom)</span>
                  <span class="setting-hint">
                    Adapta el tamaño de tipografía y controles a tu monitor
                  </span>
                </div>

                <div class="pills-selector">
                  {#each scaleOptions as opt}
                    <button
                      type="button"
                      class="pill-choice"
                      class:is-active={Math.abs((settings.uiScale ?? 1.0) - opt.value) < 0.02}
                      onclick={() => handleSetUiScale(opt.value)}
                    >
                      {opt.label}
                    </button>
                  {/each}
                </div>
              </div>

              <!-- Minimizar al Mini-Player -->
              <div class="setting-row">
                <div class="setting-text">
                  <span class="setting-name">Minimizar abre el Mini-Player</span>
                  <span class="setting-hint">
                    Si está desactivado, el botón de minimizar envía la ventana a la barra de tareas
                  </span>
                </div>
                <NeuToggle
                  checked={settings.minimizeToMiniPlayer ?? true}
                  ariaLabel="Minimizar abre el Mini-Player"
                  onchange={toggleMinimizeToMiniPlayer}
                />
              </div>

              <!-- Mini-Player Always-on-top -->
              <div class="setting-row">
                <div class="setting-text">
                  <span class="setting-name">Mini-Player siempre visible (Always-on-top)</span>
                  <span class="setting-hint">
                    Mantiene la ventana flotante del Mini-Player fija por encima de otras
                    aplicaciones
                  </span>
                </div>
                <NeuToggle
                  checked={settings.miniPlayerAlwaysOnTop ?? true}
                  ariaLabel="Mini-Player siempre visible"
                  onchange={toggleAlwaysOnTop}
                />
              </div>

              <!-- Estilo visual (Neumorfismo CX / Retro JP / B&W) -->
              <div class="setting-row">
                <div class="setting-text">
                  <span class="setting-name">Estilo visual</span>
                  <span class="setting-hint">
                    Elige entre el neumorfismo táctil CX, la consola Retro JP y el modo editorial
                    B&amp;W (compatible con Luz y Sombra)
                  </span>
                </div>

                <div class="pills-selector" role="radiogroup" aria-label="Estilo visual">
                  <button
                    type="button"
                    role="radio"
                    aria-checked={currentUiStyle === 'neumorphic'}
                    class="pill-choice"
                    class:is-active={currentUiStyle === 'neumorphic'}
                    onclick={() => handleSetUiStyle('neumorphic')}
                  >
                    Neumorfismo CX
                  </button>
                  <button
                    type="button"
                    role="radio"
                    aria-checked={currentUiStyle === 'retro-jp'}
                    class="pill-choice"
                    class:is-active={currentUiStyle === 'retro-jp'}
                    onclick={() => handleSetUiStyle('retro-jp')}
                  >
                    Retro JP
                  </button>
                  <button
                    type="button"
                    role="radio"
                    aria-checked={currentUiStyle === 'bw'}
                    class="pill-choice"
                    class:is-active={currentUiStyle === 'bw'}
                    onclick={() => handleSetUiStyle('bw')}
                  >
                    B&amp;W
                  </button>
                </div>
              </div>

              <!-- Tema claro / oscuro -->
              <div class="setting-row">
                <div class="setting-text">
                  <span class="setting-name">Tema (Dualidad Luz / Sombra)</span>
                  <span class="setting-hint">
                    Inspirado en la mitad luz y mitad sombra del logo de marca
                  </span>
                </div>
                <ThemeSwitch />
              </div>

              <!-- Contraste reforzado -->
              <div class="setting-row">
                <div class="setting-text">
                  <span class="setting-name">Contraste reforzado</span>
                  <span class="setting-hint">
                    Añade bordes sutiles en paneles y controles para máxima legibilidad
                  </span>
                </div>
                <NeuToggle
                  checked={settings.highContrast}
                  ariaLabel="Alternar alto contraste"
                  onchange={toggleHighContrast}
                />
              </div>

              <!-- Halo radial exclusivo MauCX -->
              <div class="setting-row">
                <div class="setting-text">
                  <div class="setting-name-with-star">
                    <StarIndicator active size={16} />
                    <span class="setting-name">Halo radial violeta de MauCX</span>
                  </div>
                  <span class="setting-hint">
                    Efecto de halo cósmico radial en "Ahora suena" cuando la pista es de MauCX
                  </span>
                </div>
                <NeuToggle
                  checked={settings.maucxHalo}
                  ariaLabel="Alternar halo MauCX"
                  onchange={toggleMaucxHalo}
                />
              </div>

              <!-- Modo del visualizador -->
              <div class="setting-row">
                <div class="setting-text">
                  <span class="setting-name">Modo del visualizador</span>
                  <span class="setting-hint">Representación espectral de audio en Ahora suena</span>
                </div>

                <div class="pills-selector">
                  <button
                    type="button"
                    class="pill-choice"
                    class:is-active={settings.visualizerMode === 'bars'}
                    onclick={() => setVisualizer('bars')}
                  >
                    Barras (64 bandas)
                  </button>
                  <button
                    type="button"
                    class="pill-choice"
                    class:is-active={settings.visualizerMode === 'smile_curve'}
                    onclick={() => setVisualizer('smile_curve')}
                  >
                    Curva Sonrisa
                  </button>
                  <button
                    type="button"
                    class="pill-choice"
                    class:is-active={settings.visualizerMode === 'off'}
                    onclick={() => setVisualizer('off')}
                  >
                    Desactivado
                  </button>
                </div>
              </div>
            </div>
          </NeuPanel>
        </section>

        <!-- 4. Copia de Seguridad y Nube Google Drive (v1.0) -->
        <section class="settings-section" data-settings-cat="sistema">
          <NeuPanel variant="raised" padding="md">
            <div class="section-title-wrap">
              <Icon name="cloud" size={20} />
              <h2 class="section-title">Copia de Seguridad y Sincronización JSON</h2>
            </div>

            <p class="section-desc">
              Exporta e importa tus listas de reproducción, metadatos enriquecidos y ajustes en un
              archivo JSON estándar y portable.
            </p>

            {#if backupStatusMsg}
              <div class="backup-status-banner">
                <Icon name="check" size={14} />
                <span>{backupStatusMsg}</span>
              </div>
            {/if}

            <div class="settings-rows-group">
              <!-- Botones Exportar e Importar -->
              <div class="setting-row">
                <div class="setting-text">
                  <span class="setting-name">Exportar / Importar Backup JSON</span>
                  <span class="setting-hint"
                    >Guarda o restaura listas y configuraciones completas</span
                  >
                </div>

                <div class="backup-actions-group">
                  <NeuButton
                    variant="default"
                    size="sm"
                    onclick={handleImportBackup}
                    ariaLabel="Importar Backup JSON"
                  >
                    <Icon name="arrow-left" size={14} />
                    <span>Importar JSON…</span>
                  </NeuButton>

                  <NeuButton
                    variant="accent"
                    size="sm"
                    onclick={handleExportBackup}
                    ariaLabel="Exportar Backup JSON"
                  >
                    <Icon name="cloud" size={14} />
                    <span>Exportar JSON…</span>
                  </NeuButton>
                </div>
              </div>

              <!-- Backup automático en Google Drive -->
              <div class="setting-row">
                <div class="setting-text">
                  <span class="setting-name">Backup automático en carpeta de Google Drive</span>
                  <span class="setting-hint">
                    Genera automáticamente un respaldo al cerrar o modificar playlists
                  </span>
                </div>
                <NeuToggle
                  checked={settings.autoBackupDrive ?? false}
                  ariaLabel="Copia automática en Google Drive"
                  onchange={toggleAutoBackup}
                />
              </div>

              <!-- Ruta del backup en disco/drive -->
              <div class="setting-row">
                <div class="setting-text">
                  <span class="setting-name">Carpeta destino de respaldo</span>
                  <span class="setting-hint mono-text">
                    {settings.backupPath
                      ? settings.backupPath
                      : 'Ruta por defecto (carpeta de música)'}
                  </span>
                </div>

                <NeuButton
                  variant="default"
                  size="sm"
                  onclick={handlePickBackupFolder}
                  ariaLabel="Elegir carpeta de respaldo"
                >
                  <Icon name="folder" size={14} />
                  <span>Elegir carpeta…</span>
                </NeuButton>
              </div>
            </div>
          </NeuPanel>
        </section>

        <!-- 5. Comportamiento del Sistema -->
        <section class="settings-section" data-settings-cat="sistema">
          <NeuPanel variant="raised" padding="md">
            <div class="section-title-wrap">
              <Icon name="gear" size={20} />
              <h2 class="section-title">Comportamiento del Sistema</h2>
            </div>

            <div class="setting-row">
              <div class="setting-text">
                <span class="setting-name">Cerrar a la bandeja del sistema (Tray)</span>
                <span class="setting-hint">
                  El reproductor continúa en segundo plano al cerrar la ventana
                </span>
              </div>
              <NeuToggle
                checked={settings.closeToTray}
                ariaLabel="Cerrar a la bandeja"
                onchange={toggleCloseToTray}
              />
            </div>

            <div class="setting-row">
              <div class="setting-text">
                <span class="setting-name">Enfocar Ahora suena al abrir un archivo</span>
                <span class="setting-hint">
                  Al abrir un audio desde Windows, muestra la vista Ahora suena (si se desactiva,
                  muestra la carpeta del archivo)
                </span>
              </div>
              <NeuToggle
                checked={settings.openFileFocusNowPlaying ?? true}
                ariaLabel="Enfocar Ahora suena al abrir un archivo"
                onchange={toggleOpenFileFocusNowPlaying}
              />
            </div>
          </NeuPanel>
        </section>

        <!-- 5b. Híbrido Online y Portadas Animadas (v6) -->
        <section class="settings-section" data-settings-cat="online">
          <NeuPanel variant="raised" padding="md">
            <div class="section-title-wrap">
              <Icon name="cloud" size={20} />
              <h2 class="section-title">Explorar Online y Portadas Animadas</h2>
            </div>

            <div class="settings-rows-group">
              <div class="setting-row">
                <div class="setting-text">
                  <span class="setting-name">Portadas animadas (modo inmersivo)</span>
                  <span class="setting-hint">
                    Reproduce clips locales (cover.mp4 / cover.webm) o en caché LRU online con
                    aceleración por GPU y pausa automática en bandeja
                  </span>
                </div>
                <NeuToggle
                  checked={settings.animatedCovers ?? true}
                  ariaLabel="Portadas animadas"
                  onchange={(checked) => {
                    void settingsStore.update({ animatedCovers: checked });
                    onUpdateSettings?.({ animatedCovers: checked });
                  }}
                />
              </div>

              <div class="setting-row">
                <div class="setting-text">
                  <span class="setting-name">Activar Explorar Online (InnerTube)</span>
                  <span class="setting-hint">
                    Si se desactiva, CX Player opera en modo 100 % solo local (cero peticiones
                    online)
                  </span>
                </div>
                <NeuToggle
                  checked={settings.onlineEnabled ?? true}
                  ariaLabel="Activar Explorar Online"
                  onchange={(checked) => {
                    void settingsStore.update({ onlineEnabled: checked });
                    onUpdateSettings?.({ onlineEnabled: checked });
                  }}
                />
              </div>

              <div class="setting-row">
                <div class="setting-text">
                  <span class="setting-name">Proveedor de letras por defecto</span>
                  <span class="setting-hint">
                    Elige el proveedor automático para letras sincronizadas (LRCLIB suele devolver
                    letras completas; Better Lyrics / LyricsPlus priorizan palabra por palabra)
                  </span>
                </div>
                <div
                  class="pills-selector"
                  role="radiogroup"
                  aria-label="Proveedor de letras por defecto"
                >
                  {#each LYRICS_PROVIDERS as p (p.id)}
                    <button
                      type="button"
                      role="radio"
                      aria-checked={preferredLyricsProvider === p.id}
                      class="pill-choice"
                      class:is-active={preferredLyricsProvider === p.id}
                      onclick={() => selectPreferredLyricsProvider(p.id)}
                    >
                      {p.label}
                    </button>
                  {/each}
                </div>
              </div>

              <div class="setting-row">
                <div class="setting-text">
                  <span class="setting-name">Motor de streaming online</span>
                  <span class="setting-hint">
                    InnerTube directo (rápido, recomendado) o yt-dlp (respaldo si YouTube cambia)
                  </span>
                </div>
                <NeuButton
                  variant="default"
                  size="sm"
                  onclick={() => {
                    const next =
                      (settings.onlineStreamEngine ?? 'innertube') === 'innertube'
                        ? 'ytdlp'
                        : 'innertube';
                    void settingsStore.update({ onlineStreamEngine: next });
                    onUpdateSettings?.({ onlineStreamEngine: next });
                  }}
                  ariaLabel="Cambiar motor de streaming online"
                >
                  <span
                    >{(settings.onlineStreamEngine ?? 'innertube') === 'innertube'
                      ? 'InnerTube (rápido)'
                      : 'yt-dlp (respaldo)'}</span
                  >
                </NeuButton>
              </div>
            </div>
          </NeuPanel>
        </section>

        <!-- 6. Actualizaciones automáticas (WP30) -->
        <section class="settings-section" data-settings-cat="sistema">
          <NeuPanel variant="raised" padding="md">
            <div class="section-title-wrap">
              <Icon name="download" size={20} />
              <h2 class="section-title">Actualizaciones</h2>
            </div>

            <div class="settings-rows-group">
              <div class="setting-row">
                <div class="setting-text">
                  <span class="setting-name">Buscar actualizaciones al iniciar</span>
                  <span class="setting-hint">
                    Comprueba en segundo plano si hay una nueva versión disponible al abrir CX
                    Player
                  </span>
                </div>
                <NeuToggle
                  checked={settings.autoCheckUpdates ?? settingsStore.autoCheckUpdates}
                  ariaLabel="Buscar actualizaciones al iniciar"
                  onchange={toggleAutoCheckUpdates}
                />
              </div>

              <div class="setting-row">
                <div class="setting-text">
                  <span class="setting-name">Comprobar versión de CX Player</span>
                  <span class="setting-hint">
                    Versión instalada: <span class="mono-text">{installedVersionLabel}</span>
                  </span>
                </div>
                <NeuButton
                  variant="default"
                  size="sm"
                  disabled={updateCheckState === 'checking' || isUpdateBusy}
                  onclick={handleCheckUpdates}
                  ariaLabel="Buscar actualizaciones"
                >
                  <Icon name="refresh" size={14} />
                  <span>
                    {updateCheckState === 'checking' ? 'Comprobando…' : 'Buscar actualizaciones'}
                  </span>
                </NeuButton>
              </div>
            </div>

            {#if showUpdateStatusBox}
              <div
                class="update-status-box"
                class:is-error={updateCheckState === 'error' || updateStage === 'error'}
                class:is-available={Boolean(effectiveUpdateInfo?.available) &&
                  updateCheckState !== 'checking'}
                role="status"
                aria-live="polite"
              >
                {#if updateCheckState === 'checking'}
                  <div class="update-status-row">
                    <span class="update-status-icon is-spinning">
                      <Icon name="refresh" size={15} />
                    </span>
                    <span class="update-status-title">Comprobando…</span>
                  </div>
                {:else if isUpdateBusy}
                  <div class="update-status-row">
                    <div class="update-status-lead">
                      <span class="update-status-icon is-spinning">
                        <Icon name="refresh" size={15} />
                      </span>
                      <span class="update-status-title">
                        {availableVersionLabel
                          ? `Nueva versión ${availableVersionLabel} disponible`
                          : 'Actualizando CX Player'}
                      </span>
                      <span class="update-status-stage">{updateStageLabel}</span>
                    </div>
                    {#if updatePercent !== null}
                      <span class="update-status-percent mono-text">{updatePercent}%</span>
                    {/if}
                  </div>
                  <div
                    class="update-bar"
                    role="progressbar"
                    aria-label="Progreso de descarga e instalación"
                    aria-valuemin={0}
                    aria-valuemax={100}
                    aria-valuenow={updatePercent ?? undefined}
                  >
                    <div
                      class="update-bar-fill"
                      class:is-indeterminate={isUpdateIndeterminate}
                      style:width={isUpdateIndeterminate ? undefined : `${updatePercent ?? 0}%`}
                    ></div>
                  </div>
                {:else if updateCheckState === 'error' || updateStage === 'error'}
                  <div class="update-status-row">
                    <div class="update-status-lead">
                      <span class="update-status-icon is-error">
                        <Icon name="alert-triangle" size={15} />
                      </span>
                      <span class="update-status-title is-error">
                        {updateErrorMsg ?? updateStageLabel}
                      </span>
                    </div>
                    {#if effectiveUpdateInfo?.available}
                      <NeuButton
                        variant="accent"
                        size="sm"
                        onclick={handleInstallUpdateNow}
                        ariaLabel="Instalar ahora"
                      >
                        <Icon name="download" size={14} />
                        <span>Instalar ahora</span>
                      </NeuButton>
                    {/if}
                  </div>
                {:else if effectiveUpdateInfo?.available}
                  <div class="update-status-row">
                    <div class="update-status-lead">
                      <span class="update-status-icon">
                        <Icon name="download" size={15} />
                      </span>
                      <span class="update-status-title">
                        Nueva versión {availableVersionLabel} disponible
                      </span>
                    </div>
                    <NeuButton
                      variant="accent"
                      size="sm"
                      onclick={handleInstallUpdateNow}
                      ariaLabel="Instalar ahora"
                    >
                      <Icon name="download" size={14} />
                      <span>Instalar ahora</span>
                    </NeuButton>
                  </div>
                  {#if effectiveUpdateInfo.body?.trim()}
                    <p class="update-status-notes">{effectiveUpdateInfo.body.trim()}</p>
                  {/if}
                {:else if updateCheckState === 'up-to-date'}
                  <div class="update-status-row">
                    <div class="update-status-lead">
                      <span class="update-status-icon">
                        <Icon name="check" size={15} />
                      </span>
                      <span class="update-status-title">
                        Estás en la última versión ({installedVersionLabel})
                      </span>
                    </div>
                  </div>
                {/if}
              </div>
            {/if}
          </NeuPanel>
        </section>

        <!-- Fase 7 (WP44): secciones de Ajustes v3 agrupadas por categoría de la ventana emergente. -->
        <div class="settings-cat-slot" data-settings-cat="biblioteca">
          <LibrarySettings />
        </div>
        <div class="settings-cat-slot" data-settings-cat="audio">
          <AudioSettings />
        </div>
        <div class="settings-cat-slot" data-settings-cat="apariencia">
          <VisualSettings />
        </div>
        <div class="settings-cat-slot" data-settings-cat="integraciones">
          <IntegrationSettings />
        </div>
        <div class="settings-cat-slot" data-settings-cat="descargas">
          <DownloadSettings />
        </div>

        <!-- 7. Sección Acerca de — Firma de marca con pie obligatorio "made by MauCX" (§0.1, §4.6) -->
        <section class="settings-section about-section" data-settings-cat="acerca">
          <NeuPanel variant="inset" padding="md">
            <div class="about-card">
              <img src={logoUrl} alt="Logo CX Player" class="about-logo" width="64" height="64" />
              <div class="about-info">
                <div class="about-title-row">
                  <h3 class="about-title">CX Player</h3>
                  <span class="version-tag">{installedVersionLabel}</span>
                </div>
                <p class="about-desc">
                  Reproductor de música para Windows con motor de audio Hi-Fi, tres estilos
                  visuales, modo inmersivo con letras sincronizadas, visualizadores FFT y Explorar
                  Online.
                </p>
                <div class="about-credits">
                  <StarIndicator active size={14} />
                  <span class="made-by-signature">made by MauCX</span>
                </div>
              </div>
            </div>
          </NeuPanel>
        </section>
      </main>
    </div>
  </div>
</div>

<style>
  .settings-modal-backdrop {
    position: fixed;
    inset: 0;
    z-index: var(--z-modal);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: var(--space-5);
    background-color: var(--surface-overlay);
    backdrop-filter: blur(8px);
    box-sizing: border-box;
  }

  .settings-shell {
    display: flex;
    flex-direction: column;
    width: min(1040px, 100%);
    height: min(84vh, 760px);
    background-color: var(--surface);
    border-radius: var(--radius-panel);
    box-shadow: var(--neu-raised);
    border: 1px solid var(--divider);
    box-sizing: border-box;
    overflow: hidden;
    animation: ui-pop-in var(--dur-normal) var(--ease-spring);
  }

  .settings-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
    flex-wrap: nowrap;
    flex-shrink: 0;
    padding: var(--space-3) var(--space-5);
    border-bottom: 1px solid var(--divider);
  }

  .settings-header-icon {
    display: inline-flex;
    align-items: center;
    color: var(--dyn-accent);
  }

  .header-right {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    min-width: 0;
  }

  .settings-search-wrap {
    width: min(290px, 42vw);
    flex: 0 1 290px;
  }

  .settings-close-btn {
    width: 34px;
    height: 34px;
    flex-shrink: 0;
    border-radius: var(--radius-round);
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

  .settings-close-btn:hover {
    color: var(--text-primary);
    background-color: var(--surface-row-hover);
  }

  .settings-close-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  .settings-modal-body {
    flex: 1;
    min-height: 0;
    display: flex;
    overflow: hidden;
  }

  .settings-sidebar {
    width: 212px;
    flex-shrink: 0;
    border-right: 1px solid var(--divider);
    padding: var(--space-3);
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 3px;
    box-sizing: border-box;
  }

  .settings-nav-btn {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    width: 100%;
    padding: var(--space-2) var(--space-3);
    border: none;
    outline: none;
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--text-secondary);
    font-family: var(--font-sans);
    font-size: var(--fs-sm);
    font-weight: var(--fw-medium);
    cursor: pointer;
    text-align: left;
    transition:
      background-color var(--dur-fast) var(--ease-out),
      color var(--dur-fast) var(--ease-out);
  }

  .settings-nav-btn:hover {
    background-color: var(--surface-row-hover);
    color: var(--text-primary);
  }

  .settings-nav-btn.is-active {
    background-color: var(--surface-row-active);
    color: var(--dyn-accent);
    font-weight: var(--fw-bold);
  }

  .settings-nav-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .settings-nav-label {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .settings-cat-slot {
    display: contents;
  }

  :global(.settings-cat-slot[hidden]) {
    display: none;
  }

  @media (max-width: 720px) {
    .settings-modal-body {
      flex-direction: column;
    }

    .settings-sidebar {
      width: 100%;
      flex-direction: row;
      overflow-x: auto;
      overflow-y: hidden;
      border-right: none;
      border-bottom: 1px solid var(--divider);
      padding: var(--space-2) var(--space-3);
    }

    .settings-nav-btn {
      width: auto;
      flex-shrink: 0;
    }
  }

  .settings-empty-search {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: var(--space-2);
    padding: var(--space-6);
    border-radius: var(--radius-panel);
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }

  .header-left {
    display: flex;
    align-items: center;
    gap: var(--space-3);
  }

  .settings-main-title {
    font-size: var(--fs-xl);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
    margin: 0;
  }

  .settings-content {
    flex: 1;
    min-width: 0;
    width: 100%;
    padding: var(--space-5) var(--space-6) var(--space-6);
    display: flex;
    flex-direction: column;
    gap: var(--space-5);
    box-sizing: border-box;
    overflow-y: auto;
    overflow-x: hidden;
  }

  .settings-section {
    width: 100%;
  }

  .section-heading-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-bottom: var(--space-2);
    gap: var(--space-3);
    flex-wrap: wrap;
  }

  .header-root-buttons {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  .section-title-wrap {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    color: var(--brand-magenta);
  }

  .section-title {
    font-size: var(--fs-md);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
    margin: 0;
  }

  .section-desc {
    font-size: var(--fs-xs);
    color: var(--text-secondary);
    line-height: 1.5;
    margin: 0 0 var(--space-4) 0;
  }

  .settings-scan-banner-wrap {
    border-radius: var(--radius-control);
    overflow: hidden;
    margin-bottom: var(--space-4);
    box-shadow: var(--neu-inset);
  }

  /* Raíces */
  .roots-list {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    margin-bottom: var(--space-4);
  }

  .empty-roots-box {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: var(--space-3) var(--space-4);
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
    border-radius: var(--radius-control);
  }

  .empty-roots-text {
    font-size: var(--fs-xs);
    color: var(--text-muted);
  }

  .root-card {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: var(--space-2) var(--space-3);
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
    border-radius: var(--radius-control);
    gap: var(--space-3);
  }

  .root-left {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-width: 0;
  }

  .root-icon {
    color: var(--brand-magenta);
    display: flex;
    align-items: center;
    flex-shrink: 0;
  }

  .root-path {
    font-size: var(--fs-xs);
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .mono-text {
    font-family: var(--font-mono);
  }

  .root-actions {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    flex-shrink: 0;
  }

  .root-badge {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
    font-size: 11px;
    font-weight: var(--fw-bold);
    color: var(--text-secondary);
    background-color: var(--divider);
    padding: 2px 8px;
    border-radius: var(--radius-sm);
    flex-shrink: 0;
  }

  .root-badge.is-drive {
    color: var(--brand-magenta-soft);
    background-color: var(--brand-magenta-subtle);
  }

  .root-action-btn {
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
    transition:
      color var(--dur-fast) var(--ease-out),
      transform var(--dur-fast) var(--ease-out);
  }

  .root-action-btn:hover {
    color: var(--text-primary);
    transform: scale(1.1);
  }

  .root-action-btn.is-danger:hover {
    color: var(--status-danger);
  }

  .root-action-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  /* Filas de opciones */
  .settings-rows-group {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
    margin-top: var(--space-4);
  }

  .setting-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
    padding: var(--space-2) 0;
    border-bottom: 1px solid var(--divider);
  }

  .setting-row:last-child {
    border-bottom: none;
    padding-bottom: 0;
  }

  .sub-row {
    padding-top: var(--space-3);
    border-top: 1px solid var(--divider);
  }

  .setting-text {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .setting-name-with-star {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  .setting-name {
    font-size: var(--fs-sm);
    font-weight: var(--fw-medium);
    color: var(--text-primary);
  }

  .setting-hint {
    font-size: var(--fs-xs);
    color: var(--text-muted);
  }

  /* Selector de dispositivo */
  .device-select-wrap {
    min-width: 200px;
  }

  .neu-select {
    width: 100%;
    background-color: var(--surface);
    color: var(--text-primary);
    box-shadow: var(--neu-inset);
    border: 1px solid var(--divider);
    border-radius: var(--radius-control);
    padding: var(--space-2) var(--space-3);
    font-family: var(--font-sans);
    font-size: var(--fs-xs);
    outline: none;
    cursor: pointer;
  }

  .neu-select:focus {
    box-shadow: var(--glow-active);
  }

  /* Control de Preamplificación */
  .preamp-control-group {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    min-width: 180px;
  }

  .preamp-slider-wrap {
    flex: 1;
  }

  .preamp-value {
    font-size: var(--fs-xs);
    color: var(--text-secondary);
    min-width: 44px;
    text-align: right;
  }

  /* Paquetes de biblioteca */
  .pack-status {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    padding: var(--space-3);
    margin: var(--space-2) 0;
    border-radius: var(--radius-control);
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
  }

  .pack-status.is-error .pack-status-title {
    color: var(--status-danger);
  }

  .pack-status-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
  }

  .pack-status-title {
    font-size: var(--fs-sm);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
  }

  .pack-bar {
    height: 6px;
    border-radius: var(--radius-round);
    background-color: var(--divider);
    overflow: hidden;
  }

  .pack-bar-fill {
    height: 100%;
    background-color: var(--brand-magenta);
    border-radius: var(--radius-round);
    transition: width var(--dur-fast) var(--ease-out);
  }

  .pack-current {
    font-size: var(--fs-xs);
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  /* Catálogo Oficial Sincronizable (WP37) */
  .catalog-sync-block {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    margin-top: var(--space-3);
  }

  .catalog-sync-header {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: var(--space-4);
    flex-wrap: wrap;
  }

  .catalog-title-row {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    flex-wrap: wrap;
  }

  .catalog-status-badge {
    display: inline-flex;
    align-items: center;
    padding: 2px 8px;
    border-radius: var(--radius-sm);
    font-family: var(--font-mono);
    font-size: 11px;
    font-weight: var(--fw-bold);
    background-color: var(--divider);
    color: var(--text-secondary);
    font-variant-numeric: tabular-nums;
  }

  .catalog-status-badge.is-accent {
    background-color: var(--brand-magenta-subtle);
    color: var(--text-accent);
  }

  .catalog-status-badge.is-error {
    background-color: var(--surface);
    color: var(--status-danger);
    box-shadow: var(--neu-inset);
  }

  .catalog-sync-actions {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    flex-wrap: wrap;
    flex-shrink: 0;
  }

  .catalog-autosync-row {
    border-bottom: none;
    padding: var(--space-1) 0;
  }

  .catalog-sync-status {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    padding: var(--space-3);
    border-radius: var(--radius-control);
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
  }

  .catalog-sync-status-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
  }

  .catalog-sync-status-text {
    font-size: var(--fs-xs);
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .catalog-sync-error-text {
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
    color: var(--status-danger);
  }

  .catalog-sync-percent {
    font-size: var(--fs-xs);
    font-weight: var(--fw-bold);
    color: var(--text-secondary);
    font-variant-numeric: tabular-nums;
    flex-shrink: 0;
  }

  .catalog-sync-bar {
    height: 6px;
    border-radius: var(--radius-round);
    background-color: var(--divider);
    overflow: hidden;
    position: relative;
  }

  .catalog-sync-bar-fill {
    height: 100%;
    background-color: var(--brand-magenta);
    border-radius: var(--radius-round);
    transition: width var(--dur-fast) var(--ease-out);
  }

  .catalog-sync-bar-fill.is-indeterminate {
    width: 30%;
    position: absolute;
    animation: settings-update-indeterminate 1.4s ease-in-out infinite alternate;
  }

  .catalog-advanced-wrap {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .catalog-advanced-toggle {
    align-self: flex-start;
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
    border: none;
    outline: none;
    background: transparent;
    color: var(--text-secondary);
    font-family: var(--font-sans);
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
    cursor: pointer;
    padding: var(--space-1) 0;
    transition: color var(--dur-fast) var(--ease-out);
  }

  .catalog-advanced-toggle:hover {
    color: var(--text-primary);
  }

  .catalog-advanced-toggle:focus-visible {
    box-shadow: var(--glow-active);
    border-radius: var(--radius-sm);
  }

  .catalog-advanced-panel {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    padding: var(--space-3);
    border-radius: var(--radius-control);
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
  }

  .catalog-field-group {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }

  .catalog-field-label {
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
    color: var(--text-secondary);
  }

  .catalog-field-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    flex-wrap: wrap;
  }

  .catalog-field-actions {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    flex-wrap: wrap;
  }

  .catalog-input {
    flex: 1;
    min-width: 220px;
    background-color: var(--surface);
    color: var(--text-primary);
    box-shadow: var(--neu-inset);
    border: 1px solid var(--divider);
    border-radius: var(--radius-control);
    padding: var(--space-2) var(--space-3);
    font-size: var(--fs-xs);
    outline: none;
    box-sizing: border-box;
  }

  .catalog-input::placeholder {
    color: var(--text-muted);
  }

  .catalog-input:focus {
    box-shadow: var(--glow-active);
  }

  .catalog-dest-path {
    flex: 1;
    min-width: 180px;
    font-size: var(--fs-xs);
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  /* Backup group */
  .backup-actions-group {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  .backup-status-banner {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    font-size: var(--fs-xs);
    font-weight: var(--fw-bold);
    color: var(--brand-magenta-soft);
    background-color: var(--brand-magenta-subtle);
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-control);
    margin-bottom: var(--space-3);
  }

  /* Selectores de píldora */
  .pills-selector {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
    padding: 3px;
    border-radius: var(--radius-control);
    flex-shrink: 0;
  }

  .pill-choice {
    border: none;
    outline: none;
    background: transparent;
    cursor: pointer;
    padding: var(--space-1) var(--space-2);
    border-radius: var(--radius-sm);
    font-family: var(--font-sans);
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
    color: var(--text-secondary);
    transition:
      background-color var(--dur-fast) var(--ease-out),
      color var(--dur-fast) var(--ease-out);
  }

  .pill-choice:hover {
    color: var(--text-primary);
  }

  .pill-choice.is-active {
    background-color: var(--surface);
    color: var(--brand-magenta-soft);
    font-weight: var(--fw-bold);
    box-shadow: var(--neu-raised-sm);
  }

  .pill-choice:focus-visible {
    box-shadow: var(--glow-active);
  }

  /* Sección Acerca de */
  .update-status-box {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    padding: var(--space-3);
    margin-top: var(--space-4);
    border-radius: var(--radius-control);
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
  }

  .update-status-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    flex-wrap: wrap;
  }

  .update-status-lead {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-width: 0;
    flex: 1;
    flex-wrap: wrap;
  }

  .update-status-icon {
    display: inline-flex;
    align-items: center;
    color: var(--text-accent);
    flex-shrink: 0;
  }

  .update-status-icon.is-error {
    color: var(--status-danger);
  }

  .update-status-icon.is-spinning :global(.neu-icon) {
    animation: settings-update-spin 1.6s linear infinite;
  }

  @keyframes settings-update-spin {
    from {
      transform: rotate(0deg);
    }
    to {
      transform: rotate(360deg);
    }
  }

  .update-status-title {
    font-size: var(--fs-xs);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
  }

  .update-status-title.is-error {
    color: var(--status-danger);
  }

  .update-status-stage {
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
    color: var(--text-accent);
  }

  .update-status-percent {
    font-size: var(--fs-xs);
    font-weight: var(--fw-bold);
    color: var(--text-secondary);
    font-variant-numeric: tabular-nums;
  }

  .update-status-notes {
    margin: 0;
    font-size: var(--fs-xs);
    color: var(--text-secondary);
    line-height: 1.45;
    display: -webkit-box;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }

  .update-bar {
    height: 6px;
    border-radius: var(--radius-round);
    background-color: var(--divider);
    overflow: hidden;
    position: relative;
  }

  .update-bar-fill {
    height: 100%;
    background-color: var(--brand-magenta);
    border-radius: var(--radius-round);
    transition: width var(--dur-fast) var(--ease-out);
  }

  .update-bar-fill.is-indeterminate {
    width: 30%;
    position: absolute;
    animation: settings-update-indeterminate 1.4s ease-in-out infinite alternate;
  }

  @keyframes settings-update-indeterminate {
    0% {
      left: 0%;
    }
    100% {
      left: 70%;
    }
  }

  .about-card {
    display: flex;
    align-items: center;
    gap: var(--space-5);
  }

  .about-logo {
    border-radius: var(--radius-round);
    flex-shrink: 0;
  }

  .about-info {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }

  .about-title-row {
    display: flex;
    align-items: baseline;
    gap: var(--space-2);
  }

  .about-title {
    font-size: var(--fs-lg);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
    margin: 0;
  }

  .version-tag {
    font-family: var(--font-mono);
    font-size: var(--fs-xs);
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }

  .about-desc {
    font-size: var(--fs-xs);
    color: var(--text-secondary);
    line-height: 1.5;
    margin: 0;
  }

  .about-credits {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    margin-top: var(--space-2);
  }

  /* Pie obligatorio según §0.1 y §4.6 */
  .made-by-signature {
    font-size: var(--fs-sm);
    font-style: italic;
    color: var(--brand-magenta-soft);
    font-weight: var(--fw-bold);
    letter-spacing: 0.02em;
  }

  :global([data-contrast='high']) .settings-header {
    border-bottom: 1px solid var(--border-contrast);
  }

  :global([data-contrast='high']) .root-card {
    border: 1px solid var(--border-contrast);
  }

  :global([data-contrast='high']) .pills-selector {
    border: 1px solid var(--border-contrast);
  }

  :global([data-contrast='high']) .neu-select {
    border: 1px solid var(--border-contrast);
  }

  :global([data-contrast='high']) .update-status-box,
  :global([data-contrast='high']) .catalog-sync-status,
  :global([data-contrast='high']) .catalog-advanced-panel,
  :global([data-contrast='high']) .catalog-input {
    border: 1px solid var(--border-contrast);
  }

  /* Retro JP: panel de instrumentos con selectores en cápsula y separadores arquitectónicos */
  :global([data-style='retro-jp']) .settings-header {
    background-color: var(--surface-elevated);
    border-bottom: 1.5px solid var(--divider);
  }

  :global([data-style='retro-jp']) .settings-main-title {
    font-size: var(--fs-lg);
    text-transform: uppercase;
    letter-spacing: 0.06em;
  }

  :global([data-style='retro-jp']) .section-heading-row {
    padding-bottom: var(--space-3);
    border-bottom: 1.5px solid var(--divider);
    margin-bottom: var(--space-3);
  }

  :global([data-style='retro-jp']) .section-title {
    font-family: var(--font-mono);
    font-size: var(--fs-sm);
    text-transform: uppercase;
    letter-spacing: 0.07em;
  }

  :global([data-style='retro-jp']) .setting-row {
    border-bottom: 1.5px solid var(--divider);
  }

  :global([data-style='retro-jp']) .setting-row:last-child {
    border-bottom: none;
  }

  :global([data-style='retro-jp']) .sub-row {
    border-top: 1.5px solid var(--divider);
  }

  :global([data-style='retro-jp']) .settings-scan-banner-wrap,
  :global([data-style='retro-jp']) .empty-roots-box,
  :global([data-style='retro-jp']) .root-card,
  :global([data-style='retro-jp']) .pack-status,
  :global([data-style='retro-jp']) .update-status-box,
  :global([data-style='retro-jp']) .catalog-sync-status,
  :global([data-style='retro-jp']) .catalog-advanced-panel {
    box-shadow: none;
    border: var(--border-retro);
    background-color: var(--surface);
    border-radius: var(--radius-panel);
  }

  :global([data-style='retro-jp']) .catalog-status-badge {
    border-radius: 999px;
    border: 1px solid var(--divider);
    background-color: var(--surface-elevated);
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }

  :global([data-style='retro-jp']) .catalog-status-badge.is-accent {
    border-color: var(--brand-magenta);
    background-color: var(--brand-magenta-subtle);
    color: var(--text-accent);
  }

  :global([data-style='retro-jp']) .catalog-status-badge.is-error {
    box-shadow: none;
    border-color: var(--status-danger);
    color: var(--status-danger);
  }

  :global([data-style='retro-jp']) .catalog-input {
    box-shadow: none;
    border: var(--control-border);
    border-color: var(--text-secondary);
    background-color: var(--surface-elevated);
    border-radius: 999px;
  }

  :global([data-style='retro-jp']) .catalog-input:focus,
  :global([data-style='retro-jp']) .catalog-input:focus-visible {
    box-shadow: var(--glow-active);
    border-color: var(--brand-magenta);
  }

  :global([data-style='retro-jp']) .catalog-advanced-toggle {
    font-family: var(--font-mono);
    text-transform: uppercase;
    letter-spacing: 0.05em;
  }

  :global([data-style='retro-jp']) .root-badge {
    border-radius: 999px;
    border: 1px solid var(--divider);
    background-color: var(--surface-elevated);
    font-family: var(--font-mono);
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }

  :global([data-style='retro-jp']) .root-badge.is-drive {
    border-color: var(--brand-magenta);
    background-color: var(--brand-magenta-subtle);
    color: var(--text-accent);
  }

  :global([data-style='retro-jp']) .root-action-btn {
    border: 1px solid transparent;
  }

  :global([data-style='retro-jp']) .root-action-btn:hover {
    border-color: var(--divider);
    background-color: var(--surface-elevated);
  }

  :global([data-style='retro-jp']) .neu-select {
    box-shadow: none;
    border: var(--control-border);
    border-color: var(--text-secondary);
    background-color: var(--surface);
    border-radius: 999px;
    font-family: var(--font-mono);
    transition: border-color var(--dur-fast) var(--ease-out);
  }

  :global([data-style='retro-jp']) .neu-select:focus,
  :global([data-style='retro-jp']) .neu-select:focus-visible {
    box-shadow: var(--glow-active);
    border-color: var(--brand-magenta);
  }

  :global([data-style='retro-jp']) .pills-selector {
    box-shadow: none;
    border: var(--control-border);
    border-color: var(--text-secondary);
    background-color: var(--surface);
    border-radius: 999px;
    padding: 3px;
  }

  :global([data-style='retro-jp']) .pills-selector[role='radiogroup'] {
    border-color: var(--brand-magenta);
    box-shadow: 2px 2px 0 0 var(--shadow-hard);
  }

  :global([data-style='retro-jp']) .pill-choice {
    border-radius: 999px;
    padding: var(--space-1) var(--space-3);
    font-family: var(--font-mono);
    letter-spacing: 0.03em;
  }

  :global([data-style='retro-jp']) .pill-choice.is-active {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    box-shadow: none;
    font-weight: var(--fw-bold);
  }

  :global([data-style='retro-jp']) .pill-choice:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='retro-jp']) .pack-bar,
  :global([data-style='retro-jp']) .update-bar,
  :global([data-style='retro-jp']) .catalog-sync-bar {
    border: 1px solid var(--divider);
    background-color: var(--surface-elevated);
  }

  :global([data-style='retro-jp']) .update-status-box.is-available {
    border-color: var(--brand-magenta);
  }

  :global([data-style='retro-jp']) .update-status-box.is-error {
    border-color: var(--status-danger);
  }

  :global([data-style='retro-jp']) .update-status-percent {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    padding: 1px 8px;
    border-radius: 999px;
  }

  @media (prefers-reduced-motion: reduce) {
    .update-status-icon.is-spinning :global(.neu-icon),
    .update-bar-fill.is-indeterminate,
    .catalog-sync-bar-fill.is-indeterminate {
      animation: none;
    }

    .update-bar-fill,
    .catalog-sync-bar-fill {
      transition: none;
    }
  }

  :global([data-style='retro-jp']) .backup-status-banner {
    border: 1.5px solid var(--brand-magenta);
    border-radius: var(--radius-panel);
    color: var(--text-accent);
    font-family: var(--font-mono);
  }

  :global([data-style='retro-jp']) .about-logo {
    border: 1.5px solid var(--divider);
  }

  :global([data-style='retro-jp']) .version-tag {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    padding: 1px 8px;
    border-radius: 999px;
    font-weight: var(--fw-bold);
  }

  :global([data-style='retro-jp']) .made-by-signature {
    color: var(--text-accent);
    font-family: var(--font-mono);
    font-style: normal;
    letter-spacing: 0.06em;
  }

  /* B&W: paneles editoriales en rejilla 1px, selectores afilados 0px-2px e inversión binaria */
  :global([data-style='bw']) .settings-header {
    background-color: var(--surface);
    border-bottom: 1px solid var(--divider);
  }

  :global([data-style='bw']) .settings-main-title {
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

  :global([data-style='bw'][data-contrast='high']) .settings-main-title {
    -webkit-text-stroke: 0px transparent;
    -webkit-text-fill-color: var(--text-primary);
    color: var(--text-primary);
  }

  :global([data-style='bw']) .section-heading-row {
    padding-bottom: var(--space-3);
    border-bottom: 1px solid var(--divider);
    margin-bottom: var(--space-3);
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

  :global([data-style='bw']) .setting-row {
    border-bottom: 1px solid var(--divider);
  }

  :global([data-style='bw']) .setting-row:last-child {
    border-bottom: none;
  }

  :global([data-style='bw']) .sub-row {
    border-top: 1px solid var(--divider);
  }

  :global([data-style='bw']) .settings-scan-banner-wrap,
  :global([data-style='bw']) .empty-roots-box,
  :global([data-style='bw']) .root-card,
  :global([data-style='bw']) .pack-status,
  :global([data-style='bw']) .update-status-box,
  :global([data-style='bw']) .catalog-sync-status,
  :global([data-style='bw']) .catalog-advanced-panel {
    box-shadow: none;
    border: 1px solid var(--divider);
    background-color: var(--surface);
    border-radius: var(--radius-panel);
  }

  :global([data-style='bw']) .catalog-status-badge {
    border-radius: var(--radius-sm);
    border: 1px solid var(--divider);
    background-color: var(--surface-elevated);
    color: var(--text-secondary);
    text-transform: uppercase;
    letter-spacing: 0.06em;
  }

  :global([data-style='bw']) .catalog-status-badge.is-accent {
    border-color: var(--surface-contrast);
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
  }

  :global([data-style='bw']) .catalog-status-badge.is-error {
    box-shadow: none;
    border-color: var(--border-contrast);
    border-style: dashed;
    color: var(--status-danger);
  }

  :global([data-style='bw']) .catalog-input {
    box-shadow: none;
    border: 1px solid var(--divider);
    background-color: var(--surface);
    border-radius: var(--radius-control);
  }

  :global([data-style='bw']) .catalog-input:focus,
  :global([data-style='bw']) .catalog-input:focus-visible {
    box-shadow: var(--glow-active);
    border-color: var(--border-contrast);
  }

  :global([data-style='bw']) .catalog-advanced-toggle {
    font-family: var(--font-mono);
    text-transform: uppercase;
    letter-spacing: 0.06em;
    transition: none;
  }

  :global([data-style='bw']) .root-icon {
    color: var(--text-primary);
  }

  :global([data-style='bw']) .root-badge {
    border-radius: var(--radius-sm);
    border: 1px solid var(--divider);
    background-color: var(--surface-elevated);
    color: var(--text-secondary);
    font-family: var(--font-mono);
    text-transform: uppercase;
    letter-spacing: 0.06em;
  }

  :global([data-style='bw']) .root-badge.is-drive {
    border-color: var(--surface-contrast);
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
  }

  :global([data-style='bw']) .root-action-btn {
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    transition: none;
  }

  :global([data-style='bw']) .root-action-btn:hover,
  :global([data-style='bw']) .root-action-btn.is-danger:hover {
    border-color: var(--surface-contrast);
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    transform: none;
  }

  :global([data-style='bw']) .root-action-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='bw']) .neu-select {
    box-shadow: none;
    border: 1px solid var(--divider);
    background-color: var(--surface);
    border-radius: var(--radius-control);
    font-family: var(--font-mono);
  }

  :global([data-style='bw']) .neu-select:focus,
  :global([data-style='bw']) .neu-select:focus-visible {
    box-shadow: var(--glow-active);
    border-color: var(--border-contrast);
  }

  :global([data-style='bw']) .pills-selector {
    box-shadow: none;
    border: 1px solid var(--divider);
    background-color: var(--surface);
    border-radius: var(--radius-control);
    padding: 2px;
    gap: 2px;
  }

  :global([data-style='bw']) .pills-selector[role='radiogroup'] {
    border-color: var(--border-contrast);
  }

  :global([data-style='bw']) .pill-choice {
    border-radius: var(--radius-sm);
    padding: var(--space-1) var(--space-3);
    font-family: var(--font-mono);
    text-transform: uppercase;
    letter-spacing: 0.05em;
    transition: none;
  }

  :global([data-style='bw']) .pill-choice:hover {
    background-color: var(--surface-row-hover);
    color: var(--text-primary);
  }

  :global([data-style='bw']) .pill-choice.is-active {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    box-shadow: none;
    font-weight: var(--fw-bold);
  }

  :global([data-style='bw']) .pill-choice:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='bw']) .pack-bar,
  :global([data-style='bw']) .update-bar,
  :global([data-style='bw']) .catalog-sync-bar {
    border-radius: var(--radius-sm);
    border: 1px solid var(--divider);
    background-color: var(--surface-elevated);
  }

  :global([data-style='bw']) .pack-bar-fill,
  :global([data-style='bw']) .update-bar-fill,
  :global([data-style='bw']) .catalog-sync-bar-fill {
    border-radius: var(--radius-sm);
    background-color: var(--surface-contrast);
  }

  :global([data-style='bw']) .update-status-box.is-available {
    border-color: var(--border-contrast);
  }

  :global([data-style='bw']) .update-status-box.is-error {
    border-color: var(--border-contrast);
    border-style: dashed;
  }

  :global([data-style='bw']) .update-status-percent {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    padding: 1px 6px;
    border-radius: var(--radius-sm);
  }

  :global([data-style='bw']) .backup-status-banner {
    border: 1px solid var(--border-contrast);
    border-radius: var(--radius-sm);
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    font-family: var(--font-mono);
    text-transform: uppercase;
    letter-spacing: 0.05em;
  }

  :global([data-style='bw']) .about-logo {
    border: 1px solid var(--divider);
    border-radius: var(--radius-sm);
  }

  :global([data-style='bw']) .version-tag {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    padding: 1px 6px;
    border-radius: var(--radius-sm);
    font-weight: var(--fw-bold);
  }

  :global([data-style='bw']) .made-by-signature {
    color: var(--text-primary);
    font-family: var(--font-mono);
    font-style: normal;
    text-transform: uppercase;
    letter-spacing: 0.08em;
  }
</style>
