<script lang="ts">
  import { DOWNLOAD_TOOL_SPECS, pickFolderDialog } from '../../ipc';
  import { downloadsStore, settingsStore } from '../../stores';
  import Icon from '../Icon.svelte';
  import NeuButton from '../NeuButton.svelte';
  import NeuPanel from '../NeuPanel.svelte';
  import NeuToggle from '../NeuToggle.svelte';

  const dl = $derived(settingsStore.downloads);
  const toolsStatus = $derived(downloadsStore.toolsStatus);
  const toolsReady = $derived(downloadsStore.toolsReady);
  const isInstallingTools = $derived(downloadsStore.isInstallingTools);
  const toolsProgress = $derived(downloadsStore.toolsProgress);
  const toolsError = $derived(downloadsStore.toolsError);
  const staleWarning = $derived(downloadsStore.staleWarning);

  const CONCURRENT_OPTIONS = [1, 2, 3] as const;

  let sizeDraft = $state(String(settingsStore.downloads.maxFileSizeMb ?? 100));
  let saveError = $state<string | null>(null);

  $effect(() => {
    sizeDraft = String(dl.maxFileSizeMb ?? 100);
  });

  $effect(() => {
    if (dl.enabled && toolsStatus === null) {
      void downloadsStore.refreshToolsStatus();
    }
  });

  async function toggleEnabled(enabled: boolean): Promise<void> {
    try {
      await settingsStore.updateDownloads({ enabled });
      saveError = null;
      if (enabled) {
        await downloadsStore.refreshToolsStatus();
      }
    } catch {
      saveError = 'No se pudo actualizar el estado de descargas.';
    }
  }

  async function toggleMetadataAutoFetch(value: boolean): Promise<void> {
    try {
      await settingsStore.update({ metadataAutoFetch: value });
      saveError = null;
    } catch {
      saveError = 'No se pudo guardar el ajuste de metadatos.';
    }
  }

  async function acceptDisclaimer(): Promise<void> {
    try {
      await settingsStore.updateDownloads({ disclaimerAccepted: true });
      saveError = null;
    } catch {
      saveError = 'No se pudo guardar la aceptación del aviso.';
    }
  }

  async function handlePickDestDir(): Promise<void> {
    try {
      const picked = await pickFolderDialog();
      if (picked) {
        await settingsStore.updateDownloads({ destDir: picked });
        saveError = null;
      }
    } catch {
      saveError = 'No se pudo seleccionar la carpeta destino.';
    }
  }

  async function handleResetDestDir(): Promise<void> {
    try {
      await settingsStore.updateDownloads({ destDir: null });
      saveError = null;
    } catch {
      saveError = 'No se pudo restablecer la carpeta destino.';
    }
  }

  async function handleSetMaxConcurrent(value: number): Promise<void> {
    try {
      await settingsStore.updateDownloads({ maxConcurrent: value });
      saveError = null;
    } catch {
      saveError = 'No se pudo guardar la concurrencia máxima.';
    }
  }

  async function handleCommitMaxSize(): Promise<void> {
    const parsed = Number(sizeDraft);
    if (!Number.isFinite(parsed) || parsed < 0) {
      sizeDraft = String(dl.maxFileSizeMb ?? 100);
      return;
    }
    try {
      await settingsStore.updateDownloads({ maxFileSizeMb: Math.round(parsed) });
      saveError = null;
    } catch {
      saveError = 'No se pudo guardar el tamaño máximo por archivo.';
    }
  }

  async function handleInstallTools(): Promise<void> {
    await downloadsStore.installTools();
  }
</script>

