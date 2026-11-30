<script lang="ts">
  import type {
    LibraryScanEvent,
    Root,
    Settings,
    UiStyle,
    UpdateInfo,
    UpdateProgressEvent,
    VisualizerMode,
  } from '../lib/ipc/types';
  import { appCheckUpdate, appInstallUpdate, pickFolderDialog } from '../lib/ipc';
  import { libraryStore, playerStore, settingsStore } from '../lib/stores';
  import NeuPanel from '../lib/components/NeuPanel.svelte';
  import NeuButton from '../lib/components/NeuButton.svelte';
  import NeuToggle from '../lib/components/NeuToggle.svelte';
  import NeuSlider from '../lib/components/NeuSlider.svelte';
  import ThemeSwitch from '../lib/components/ThemeSwitch.svelte';
  import Icon from '../lib/components/Icon.svelte';
  import StarIndicator from '../lib/components/StarIndicator.svelte';
  import ScanProgressBanner from '../lib/components/ScanProgressBanner.svelte';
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

  let isAdding = $state(false);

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
</script>

<div class="settings-shell">
  <!-- Cabecera de Ajustes con botón volver -->
  <header class="settings-header">
    <div class="header-left">
      <NeuButton variant="default" size="sm" onclick={onClose} ariaLabel="Volver a la biblioteca">
        <Icon name="arrow-left" size={16} />
        <span>Volver a Biblioteca</span>
      </NeuButton>
      <h1 class="settings-main-title">Ajustes</h1>
    </div>
  </header>

  <!-- Contenido de Ajustes en secciones neumórficas -->
  <main class="settings-content">
    <!-- 1. Raíces de Biblioteca y Fuentes en la Nube -->
    <section class="settings-section">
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
            <span class="setting-hint">Vigila cambios en carpetas locales y respaldo en Drive</span>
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
      </NeuPanel>
    </section>

    <!-- 2. Audio y Normalización (v1.0) -->
    <section class="settings-section">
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
              <span class="setting-hint">Selecciona la interfaz de sonido activa en Windows</span>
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
                {(settings.replaygainPreampDb ?? 0) >= 0 ? '+' : ''}{settings.replaygainPreampDb ??
                  0} dB
              </span>
            </div>
          </div>
        </div>
      </NeuPanel>
    </section>

    <!-- 3. Apariencia, Escala y Sistema de Diseño -->
    <section class="settings-section">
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

          <!-- Mini-Player Always-on-top -->
          <div class="setting-row">
            <div class="setting-text">
              <span class="setting-name">Mini-Player siempre visible (Always-on-top)</span>
              <span class="setting-hint">
                Mantiene la ventana flotante del Mini-Player fija por encima de otras aplicaciones
              </span>
            </div>
            <NeuToggle
              checked={settings.miniPlayerAlwaysOnTop ?? true}
              ariaLabel="Mini-Player siempre visible"
              onchange={toggleAlwaysOnTop}
            />
          </div>

          <!-- Estilo visual (Neumorfismo CX / Retro JP) -->
          <div class="setting-row">
            <div class="setting-text">
              <span class="setting-name">Estilo visual</span>
              <span class="setting-hint">
                Elige entre el neumorfismo táctil CX y la consola Retro JP (compatible con Luz y
                Sombra)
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
    <section class="settings-section">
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
              <span class="setting-hint">Guarda o restaura listas y configuraciones completas</span>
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
                {settings.backupPath ? settings.backupPath : 'Ruta por defecto (carpeta de música)'}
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
    <section class="settings-section">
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
      </NeuPanel>
    </section>

    <!-- 6. Actualizaciones automáticas (WP30) -->
    <section class="settings-section">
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
                Comprueba en segundo plano si hay una nueva versión disponible al abrir CX Player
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

    <!-- 7. Sección Acerca de — Firma de marca con pie obligatorio "made by MauCX" (§0.1, §4.6) -->
    <section class="settings-section about-section">
      <NeuPanel variant="inset" padding="md">
        <div class="about-card">
          <img src={logoUrl} alt="Logo CX Player" class="about-logo" width="64" height="64" />
          <div class="about-info">
            <div class="about-title-row">
              <h3 class="about-title">CX Player</h3>
              <span class="version-tag">{installedVersionLabel}</span>
            </div>
            <p class="about-desc">
              Reproductor personal de audio para Windows con sonido de alta fidelidad, organización
              fluida y estética neumórfica artesanal.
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

<style>
  .settings-shell {
    display: flex;
    flex-direction: column;
    height: 100%;
    width: 100%;
    background-color: var(--surface);
    box-sizing: border-box;
    overflow-y: auto;
    overflow-x: hidden;
  }

  .settings-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: var(--space-4) var(--space-6);
    border-bottom: 1px solid var(--divider);
  }

  .header-left {
    display: flex;
    align-items: center;
    gap: var(--space-4);
  }

  .settings-main-title {
    font-size: var(--fs-xl);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
    margin: 0;
  }

  .settings-content {
    flex: 1;
    max-width: 840px;
    width: 100%;
    margin: 0 auto;
    padding: var(--space-5) var(--space-6) var(--space-7);
    display: flex;
    flex-direction: column;
    gap: var(--space-5);
    box-sizing: border-box;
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

  :global([data-contrast='high']) .update-status-box {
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
  :global([data-style='retro-jp']) .update-status-box {
    box-shadow: none;
    border: var(--border-retro);
    background-color: var(--surface);
    border-radius: var(--radius-panel);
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
  :global([data-style='retro-jp']) .update-bar {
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
    .update-bar-fill.is-indeterminate {
      animation: none;
    }

    .update-bar-fill {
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
</style>
