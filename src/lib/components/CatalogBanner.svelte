<script lang="ts">
  import type { CatalogCheckResult, CatalogSyncProgressEvent } from '../ipc/types';
  import { libraryStore, type CatalogSyncUiState } from '../stores/library.svelte';
  import { settingsStore } from '../stores/settings.svelte';
  import Icon from './Icon.svelte';
  import NeuButton from './NeuButton.svelte';

  interface Props {
    status?: CatalogCheckResult | null;
    syncState?: CatalogSyncUiState;
    progress?: CatalogSyncProgressEvent | null;
    error?: string | null;
    dismissed?: boolean;
    onSync?: () => void | Promise<void>;
    onDismiss?: () => void;
  }

  let { status, syncState, progress, error, dismissed, onSync, onDismiss }: Props = $props();

  function formatBytes(bytes: number): string {
    if (!Number.isFinite(bytes) || bytes <= 0) return '';
    if (bytes < 1024) return `${bytes} B`;
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
    return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  }

  function formatFileLabel(fileKey: string | null | undefined): string {
    if (!fileKey) return '';
    const clean = fileKey.trim();
    if (!clean) return '';
    const lastSlash = Math.max(clean.lastIndexOf('/'), clean.lastIndexOf('\\'));
    return lastSlash >= 0 ? clean.slice(lastSlash + 1) : clean;
  }

  const effectiveStatus = $derived(status !== undefined ? status : libraryStore.catalogStatus);
  const effectiveSyncState = $derived(
    syncState !== undefined ? syncState : libraryStore.catalogSyncState,
  );
  const effectiveProgress = $derived(
    progress !== undefined ? progress : libraryStore.catalogProgress,
  );
  const effectiveError = $derived(error !== undefined ? error : libraryStore.catalogError);
  const effectiveDismissed = $derived(
    dismissed !== undefined ? dismissed : libraryStore.catalogBannerDismissed,
  );

  const isBusy = $derived(effectiveSyncState === 'syncing');
  const isError = $derived(effectiveSyncState === 'error' || effectiveProgress?.phase === 'error');
  const pendingCount = $derived(effectiveStatus?.newOrUpdatedTracks ?? 0);
  const hasPending = $derived(
    Boolean(effectiveStatus && !effectiveStatus.upToDate && pendingCount > 0),
  );

  const isVisible = $derived(
    isBusy ||
      (isError && !effectiveDismissed) ||
      (hasPending && !effectiveDismissed && effectiveSyncState !== 'done'),
  );

  const doneCount = $derived(effectiveProgress?.doneFiles ?? 0);
  const totalCount = $derived(effectiveProgress?.totalFiles || pendingCount);

  const displayPercent = $derived.by(() => {
    if (!isBusy || !effectiveProgress) return null;
    if (effectiveProgress.phase === 'applying') return 100;
    if (effectiveProgress.totalBytes > 0) {
      return Math.min(
        100,
        Math.max(
          0,
          Math.round((effectiveProgress.downloadedBytes / effectiveProgress.totalBytes) * 100),
        ),
      );
    }
    if (effectiveProgress.totalFiles > 0) {
      return Math.min(
        100,
        Math.max(0, Math.round((effectiveProgress.doneFiles / effectiveProgress.totalFiles) * 100)),
      );
    }
    return null;
  });

  const isIndeterminate = $derived(isBusy && displayPercent === null);

  const headlineText = $derived.by(() => {
    if (isBusy) {
      if (effectiveProgress?.phase === 'applying') {
        return 'Aplicando catálogo a tu biblioteca…';
      }
      if (effectiveProgress?.phase === 'checking') {
        return 'Comprobando catálogo oficial…';
      }
      return totalCount > 0
        ? `Sincronizando catálogo (${doneCount} / ${totalCount})`
        : 'Sincronizando catálogo…';
    }
    if (isError) {
      return 'No se pudo sincronizar el catálogo';
    }
    if (pendingCount === 1) {
      return '1 pista nueva disponible en el catálogo';
    }
    return `${pendingCount} pistas nuevas disponibles en el catálogo`;
  });

  const currentFileLabel = $derived(formatFileLabel(effectiveProgress?.currentFile));
  const pendingSizeLabel = $derived(formatBytes(effectiveStatus?.pendingBytes ?? 0));
  const errorMessage = $derived(
    effectiveError?.trim() ||
      effectiveProgress?.message?.trim() ||
      'Comprueba tu conexión e inténtalo de nuevo.',
  );

  function handleSync() {
    if (onSync) {
      void onSync();
      return;
    }
    void libraryStore.syncCatalog({
      urlOverride: settingsStore.catalogUrl,
      destDirOverride: settingsStore.catalogDestDir,
    });
  }

  function handleDismiss() {
    if (onDismiss) {
      onDismiss();
      return;
    }
    libraryStore.dismissCatalogBanner();
  }