<section class="settings-section" aria-label="Ajustes de Descargas">
  <NeuPanel variant="raised" padding="md">
    <div class="section-title-wrap">
      <Icon name="download" size={20} />
      <h2 class="section-title">Descargas (yt-dlp)</h2>
    </div>

    <p class="section-desc">
      Descarga audio M4A/AAC de URLs compatibles con yt-dlp. Desactivado por defecto: sin red ni
      herramientas externas hasta que lo habilites.
    </p>

    {#if saveError}
      <div class="dl-alert is-error" role="alert">
        <Icon name="alert-triangle" size={15} />
        <span>{saveError}</span>
      </div>
    {/if}

    <div class="settings-rows-group">
      <!-- Activar / desactivar -->
      <div class="setting-row">
        <div class="setting-text">
          <span class="setting-name">Habilitar descargas</span>
          <span class="setting-hint">
            Activa la vista Descargas y permite instalar yt-dlp y QuickJS bajo demanda
          </span>
        </div>
        <NeuToggle checked={dl.enabled} ariaLabel="Habilitar descargas" onchange={toggleEnabled} />
      </div>

      <!-- v5: metadatos en línea al terminar cada descarga -->
      <div class="setting-row">
        <div class="setting-text">
          <span class="setting-name">Completar metadatos al descargar</span>
          <span class="setting-hint">
            Al terminar cada descarga busca título y artista en Deezer (api.deezer.com) e iTunes
            (itunes.apple.com) y rellena álbum, año, género y portada si la coincidencia es segura.
            Nunca reemplaza datos que ya tenga la pista.
          </span>
        </div>
        <NeuToggle
          checked={settingsStore.settings.metadataAutoFetch ?? false}
          ariaLabel="Completar metadatos en línea al terminar cada descarga"
          onchange={toggleMetadataAutoFetch}
        />
      </div>

      <!-- Aviso legal -->
      <div class="setting-row">
        <div class="setting-text">
          <span class="setting-name">Aviso de responsabilidad</span>
          <span class="setting-hint">
            {#if dl.disclaimerAccepted}
              Aceptado. Eres responsable de tener derecho a descargar cada contenido y respetar los
              términos de cada sitio.
            {:else}
              Pendiente de aceptación explícita antes de descargar audio.
            {/if}
          </span>
        </div>
        {#if dl.disclaimerAccepted}
          <span class="status-pill is-ok">Aceptado</span>
        {:else}
          <NeuButton
            variant="default"
            size="sm"
            disabled={!dl.enabled}
            onclick={acceptDisclaimer}
            ariaLabel="Aceptar aviso de responsabilidad"
          >
            <Icon name="check" size={14} />
            <span>Aceptar</span>
          </NeuButton>
        {/if}
      </div>

      <!-- Herramientas externas -->
      <div class="setting-row is-stacked">
        <div class="row-top">
          <div class="setting-text">
            <span class="setting-name">Herramientas externas (yt-dlp y QuickJS)</span>
            <span class="setting-hint">
              Descargadas bajo demanda desde GitHub Releases y verificadas por SHA-256
            </span>
          </div>
          <NeuButton
            variant={toolsReady ? 'default' : 'accent'}
            size="sm"
            disabled={!dl.enabled || isInstallingTools}
            onclick={handleInstallTools}
            ariaLabel={toolsReady ? 'Actualizar herramientas' : 'Instalar herramientas'}
          >
            <Icon name={toolsReady ? 'refresh' : 'download'} size={14} />
            <span>
              {isInstallingTools ? 'Instalando…' : toolsReady ? 'Actualizar' : 'Instalar ahora'}
            </span>
          </NeuButton>
        </div>

        <div class="tools-mini-list">
          {#each DOWNLOAD_TOOL_SPECS as spec (spec.id)}
            {@const info = spec.id === 'ytdlp' ? toolsStatus?.ytdlp : toolsStatus?.jsRuntime}
            <div class="tool-mini-row">
              <div class="tool-mini-left">
                <span class="tool-mini-name">{spec.name}</span>
                <span class="tool-mini-origin mono-text">{spec.origin}</span>
              </div>
              <div class="tool-mini-right">
                <span class="status-pill mono-text">{spec.approxSizeLabel}</span>
                <span class="status-pill">{spec.license}</span>
                <span class="status-pill" class:is-ok={info?.installed}>
                  {info?.installed ? `v${info.version ?? 'ok'}` : 'No instalada'}
                </span>
              </div>
            </div>
          {/each}
        </div>

        {#if staleWarning}
          <div class="dl-alert is-warning" role="status">
            <Icon name="alert-triangle" size={15} />
            <span>yt-dlp tiene más de 30 días. Se recomienda actualizarlo.</span>
          </div>
        {/if}

        {#if isInstallingTools && toolsProgress}
          <div class="dl-progress" role="status" aria-live="polite">
            <span class="mono-text">
              {toolsProgress.tool === 'ytdlp' ? 'yt-dlp' : 'QuickJS'}:
              {toolsProgress.message ?? toolsProgress.phase}
              {#if toolsProgress.percent !== null}
                ({Math.round(toolsProgress.percent)}%)
              {/if}
            </span>
          </div>
        {/if}

        {#if toolsError}
          <div class="dl-alert is-error" role="alert">
            <Icon name="alert-triangle" size={15} />
            <span>{toolsError}</span>
          </div>
        {/if}
      </div>

      <!-- Carpeta destino -->
      <div class="setting-row">
        <div class="setting-text">
          <span class="setting-name">Carpeta destino por defecto</span>
          <span class="setting-hint mono-text">
            {dl.destDir ?? 'Por defecto (Música/CX Descargas)'}
          </span>
        </div>
        <div class="row-actions">
          <NeuButton
            variant="default"
            size="sm"
            onclick={handlePickDestDir}
            ariaLabel="Elegir carpeta destino por defecto"
          >
            <Icon name="folder" size={14} />
            <span>Elegir…</span>
          </NeuButton>
          {#if dl.destDir}
            <NeuButton
              variant="ghost"
              size="sm"
              onclick={handleResetDestDir}
              ariaLabel="Restablecer carpeta destino por defecto"
            >
              <span>Restablecer</span>
            </NeuButton>
          {/if}
        </div>
      </div>

      <!-- Concurrencia máxima -->
      <div class="setting-row">
        <div class="setting-text">
          <span class="setting-name">Descargas simultáneas</span>
          <span class="setting-hint">Número máximo de descargas en paralelo (1 a 3)</span>
        </div>
        <div class="pills-selector" role="radiogroup" aria-label="Descargas simultáneas">
          {#each CONCURRENT_OPTIONS as n (n)}
            <button
              type="button"
              role="radio"
              aria-checked={dl.maxConcurrent === n}
              class="pill-choice mono-text"
              class:is-active={dl.maxConcurrent === n}
              onclick={() => handleSetMaxConcurrent(n)}
            >
              {n}
            </button>
          {/each}
        </div>
      </div>

      <!-- Tamaño máximo por archivo -->
      <div class="setting-row">
        <div class="setting-text">
          <label class="setting-name" for="dl-max-file-size">Tamaño máximo por archivo (MB)</label>
          <span class="setting-hint">0 desactiva el límite de tamaño (por defecto 100 MB)</span>
        </div>
        <div class="size-input-group">
          <input
            id="dl-max-file-size"
            type="number"
            min="0"
            max="4096"
            step="10"
            class="size-input mono-text"
            bind:value={sizeDraft}
            onblur={handleCommitMaxSize}
            onkeydown={(e) => {
              if (e.key === 'Enter') void handleCommitMaxSize();
            }}
            aria-label="Tamaño máximo por archivo en MB"
          />
          <span class="size-unit mono-text">MB</span>
        </div>
      </div>
    </div>
  </NeuPanel>
</section>

<style>
  .settings-section {
    width: 100%;
  }

  .section-title-wrap {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    color: var(--text-primary);
    margin-bottom: var(--space-2);
  }

  .section-title {
    margin: 0;
    font-size: var(--fs-lg);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
  }

  .section-desc {
    margin: 0 0 var(--space-4) 0;
    font-size: var(--fs-sm);
    color: var(--text-secondary);
    line-height: 1.45;
  }

  .settings-rows-group {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
  }

  .setting-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
    padding-top: var(--space-3);
    border-top: 1px solid var(--divider);
  }

  .setting-row.is-stacked {
    flex-direction: column;
    align-items: stretch;
    gap: var(--space-3);
  }

  .row-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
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
    word-break: break-word;
  }

  .row-actions {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    flex-shrink: 0;
  }

  .tools-mini-list {
    display: flex;
    flex-direction: column;
    border-top: 1px solid var(--divider);
  }

  .tool-mini-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    padding: var(--space-2) 0;
    border-bottom: 1px solid var(--divider);
    box-shadow: var(--neu-flat);
  }

  .tool-mini-left {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .tool-mini-name {
    font-size: var(--fs-xs);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
  }

  .tool-mini-origin {
    font-size: var(--fs-xs);
    color: var(--text-secondary);
  }

  .tool-mini-right {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-1);
  }

  .status-pill {
    padding: 2px var(--space-2);
    border-radius: var(--radius-sm);
    border: 1px solid var(--divider);
    font-size: var(--fs-xs);
    color: var(--text-secondary);
  }

  .status-pill.is-ok {
    border-color: var(--brand-magenta);
    color: var(--text-accent);
  }

  .dl-alert {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-sm);
    border: 1px solid var(--divider);
    font-size: var(--fs-xs);
  }

  .dl-alert.is-error {
    border-color: var(--status-danger);
    color: var(--status-danger);
  }

  .dl-alert.is-warning {
    border-color: var(--status-warning);
    color: var(--status-warning);
  }

  .dl-progress {
    font-size: var(--fs-xs);
    color: var(--text-accent);
  }

  .pills-selector {
    display: inline-flex;
    gap: var(--space-1);
    padding: 3px;
    border-radius: var(--radius-control);
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
  }

  .pill-choice {
    min-width: 34px;
    height: 28px;
    padding: 0 var(--space-2);
    border: none;
    border-radius: var(--radius-sm);
    background-color: transparent;
    color: var(--text-secondary);
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
    cursor: pointer;
    transition:
      background-color var(--dur-fast) var(--ease-out),
      color var(--dur-fast) var(--ease-out);
  }

  .pill-choice.is-active {
    background-color: var(--brand-magenta-subtle);
    color: var(--text-accent);
    font-weight: var(--fw-bold);
  }

  .pill-choice:focus-visible {
    outline: none;
    box-shadow: var(--glow-active);
  }

  .size-input-group {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
  }

  .size-input {
    width: 84px;
    height: 34px;
    padding: 0 var(--space-2);
    border: 1px solid var(--divider);
    border-radius: var(--radius-sm);
    background-color: var(--surface);
    color: var(--text-primary);
    box-shadow: var(--neu-inset);
    font-size: var(--fs-sm);
    text-align: right;
    outline: none;
  }

  .size-input:focus-visible {
    box-shadow: var(--neu-inset), var(--glow-active);
  }

  .size-unit {
    font-size: var(--fs-xs);
    color: var(--text-secondary);
  }

  .mono-text {
    font-family: var(--font-mono);
    font-variant-numeric: tabular-nums;
  }
</style>
