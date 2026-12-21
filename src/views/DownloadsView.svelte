<script lang="ts">
  import {
    DOWNLOAD_MAX_PLAYLIST_ENTRIES,
    DOWNLOAD_TOOL_SPECS,
    formatDurationMs,
    formatEtaSeconds,
    formatSpeedBps,
    pickFolderDialog,
  } from '../lib/ipc';
  import type { DownloadItem, DownloadStatus, ProbeResult } from '../lib/ipc';
  import { downloadsStore, playlistsStore, settingsStore } from '../lib/stores';
  import Icon from '../lib/components/Icon.svelte';
  import NeuButton from '../lib/components/NeuButton.svelte';
  import NeuInput from '../lib/components/NeuInput.svelte';
  import NeuPanel from '../lib/components/NeuPanel.svelte';

  interface Props {
    onGoToSettings?: () => void;
    onOpenTrack?: (trackId: number) => void;
  }

  let { onGoToSettings, onOpenTrack }: Props = $props();

  let urlInput = $state('');
  let selectedUrls = $state<Set<string>>(new Set());
  let customDestDir = $state<string | null>(null);
  let playlistSelection = $state<string>('');
  let autoPlaylistName = $state('');
  let lastProbeRef: ProbeResult | null = null;

  const dlSettings = $derived(settingsStore.downloads);
  const isEnabled = $derived(dlSettings.enabled);
  const isDisclaimerAccepted = $derived(dlSettings.disclaimerAccepted);
  const toolsStatus = $derived(downloadsStore.toolsStatus);
  const toolsReady = $derived(downloadsStore.toolsReady);
  const isInstallingTools = $derived(downloadsStore.isInstallingTools);
  const toolsProgress = $derived(downloadsStore.toolsProgress);
  const toolsError = $derived(downloadsStore.toolsError);
  const staleWarning = $derived(downloadsStore.staleWarning);

  const probeResult = $derived(downloadsStore.probeResult);
  const isProbing = $derived(downloadsStore.isProbing);
  const probeError = $derived(downloadsStore.probeError);
  const activeItems = $derived(downloadsStore.activeItems);
  const historyItems = $derived(downloadsStore.historyItems);
  const isStarting = $derived(downloadsStore.isStarting);
  const actionError = $derived(downloadsStore.actionError);

  const manualPlaylists = $derived(playlistsStore.playlists.filter((p) => p.rulesJson === null));
  const effectiveDestDir = $derived(customDestDir ?? dlSettings.destDir);
  const selectedCount = $derived(selectedUrls.size);

  // Sincroniza herramientas y cola solo cuando descargas está activado
  $effect(() => {
    if (isEnabled && isDisclaimerAccepted) {
      void downloadsStore.syncIfEnabled();
    }
  });

  // Cuando llega un nuevo resultado de sondeo, selecciona todas sus entradas por defecto
  $effect(() => {
    const res = probeResult;
    if (res !== lastProbeRef) {
      lastProbeRef = res;
      if (res) {
        selectedUrls = new Set(res.entries.map((entry) => entry.url));
        const cleanTitle = res.title.trim();
        autoPlaylistName = cleanTitle;
        playlistSelection = res.isPlaylist && cleanTitle.length > 0 ? '__auto__' : '';
      } else {
        selectedUrls = new Set();
        autoPlaylistName = '';
        playlistSelection = '';
      }
    }
  });

  async function handleEnableDownloads(): Promise<void> {
    await settingsStore.updateDownloads({ enabled: true });
    if (settingsStore.downloads.disclaimerAccepted) {
      await downloadsStore.syncIfEnabled();
    }
  }

  async function handleAcceptDisclaimer(): Promise<void> {
    await settingsStore.updateDownloads({ disclaimerAccepted: true });
    await downloadsStore.syncIfEnabled();
  }

  async function handleInstallOrUpdateTools(): Promise<void> {
    await downloadsStore.installTools();
  }

  async function handleProbeSubmit(e?: SubmitEvent): Promise<void> {
    e?.preventDefault();
    if (!urlInput.trim() || isProbing) return;
    await downloadsStore.probe(urlInput);
  }

  function toggleEntry(url: string): void {
    const next = new Set(selectedUrls);
    if (next.has(url)) {
      next.delete(url);
    } else {
      next.add(url);
    }
    selectedUrls = next;
  }

  function selectAllEntries(): void {
    if (!probeResult) return;
    selectedUrls = new Set(probeResult.entries.map((e) => e.url));
  }

  function selectNoEntries(): void {
    selectedUrls = new Set();
  }

  async function handlePickDestDir(): Promise<void> {
    const picked = await pickFolderDialog();
    if (picked) {
      customDestDir = picked;
    }
  }

  function handleResetDestDir(): void {
    customDestDir = null;
  }

  function handlePlaylistSelect(e: Event): void {
    playlistSelection = (e.target as HTMLSelectElement).value;
  }

  async function handleStartDownload(): Promise<void> {
    if (!probeResult || selectedUrls.size === 0 || isStarting) return;
    const orderedUrls = probeResult.entries
      .map((entry) => entry.url)
      .filter((u) => selectedUrls.has(u));
    if (orderedUrls.length === 0) return;

    let resolvedPlaylistId: number | null = null;
    if (playlistSelection === '__auto__') {
      const desiredName =
        autoPlaylistName.trim() || probeResult.title.trim() || 'Playlist importada';
      const existing = manualPlaylists.find(
        (p) => p.name.trim().toLowerCase() === desiredName.toLowerCase(),
      );
      if (existing) {
        resolvedPlaylistId = existing.id;
      } else {
        try {
          const createdPlaylist = await playlistsStore.create(desiredName);
          resolvedPlaylistId = createdPlaylist.id;
        } catch (err) {
          downloadsStore.actionError =
            err instanceof Error && err.message
              ? err.message
              : `No se pudo crear la playlist «${desiredName}».`;
          return;
        }
      }
    } else if (playlistSelection !== '') {
      const parsed = Number(playlistSelection);
      if (Number.isFinite(parsed) && parsed > 0) {
        resolvedPlaylistId = parsed;
      }
    }

    const created = await downloadsStore.start({
      urls: orderedUrls,
      destDir: effectiveDestDir,
      playlistId: resolvedPlaylistId,
    });
    if (created.length > 0) {
      downloadsStore.clearProbe();
      urlInput = '';
    }
  }

  function statusLabel(status: DownloadStatus): string {
    switch (status) {
      case 'queued':
        return 'En cola';
      case 'probing':
        return 'Analizando';
      case 'downloading':
        return 'Descargando';
      case 'processing':
        return 'Etiquetando';
      case 'done':
        return 'Completada';
      case 'error':
        return 'Error';
      case 'cancelled':
        return 'Cancelada';
    }
  }

  function toolsPhaseLabel(phase: string): string {
    switch (phase) {
      case 'checking':
        return 'Consultando versión…';
      case 'downloading':
        return 'Descargando…';
      case 'verifying':
        return 'Verificando SHA-256…';
      case 'extracting':
        return 'Extrayendo…';
      case 'done':
        return 'Instalado';
      case 'error':
        return 'Error';
      default:
        return phase;
    }
  }

  function formatPercent(percent: number | null | undefined): string {
    if (percent === null || percent === undefined || !Number.isFinite(percent)) return '—';
    return `${Math.max(0, Math.min(100, Math.round(percent)))}%`;
  }

  function progressWidth(item: DownloadItem): string {
    if (item.percent !== null && Number.isFinite(item.percent)) {
      return `${Math.max(0, Math.min(100, item.percent))}%`;
    }
    if (item.status === 'processing' || item.status === 'done') return '100%';
    return '0%';
  }