</script>

{#if isVisible}
  <section
    class="catalog-banner"
    class:is-error={isError}
    class:is-busy={isBusy}
    role="status"
    aria-live="polite"
    aria-label="Sincronización de catálogo"
  >
    <div class="catalog-banner-row">
      <div class="catalog-banner-main">
        <span class="catalog-icon-badge" class:is-error={isError} class:is-spinning={isBusy}>
          {#if isError}
            <Icon name="alert-triangle" size={16} />
          {:else if isBusy}
            <Icon name="refresh" size={16} />
          {:else}
            <Icon name="music" size={16} />
          {/if}
        </span>

        <div class="catalog-copy">
          <div class="catalog-headline-row">
            <span class="catalog-title">{headlineText}</span>
            {#if isBusy && totalCount > 0}
              <span class="catalog-counter">{doneCount} / {totalCount}</span>
            {/if}
            {#if isBusy && displayPercent !== null}
              <span class="catalog-percent">{displayPercent}%</span>
            {/if}
          </div>

          {#if isError}
            <p class="catalog-error-msg">{errorMessage}</p>
          {:else if isBusy && currentFileLabel}
            <p class="catalog-subline" title={effectiveProgress?.currentFile ?? undefined}>
              {currentFileLabel}
            </p>
          {:else if !isBusy && effectiveStatus?.manifestName}
            <p class="catalog-subline">
              {effectiveStatus.manifestName}{pendingSizeLabel ? ` · ${pendingSizeLabel}` : ''}
            </p>
          {/if}
        </div>
      </div>

      {#if !isBusy}
        <div class="catalog-banner-actions">
          <NeuButton
            variant="accent"
            size="sm"
            onclick={handleSync}
            ariaLabel={isError
              ? 'Reintentar sincronización del catálogo'
              : 'Sincronizar pistas nuevas del catálogo'}
          >
            <Icon name={isError ? 'refresh' : 'download'} size={14} />
            <span>{isError ? 'Reintentar' : 'Sincronizar'}</span>
          </NeuButton>
          <NeuButton
            variant="ghost"
            size="sm"
            onclick={handleDismiss}
            ariaLabel="Ocultar aviso de catálogo"
          >
            <span>Ocultar</span>
          </NeuButton>
        </div>
      {/if}
    </div>

    {#if isBusy}
      <div
        class="catalog-progress-track"
        role="progressbar"
        aria-label="Progreso de sincronización del catálogo"
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={displayPercent ?? undefined}
      >
        <div
          class="catalog-progress-fill"
          class:is-indeterminate={isIndeterminate}
          style:width={isIndeterminate ? undefined : `${displayPercent ?? 0}%`}
        ></div>
      </div>
    {/if}
  </section>
{/if}

<style>
  .catalog-banner {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    padding: var(--space-2) var(--space-5);
    background-color: var(--surface);
    border-bottom: 1px solid var(--divider);
    box-sizing: border-box;
    flex-shrink: 0;
    user-select: none;
    animation: catalog-banner-enter var(--dur-normal) var(--ease-out);
  }

  @keyframes catalog-banner-enter {
    from {
      opacity: 0;
      transform: translateY(-6px);
    }
    to {
      opacity: 1;
      transform: translateY(0);
    }
  }

  .catalog-banner-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
    flex-wrap: wrap;
  }

  .catalog-banner-main {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    min-width: 0;
    flex: 1;
  }

  .catalog-icon-badge {
    width: 30px;
    height: 30px;
    border-radius: var(--radius-round);
    background-color: var(--brand-magenta-subtle);
    color: var(--text-accent);
    box-shadow: var(--neu-raised-sm);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .catalog-icon-badge.is-error {
    color: var(--status-danger);
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
  }

  .catalog-icon-badge.is-spinning :global(.neu-icon) {
    animation: catalog-spin 1.6s linear infinite;
  }

  @keyframes catalog-spin {
    from {
      transform: rotate(0deg);
    }
    to {
      transform: rotate(360deg);
    }
  }

  .catalog-copy {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
    flex: 1;
  }

  .catalog-headline-row {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    flex-wrap: wrap;
  }

  .catalog-title {
    font-size: var(--fs-sm);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
  }

  .catalog-counter {
    font-family: var(--font-mono);
    font-variant-numeric: tabular-nums;
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
    color: var(--text-accent);
  }

  .catalog-percent {
    font-family: var(--font-mono);
    font-variant-numeric: tabular-nums;
    font-size: var(--fs-xs);
    font-weight: var(--fw-bold);
    color: var(--text-secondary);
    margin-left: auto;
  }

  .catalog-subline {
    margin: 0;
    font-size: var(--fs-xs);
    color: var(--text-secondary);
    line-height: 1.4;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .catalog-error-msg {
    margin: 0;
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
    color: var(--status-danger);
    line-height: 1.4;
  }

  .catalog-banner-actions {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    flex-shrink: 0;
  }

  .catalog-progress-track {
    width: 100%;
    height: 6px;
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
    border-radius: var(--radius-sm);
    overflow: hidden;
    position: relative;
  }

  .catalog-progress-fill {
    height: 100%;
    background-color: var(--brand-magenta);
    border-radius: var(--radius-sm);
    transition: width var(--dur-fast) var(--ease-out);
  }

  .catalog-progress-fill.is-indeterminate {
    width: 30%;
    position: absolute;
    animation: catalog-indeterminate 1.4s ease-in-out infinite alternate;
  }

  @keyframes catalog-indeterminate {
    0% {
      left: 0%;
    }
    100% {
      left: 70%;
    }
  }

  /* Contraste reforzado */
  :global([data-contrast='high']) .catalog-banner {
    border-bottom: 1px solid var(--border-contrast);
  }

  :global([data-contrast='high']) .catalog-icon-badge,
  :global([data-contrast='high']) .catalog-progress-track {
    border: 1px solid var(--border-contrast);
  }

  /* Retro JP: consola tecnica en Oscuro y Claro */
  :global([data-style='retro-jp']) .catalog-banner {
    background-color: var(--surface-elevated);
    border-bottom: 1.5px solid var(--divider);
  }

  :global([data-style='retro-jp']) .catalog-icon-badge {
    box-shadow: none;
    border: 1.5px solid var(--brand-magenta);
    background-color: var(--brand-magenta-subtle);
    color: var(--brand-magenta);
  }

  :global([data-style='retro-jp']) .catalog-icon-badge.is-error {
    border-color: var(--status-danger);
    background-color: var(--surface);
    color: var(--status-danger);
  }

  :global([data-style='retro-jp']) .catalog-title {
    font-family: var(--font-mono);
    font-size: var(--fs-xs);
    text-transform: uppercase;
    letter-spacing: 0.06em;
  }

  :global([data-style='retro-jp']) .catalog-counter {
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--text-accent);
  }

  :global([data-style='retro-jp']) .catalog-percent {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    padding: 1px 9px;
    border-radius: 999px;
  }

  :global([data-style='retro-jp']) .catalog-progress-track {
    height: 8px;
    box-shadow: none;
    border: 1.5px solid var(--divider);
    background-color: var(--surface);
    border-radius: 999px;
  }

  :global([data-style='retro-jp']) .catalog-progress-fill {
    background-color: var(--brand-magenta);
    border-radius: 999px;
  }

  :global([data-style='retro-jp'][data-contrast='high']) .catalog-banner {
    border-bottom: 2px solid var(--border-contrast);
  }

  @media (prefers-reduced-motion: reduce) {
    .catalog-banner,
    .catalog-icon-badge.is-spinning :global(.neu-icon),
    .catalog-progress-fill.is-indeterminate {
      animation: none;
    }

    .catalog-progress-fill {
      transition: none;
    }
  }

  /* B&W: cabecera editorial con filete 1px y etiquetas mono */
  :global([data-style='bw']) .catalog-banner {
    background-color: var(--surface-elevated);
    border-bottom: 1px solid var(--text-primary);
    animation: none;
  }

  :global([data-style='bw']) .catalog-icon-badge {
    border-radius: 0;
    box-shadow: none;
    border: 1px solid var(--text-primary);
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
  }

  :global([data-style='bw']) .catalog-icon-badge.is-error {
    background-color: transparent;
    border-style: dashed;
    color: var(--status-danger);
  }

  :global([data-style='bw']) .catalog-title,
  :global([data-style='bw']) .catalog-counter {
    font-family: var(--font-mono);
    text-transform: uppercase;
    letter-spacing: 0.08em;
  }

  :global([data-style='bw']) .catalog-percent {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    padding: 1px 8px;
    border-radius: 0;
  }

  :global([data-style='bw']) .catalog-progress-track {
    height: 4px;
    box-shadow: none;
    border: 1px solid var(--divider);
    background-color: transparent;
    border-radius: 0;
  }

  :global([data-style='bw']) .catalog-progress-fill {
    background-color: var(--brand-magenta);
    border-radius: 0;
    transition: none;
  }

  :global([data-style='bw'][data-contrast='high']) .catalog-banner {
    border-bottom: 2px solid var(--border-contrast);
  }
</style>