</script>

<section class="downloads-view" aria-label="Descargas">
  <header class="downloads-header">
    <div class="header-title-group">
      <div class="title-row">
        <Icon name="download" size={22} />
        <h1 class="view-title">Descargas</h1>
      </div>
      <p class="view-subtitle">Audio M4A/AAC directo a tu biblioteca</p>
    </div>

    <div class="header-actions">
      {#if onGoToSettings}
        <NeuButton
          variant="default"
          size="sm"
          onclick={onGoToSettings}
          ariaLabel="Abrir ajustes de descargas"
        >
          <Icon name="gear" size={14} />
          <span>Ajustes</span>
        </NeuButton>
      {/if}
    </div>
  </header>

  <div class="downloads-body">
    <!-- Estado 1: Sin activar -->
    {#if !isEnabled}
      <NeuPanel variant="raised" padding="lg" class="state-card">
        <div class="state-icon">
          <Icon name="download" size={32} />
        </div>
        <h2 class="state-title">Las descargas están desactivadas</h2>
        <p class="state-desc">
          Por privacidad, CX Player no descarga herramientas externas ni abre conexiones de red para
          descargas hasta que lo actives explícitamente.
        </p>
        <p class="state-hint">
          Al activarlo podrás descargar audio de URLs compatibles con yt-dlp en formato M4A/AAC,
          etiquetarlo y añadirlo a tu biblioteca local.
        </p>
        <div class="state-actions">
          <NeuButton
            variant="accent"
            size="md"
            onclick={handleEnableDownloads}
            ariaLabel="Activar descargas"
          >
            <Icon name="check" size={16} />
            <span>Activar descargas</span>
          </NeuButton>
          {#if onGoToSettings}
            <NeuButton
              variant="default"
              size="md"
              onclick={onGoToSettings}
              ariaLabel="Ir a Ajustes"
            >
              <Icon name="gear" size={16} />
              <span>Ir a Ajustes</span>
            </NeuButton>
          {/if}
        </div>
      </NeuPanel>

      <!-- Estado 2: Aviso legal de primer uso -->
    {:else if !isDisclaimerAccepted}
      <NeuPanel variant="raised" padding="lg" class="state-card">
        <div class="state-icon is-warning">
          <Icon name="alert-triangle" size={32} />
        </div>
        <h2 class="state-title">Aviso de responsabilidad antes de empezar</h2>
        <p class="state-desc">
          Eres responsable de tener derecho a descargar este contenido; respeta los términos de cada
          sitio.
        </p>
        <p class="state-hint">
          Los términos de servicio de sitios de terceros (como YouTube) pueden prohibir la descarga
          salvo donde ellos lo permitan expresamente. CX Player no elude protecciones DRM ni
          restricciones de acceso.
        </p>
        <div class="state-actions">
          <NeuButton
            variant="accent"
            size="md"
            onclick={handleAcceptDisclaimer}
            ariaLabel="Aceptar aviso de responsabilidad"
          >
            <Icon name="check" size={16} />
            <span>Entiendo y acepto</span>
          </NeuButton>
        </div>
      </NeuPanel>

      <!-- Estado 3: Herramientas no instaladas / instalando -->
    {:else if !toolsReady || isInstallingTools}
      <NeuPanel variant="raised" padding="lg" class="tools-card">
        <div class="tools-header">
          <div class="title-row">
            <Icon name="download" size={20} />
            <h2 class="section-heading">Herramientas externas necesarias</h2>
          </div>
          <p class="section-desc">
            CX Player no incluye estos binarios en el instalador. Se descargan bajo demanda en tu
            carpeta de usuario y se verifica su integridad SHA-256 antes de ejecutarlos.
          </p>
        </div>

        <div class="tools-specs-list" role="list" aria-label="Herramientas requeridas">
          {#each DOWNLOAD_TOOL_SPECS as spec (spec.id)}
            {@const info = spec.id === 'ytdlp' ? toolsStatus?.ytdlp : toolsStatus?.jsRuntime}
            <div class="tool-spec-row" role="listitem">
              <div class="tool-spec-main">
                <span class="tool-name">{spec.name}</span>
                <span class="tool-meta mono-text">{spec.origin}</span>
              </div>
              <div class="tool-spec-tags">
                <span class="meta-pill mono-text">{spec.approxSizeLabel}</span>
                <span class="meta-pill">{spec.license}</span>
                <span class="meta-pill" class:is-installed={info?.installed}>
                  {info?.installed ? `v${info.version ?? 'instalada'}` : 'No instalada'}
                </span>
              </div>
            </div>
          {/each}
        </div>

        {#if isInstallingTools && toolsProgress}
          <div class="tools-progress-box" role="status" aria-live="polite">
            <div class="progress-head">
              <span class="progress-label">
                {toolsProgress.tool === 'ytdlp' ? 'yt-dlp' : 'QuickJS'} ·
                {toolsProgress.message ?? toolsPhaseLabel(toolsProgress.phase)}
              </span>
              <span class="mono-text">{formatPercent(toolsProgress.percent)}</span>
            </div>
            <div
              class="progress-track"
              role="progressbar"
              aria-label="Progreso de instalación de herramientas"
              aria-valuemin={0}
              aria-valuemax={100}
              aria-valuenow={toolsProgress.percent ?? 0}
            >
              <div
                class="progress-fill"
                style:width={`${Math.max(0, Math.min(100, toolsProgress.percent ?? 15))}%`}
              ></div>
            </div>
          </div>
        {:else if isInstallingTools}
          <div class="tools-progress-box" role="status" aria-live="polite">
            <span class="progress-label">Preparando instalación de herramientas…</span>
          </div>
        {/if}

        {#if toolsError}
          <div class="inline-alert is-error" role="alert">
            <Icon name="alert-triangle" size={16} />
            <span>{toolsError}</span>
          </div>
        {/if}

        <div class="state-actions">
          <NeuButton
            variant="accent"
            size="md"
            disabled={isInstallingTools}
            onclick={handleInstallOrUpdateTools}
            ariaLabel="Instalar herramientas de descarga"
          >
            <Icon name="download" size={16} />
            <span>{isInstallingTools ? 'Instalando…' : 'Instalar yt-dlp y QuickJS'}</span>
          </NeuButton>
        </div>
      </NeuPanel>
    {:else}
      <!-- Aviso de herramientas desactualizadas (> 30 días) -->
      {#if staleWarning}
        <div class="inline-alert is-warning" role="status">
          <div class="alert-lead">
            <Icon name="alert-triangle" size={16} />
            <span>
              Tu versión de <strong>yt-dlp</strong> ({toolsStatus?.ytdlp.version ?? 'instalada'})
              tiene más de 30 días. Actualízala para mantener compatibilidad.
            </span>
          </div>
          <NeuButton
            variant="default"
            size="sm"
            disabled={isInstallingTools}
            onclick={handleInstallOrUpdateTools}
            ariaLabel="Actualizar herramientas"
          >
            <Icon name="refresh" size={14} />
            <span>Actualizar</span>
          </NeuButton>
        </div>
      {/if}

      <!-- Estado 4: Formulario de URL (Vacío / entrada) -->
      <NeuPanel variant="raised" padding="md" class="probe-panel">
        <form class="probe-form" onsubmit={handleProbeSubmit}>
          <div class="probe-input-grow">
            <NeuInput
              bind:value={urlInput}
              type="url"
              placeholder="https://… (pega una URL compatible con yt-dlp)"
              ariaLabel="URL compatible con yt-dlp"
              clearable
              disabled={isProbing}
            >
              <Icon name="external-link" size={16} />
            </NeuInput>
          </div>
          <NeuButton
            type="submit"
            variant="accent"
            size="md"
            disabled={isProbing || urlInput.trim().length === 0}
            ariaLabel="Sondear URL"
          >
            <Icon name={isProbing ? 'refresh' : 'search'} size={16} />
            <span>{isProbing ? 'Sondeando…' : 'Sondear'}</span>
          </NeuButton>
        </form>

        <!-- Estado 5: Sondeando -->
        {#if isProbing}
          <div class="probing-banner" role="status" aria-live="polite">
            <Icon name="refresh" size={16} />
            <span>Analizando URL y leyendo metadatos disponibles…</span>
          </div>
        {/if}

        {#if probeError}
          <div class="inline-alert is-error" role="alert">
            <Icon name="alert-triangle" size={16} />
            <span>{probeError}</span>
          </div>
        {/if}

        {#if actionError}
          <div class="inline-alert is-error" role="alert">
            <Icon name="alert-triangle" size={16} />
            <span>{actionError}</span>
          </div>
        {/if}

        <!-- Estado 6: Previsualización (pista individual o lista con selección múltiple) -->
        {#if probeResult}
          <div class="preview-block">
            <div class="preview-header">
              <div class="preview-title-wrap">
                <span class="preview-badge">
                  {probeResult.isPlaylist ? 'Lista' : 'Pista individual'}
                </span>
                <h2 class="preview-title">{probeResult.title}</h2>
                <span class="preview-count mono-text">
                  {selectedCount} / {probeResult.entries.length} seleccionadas
                </span>
              </div>

              <div class="preview-header-actions">
                {#if probeResult.entries.length > 1}
                  <NeuButton
                    variant="default"
                    size="sm"
                    onclick={selectAllEntries}
                    ariaLabel="Seleccionar todas"
                  >
                    <span>Todas</span>
                  </NeuButton>
                  <NeuButton
                    variant="default"
                    size="sm"
                    onclick={selectNoEntries}
                    ariaLabel="Deseleccionar todas"
                  >
                    <span>Ninguna</span>
                  </NeuButton>
                {/if}
                <NeuButton
                  variant="ghost"
                  size="sm"
                  onclick={() => downloadsStore.clearProbe()}
                  ariaLabel="Cerrar previsualización"
                >
                  <Icon name="close" size={14} />
                </NeuButton>
              </div>
            </div>

            {#if probeResult.truncated}
              <div class="inline-alert is-warning" role="status">
                <Icon name="alert-triangle" size={16} />
                <span>
                  La lista supera el límite de {DOWNLOAD_MAX_PLAYLIST_ENTRIES} elementos por tanda. Solo
                  se muestran los primeros {DOWNLOAD_MAX_PLAYLIST_ENTRIES}.
                </span>
              </div>
            {/if}

            <ul class="flat-list preview-list" aria-label="Elementos encontrados">
              {#each probeResult.entries as entry (entry.url)}
                {@const checked = selectedUrls.has(entry.url)}
                <li class="flat-row preview-row" class:is-selected={checked}>
                  <label class="entry-checkbox-label">
                    <input
                      type="checkbox"
                      class="entry-checkbox"
                      {checked}
                      onchange={() => toggleEntry(entry.url)}
                      aria-label={`Seleccionar ${entry.title}`}
                    />
                    <span class="entry-info">
                      <span class="entry-title">{entry.title}</span>
                      <span class="entry-sub">
                        {entry.uploader ?? 'Autor desconocido'}
                      </span>
                    </span>
                  </label>
                  <span class="entry-duration mono-text">
                    {formatDurationMs(entry.durationMs)}
                  </span>
                </li>
              {/each}
            </ul>

            <div class="preview-options">
              <div class="option-field">
                <span class="option-label">Carpeta destino</span>
                <div class="dest-picker-row">
                  <span
                    class="dest-path mono-text"
                    title={effectiveDestDir ?? 'Carpeta por defecto'}
                  >
                    {effectiveDestDir ?? 'Por defecto (Música/CX Descargas)'}
                  </span>
                  <NeuButton
                    variant="default"
                    size="sm"
                    onclick={handlePickDestDir}
                    ariaLabel="Elegir carpeta destino"
                  >
                    <Icon name="folder" size={14} />
                    <span>Elegir…</span>
                  </NeuButton>
                  {#if customDestDir}
                    <NeuButton
                      variant="ghost"
                      size="sm"
                      onclick={handleResetDestDir}
                      ariaLabel="Usar carpeta por defecto"
                    >
                      <Icon name="close" size={14} />
                    </NeuButton>
                  {/if}
                </div>
              </div>

              <div class="option-field">
                <label class="option-label" for="download-playlist-select">
                  Añadir a playlist (opcional)
                </label>
                <select
                  id="download-playlist-select"
                  class="neu-select"
                  value={playlistSelection}
                  onchange={handlePlaylistSelect}
                >
                  <option value="">Ninguna (solo biblioteca)</option>
                  {#if probeResult.isPlaylist || probeResult.entries.length > 1}
                    <option value="__auto__">
                      + Crear playlist «{autoPlaylistName.trim() || probeResult.title}»
                    </option>
                  {/if}
                  {#each manualPlaylists as pl (pl.id)}
                    <option value={String(pl.id)}>{pl.name}</option>
                  {/each}
                </select>
                {#if playlistSelection === '__auto__'}
                  <div class="auto-playlist-name-row">
                    <NeuInput
                      bind:value={autoPlaylistName}
                      placeholder="Nombre de la nueva playlist…"
                      ariaLabel="Nombre de la playlist a crear automáticamente"
                    >
                      <Icon name="plus" size={14} />
                    </NeuInput>
                  </div>
                {/if}
              </div>
            </div>

            <div class="preview-footer">
              <NeuButton
                variant="accent"
                size="md"
                disabled={selectedCount === 0 || isStarting}
                onclick={handleStartDownload}
                ariaLabel="Iniciar descarga"
              >
                <Icon name="download" size={16} />
                <span>
                  {isStarting
                    ? 'Encolando…'
                    : selectedCount === 1
                      ? 'Descargar 1 pista (M4A)'
                      : `Descargar ${selectedCount} pistas (M4A)`}
                </span>
              </NeuButton>
            </div>
          </div>
        {/if}
      </NeuPanel>

      <!-- Estado 7: Descargando (Cola activa) -->
      {#if activeItems.length > 0}
        <section class="queue-section" aria-label="Cola de descargas activas">
          <div class="section-bar">
            <h2 class="section-heading">En curso ({activeItems.length})</h2>
          </div>

          <ul class="flat-list">
            {#each activeItems as item (item.id)}
              <li class="flat-row queue-row">
                <div class="queue-row-top">
                  <div class="queue-title-block">
                    <span class="item-title">{item.title ?? item.url}</span>
                    <span class="item-status-badge is-active">{statusLabel(item.status)}</span>
                  </div>
                  <div class="queue-metrics mono-text">
                    <span>{formatPercent(item.percent)}</span>
                    <span>{formatSpeedBps(item.speedBps)}</span>
                    <span>ETA {formatEtaSeconds(item.etaS)}</span>
                    <NeuButton
                      variant="default"
                      size="sm"
                      onclick={() => downloadsStore.cancel(item.id)}
                      ariaLabel={`Cancelar ${item.title ?? item.url}`}
                    >
                      <Icon name="close" size={14} />
                      <span>Cancelar</span>
                    </NeuButton>
                  </div>
                </div>
                <div
                  class="progress-track"
                  role="progressbar"
                  aria-label={`Progreso de ${item.title ?? item.url}`}
                  aria-valuemin={0}
                  aria-valuemax={100}
                  aria-valuenow={Math.round(item.percent ?? 0)}
                >
                  <div class="progress-fill" style:width={progressWidth(item)}></div>
                </div>
              </li>
            {/each}
          </ul>
        </section>
      {/if}

      <!-- Estados 8 y 9: Historial (con errores reintentables y limpieza segura) -->
      <section class="history-section" aria-label="Historial de descargas">
        <div class="section-bar">
          <div class="section-bar-left">
            <h2 class="section-heading">Historial ({historyItems.length})</h2>
            <span class="history-note">Limpiar el historial no borra los archivos del disco.</span>
          </div>
          {#if historyItems.length > 0}
            <NeuButton
              variant="default"
              size="sm"
              onclick={() => downloadsStore.clearHistory()}
              ariaLabel="Limpiar historial de descargas"
            >
              <Icon name="trash" size={14} />
              <span>Limpiar historial</span>
            </NeuButton>
          {/if}
        </div>

        {#if historyItems.length === 0 && activeItems.length === 0 && !probeResult && !isProbing}
          <div class="empty-history">
            <Icon name="download" size={24} />
            <p>Aún no hay descargas registradas. Pega una URL HTTPS arriba para empezar.</p>
          </div>
        {:else if historyItems.length === 0}
          <div class="empty-history">
            <p>Sin elementos terminados en el historial.</p>
          </div>
        {:else}
          <ul class="flat-list">
            {#each historyItems as item (item.id)}
              <li
                class="flat-row history-row"
                class:is-error={item.status === 'error'}
                class:is-done={item.status === 'done'}
              >
                <div class="history-main">
                  <div class="history-title-line">
                    <span class="item-title">{item.title ?? item.url}</span>
                    <span
                      class="item-status-badge"
                      class:is-done={item.status === 'done'}
                      class:is-error={item.status === 'error'}
                      class:is-cancelled={item.status === 'cancelled'}
                    >
                      {statusLabel(item.status)}
                    </span>
                  </div>
                  {#if item.status === 'error' && item.errorMessage}
                    <p class="item-error-msg" role="alert">{item.errorMessage}</p>
                  {/if}
                </div>

                <div class="history-actions">
                  {#if item.status === 'done' && item.trackId !== null && onOpenTrack}
                    <NeuButton
                      variant="default"
                      size="sm"
                      onclick={() => {
                        if (item.trackId !== null) onOpenTrack(item.trackId);
                      }}
                      ariaLabel={`Ver en biblioteca ${item.title ?? ''}`}
                    >
                      <Icon name="music" size={14} />
                      <span>Ver en biblioteca</span>
                    </NeuButton>
                  {/if}
                  {#if item.status === 'error' || item.status === 'cancelled'}
                    <NeuButton
                      variant="accent"
                      size="sm"
                      onclick={() => downloadsStore.retry(item.id)}
                      ariaLabel={`Reintentar ${item.title ?? item.url}`}
                    >
                      <Icon name="refresh" size={14} />
                      <span>Reintentar</span>
                    </NeuButton>
                  {/if}
                </div>
              </li>
            {/each}
          </ul>
        {/if}
      </section>
    {/if}
  </div>
</section>

<style>
  .downloads-view {
    display: flex;
    flex-direction: column;
    height: 100%;
    width: 100%;
    background-color: var(--surface);
    color: var(--text-primary);
    overflow-y: auto;
    overflow-x: hidden;
    box-sizing: border-box;
  }

  .downloads-header {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: var(--space-4);
    padding: var(--space-5) var(--space-6) var(--space-4);
    border-bottom: 1px solid var(--divider);
  }

  .header-title-group {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    min-width: 0;
  }

  .title-row {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    color: var(--text-primary);
  }

  .view-title {
    margin: 0;
    font-size: var(--fs-xl);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
  }

  .view-subtitle {
    margin: 0;
    font-size: var(--fs-sm);
    color: var(--text-secondary);
  }

  .downloads-body {
    flex: 1;
    width: 100%;
    max-width: 920px;
    margin: 0 auto;
    padding: var(--space-5) var(--space-6) var(--space-7);
    display: flex;
    flex-direction: column;
    gap: var(--space-5);
    box-sizing: border-box;
  }

  :global(.state-card) {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: var(--space-3);
  }

  .state-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 52px;
    height: 52px;
    border-radius: var(--radius-control);
    background-color: var(--brand-magenta-subtle);
    color: var(--text-accent);
  }

  .state-icon.is-warning {
    color: var(--status-warning);
  }

  .state-title {
    margin: 0;
    font-size: var(--fs-lg);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
  }

  .state-desc {
    margin: 0;
    font-size: var(--fs-md);
    color: var(--text-primary);
    line-height: 1.5;
  }

  .state-hint {
    margin: 0;
    font-size: var(--fs-sm);
    color: var(--text-secondary);
    line-height: 1.5;
  }

  .state-actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-3);
    margin-top: var(--space-2);
  }

  :global(.tools-card) {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
  }

  .tools-header {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .section-heading {
    margin: 0;
    font-size: var(--fs-md);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
  }

  .section-desc {
    margin: 0;
    font-size: var(--fs-sm);
    color: var(--text-secondary);
    line-height: 1.45;
  }

  .tools-specs-list {
    display: flex;
    flex-direction: column;
    border-top: 1px solid var(--divider);
  }

  .tool-spec-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    padding: var(--space-3) var(--space-2);
    border-bottom: 1px solid var(--divider);
    box-shadow: var(--neu-flat);
  }

  .tool-spec-main {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    min-width: 0;
  }

  .tool-name {
    font-size: var(--fs-sm);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
  }

  .tool-meta {
    font-size: var(--fs-xs);
    color: var(--text-secondary);
  }

  .tool-spec-tags {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    align-items: center;
  }

  .meta-pill {
    padding: 2px var(--space-2);
    border-radius: var(--radius-sm);
    border: 1px solid var(--divider);
    font-size: var(--fs-xs);
    color: var(--text-secondary);
  }

  .meta-pill.is-installed {
    border-color: var(--brand-magenta);
    color: var(--text-accent);
  }

  .tools-progress-box {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    padding: var(--space-3);
    border-radius: var(--radius-control);
    border: 1px solid var(--divider);
    background-color: var(--surface-elevated);
  }

  .progress-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    font-size: var(--fs-xs);
    color: var(--text-secondary);
  }

  .progress-label {
    color: var(--text-primary);
    font-weight: var(--fw-medium);
  }

  .progress-track {
    width: 100%;
    height: 8px;
    border-radius: var(--radius-sm);
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
    overflow: hidden;
  }

  .progress-fill {
    height: 100%;
    background-color: var(--brand-magenta);
    transition: width var(--dur-fast) var(--ease-out);
  }

  .inline-alert {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    padding: var(--space-3) var(--space-4);
    border-radius: var(--radius-control);
    border: 1px solid var(--divider);
    font-size: var(--fs-sm);
    background-color: var(--surface-elevated);
  }

  .inline-alert.is-error {
    border-color: var(--status-danger);
    color: var(--status-danger);
  }

  .inline-alert.is-warning {
    border-color: var(--status-warning);
    color: var(--status-warning);
  }

  .alert-lead {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-width: 0;
  }

  :global(.probe-panel) {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
  }

  .probe-form {
    display: flex;
    align-items: center;
    gap: var(--space-3);
  }

  .probe-input-grow {
    flex: 1;
    min-width: 0;
  }

  .probing-banner {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    font-size: var(--fs-sm);
    color: var(--text-accent);
  }

  .preview-block {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
    border-top: 1px solid var(--divider);
    padding-top: var(--space-4);
  }

  .preview-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    flex-wrap: wrap;
  }

  .preview-title-wrap {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    flex-wrap: wrap;
    min-width: 0;
  }

  .preview-badge {
    padding: 2px var(--space-2);
    border-radius: var(--radius-sm);
    background-color: var(--brand-magenta-subtle);
    color: var(--text-accent);
    font-size: var(--fs-xs);
    font-weight: var(--fw-bold);
  }

  .preview-title {
    margin: 0;
    font-size: var(--fs-md);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
  }

  .preview-count {
    font-size: var(--fs-xs);
    color: var(--text-secondary);
  }

  .preview-header-actions {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  .flat-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    border-top: 1px solid var(--divider);
  }

  .preview-list {
    max-height: 260px;
    overflow-y: auto;
  }

  .flat-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    padding: var(--space-3);
    border-bottom: 1px solid var(--divider);
    box-shadow: var(--neu-flat);
    background-color: transparent;
    transition: background-color var(--dur-fast) var(--ease-out);
  }

  .flat-row:hover {
    background-color: var(--surface-row-hover);
  }

  .preview-row.is-selected {
    background-color: var(--surface-row-active);
  }

  .entry-checkbox-label {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    flex: 1;
    min-width: 0;
    cursor: pointer;
  }

  .entry-checkbox {
    width: 16px;
    height: 16px;
    accent-color: var(--brand-magenta);
    cursor: pointer;
    flex-shrink: 0;
  }

  .entry-info {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .entry-title {
    font-size: var(--fs-sm);
    font-weight: var(--fw-medium);
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .entry-sub {
    font-size: var(--fs-xs);
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .entry-duration {
    font-size: var(--fs-xs);
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .preview-options {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(240px, 1fr));
    gap: var(--space-4);
  }

  .option-field {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    min-width: 0;
  }

  .option-label {
    font-size: var(--fs-xs);
    font-weight: var(--fw-bold);
    color: var(--text-secondary);
  }

  .dest-picker-row {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-width: 0;
  }

  .dest-path {
    flex: 1;
    min-width: 0;
    font-size: var(--fs-xs);
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .neu-select {
    height: 36px;
    padding: 0 var(--space-3);
    border-radius: var(--radius-control);
    border: 1px solid var(--divider);
    background-color: var(--surface);
    color: var(--text-primary);
    font-family: var(--font-sans);
    font-size: var(--fs-sm);
    box-shadow: var(--neu-inset);
    outline: none;
  }

  .auto-playlist-name-row {
    margin-top: var(--space-1);
  }

  .neu-select:focus-visible {
    box-shadow: var(--neu-inset), var(--glow-active);
  }

  .preview-footer {
    display: flex;
    justify-content: flex-end;
  }

  .queue-section,
  .history-section {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .section-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    flex-wrap: wrap;
  }

  .section-bar-left {
    display: flex;
    align-items: baseline;
    gap: var(--space-3);
    flex-wrap: wrap;
  }

  .history-note {
    font-size: var(--fs-xs);
    color: var(--text-secondary);
  }

  .queue-row {
    flex-direction: column;
    align-items: stretch;
    gap: var(--space-2);
  }

  .queue-row-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    flex-wrap: wrap;
  }

  .queue-title-block,
  .history-title-line {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-width: 0;
    flex-wrap: wrap;
  }

  .item-title {
    font-size: var(--fs-sm);
    font-weight: var(--fw-medium);
    color: var(--text-primary);
    word-break: break-word;
  }

  .queue-metrics {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    font-size: var(--fs-xs);
    color: var(--text-secondary);
  }

  .item-status-badge {
    padding: 2px var(--space-2);
    border-radius: var(--radius-sm);
    border: 1px solid var(--divider);
    font-size: var(--fs-xs);
    color: var(--text-secondary);
  }

  .item-status-badge.is-active,
  .item-status-badge.is-done {
    border-color: var(--brand-magenta);
    color: var(--text-accent);
  }

  .item-status-badge.is-error {
    border-color: var(--status-danger);
    color: var(--status-danger);
  }

  .item-status-badge.is-cancelled {
    color: var(--text-muted);
  }

  .history-main {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    min-width: 0;
    flex: 1;
  }

  .item-error-msg {
    margin: 0;
    font-size: var(--fs-xs);
    color: var(--status-danger);
  }

  .history-actions {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    flex-shrink: 0;
  }

  .empty-history {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--space-2);
    padding: var(--space-6) var(--space-4);
    text-align: center;
    color: var(--text-secondary);
    font-size: var(--fs-sm);
  }

  .empty-history p {
    margin: 0;
  }

  .mono-text {
    font-family: var(--font-mono);
    font-variant-numeric: tabular-nums;
  }

  :global([data-style='retro-jp']) .preview-badge,
  :global([data-style='retro-jp']) .meta-pill,
  :global([data-style='retro-jp']) .item-status-badge {
    border-radius: var(--radius-control);
  }

  :global([data-style='bw']) .preview-badge,
  :global([data-style='bw']) .meta-pill,
  :global([data-style='bw']) .item-status-badge {
    border-radius: var(--radius-sm);
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }
</style>
