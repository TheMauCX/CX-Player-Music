<script lang="ts">
  import type { UpdateInfo, UpdateProgressEvent } from '../ipc/types';
  import Icon from './Icon.svelte';
  import NeuButton from './NeuButton.svelte';

  interface Props {
    updateInfo: UpdateInfo | null;
    progress?: UpdateProgressEvent | null;
    isInstalling?: boolean;
    dismissed?: boolean;
    onInstall?: () => void | Promise<void>;
    onDismiss?: () => void;
  }

  let {
    updateInfo,
    progress = null,
    isInstalling = false,
    dismissed = false,
    onInstall,
    onDismiss,
  }: Props = $props();

  function formatVersion(version: string | null | undefined): string {
    if (!version) return '';
    return version.startsWith('v') || version.startsWith('V') ? version : `v${version}`;
  }

  const versionLabel = $derived(formatVersion(updateInfo?.version));
  const releaseNotes = $derived(updateInfo?.body?.trim() ?? '');
  const stage = $derived(progress?.stage ?? null);
  const isError = $derived(stage === 'error');
  const isBusy = $derived(
    isInstalling || stage === 'downloading' || stage === 'installing' || stage === 'restarting',
  );

  const stageLabel = $derived.by(() => {
    if (stage === 'downloading') return 'Descargando…';
    if (stage === 'installing') return 'Instalando…';
    if (stage === 'restarting') return 'Reiniciando…';
    if (stage === 'error') {
      return progress?.message?.trim() || 'No se pudo completar la actualización.';
    }
    return isInstalling ? 'Descargando…' : '';
  });

  const displayPercent = $derived.by(() => {
    if (stage === 'installing' || stage === 'restarting') return 100;
    if (typeof progress?.percent === 'number' && Number.isFinite(progress.percent)) {
      return Math.min(100, Math.max(0, Math.round(progress.percent)));
    }
    return null;
  });

  const isIndeterminate = $derived(
    isBusy && (stage === null || (stage === 'downloading' && displayPercent === null)),
  );
</script>

{#if updateInfo?.available && !dismissed}
  <section
    class="update-banner"
    class:is-error={isError}
    class:is-busy={isBusy}
    role="status"
    aria-live="polite"
    aria-label="Actualización disponible"
  >
    <div class="update-banner-row">
      <div class="update-banner-main">
        <span class="update-icon-badge" class:is-error={isError} class:is-spinning={isBusy}>
          {#if isError}
            <Icon name="alert-triangle" size={16} />
          {:else if isBusy}
            <Icon name="refresh" size={16} />
          {:else}
            <Icon name="download" size={16} />
          {/if}
        </span>

        <div class="update-copy">
          <div class="update-headline-row">
            <span class="update-title">
              {versionLabel
                ? `Nueva versión ${versionLabel} disponible`
                : 'Nueva versión disponible'}
            </span>
            {#if isBusy && stageLabel}
              <span class="update-stage">{stageLabel}</span>
            {/if}
            {#if isBusy && displayPercent !== null}
              <span class="update-percent">{displayPercent}%</span>
            {/if}
          </div>

          {#if isError}
            <p class="update-error-msg">{stageLabel}</p>
          {:else if !isBusy && releaseNotes}
            <p class="update-notes" title={releaseNotes}>{releaseNotes}</p>
          {/if}
        </div>
      </div>

      {#if !isBusy}
        <div class="update-banner-actions">
          <NeuButton
            variant="accent"
            size="sm"
            onclick={onInstall}
            ariaLabel={isError
              ? 'Reintentar descarga e instalación de la actualización'
              : 'Descargar e instalar actualización'}
          >
            <Icon name="download" size={14} />
            <span>{isError ? 'Reintentar' : 'Descargar e instalar'}</span>
          </NeuButton>
          <NeuButton
            variant="ghost"
            size="sm"
            onclick={onDismiss}
            ariaLabel="Recordar actualización más tarde"
          >
            <span>Más tarde</span>
          </NeuButton>
        </div>
      {/if}
    </div>

    {#if isBusy}
      <div
        class="update-progress-track"
        role="progressbar"
        aria-label="Progreso de actualización"
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={displayPercent ?? undefined}
      >
        <div
          class="update-progress-fill"
          class:is-indeterminate={isIndeterminate}
          style:width={isIndeterminate ? undefined : `${displayPercent ?? 0}%`}
        ></div>
      </div>
    {/if}
  </section>
{/if}

<style>
  .update-banner {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    padding: var(--space-2) var(--space-5);
    background-color: var(--surface);
    border-bottom: 1px solid var(--divider);
    box-sizing: border-box;
    flex-shrink: 0;
    user-select: none;
    animation: update-banner-enter var(--dur-normal) var(--ease-out);
  }

  @keyframes update-banner-enter {
    from {
      opacity: 0;
      transform: translateY(-6px);
    }
    to {
      opacity: 1;
      transform: translateY(0);
    }
  }

  .update-banner-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
    flex-wrap: wrap;
  }

  .update-banner-main {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    min-width: 0;
    flex: 1;
  }

  .update-icon-badge {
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

  .update-icon-badge.is-error {
    color: var(--status-danger);
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
  }

  .update-icon-badge.is-spinning :global(.neu-icon) {
    animation: update-spin 1.6s linear infinite;
  }

  @keyframes update-spin {
    from {
      transform: rotate(0deg);
    }
    to {
      transform: rotate(360deg);
    }
  }

  .update-copy {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
    flex: 1;
  }

  .update-headline-row {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    flex-wrap: wrap;
  }

  .update-title {
    font-size: var(--fs-sm);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
  }

  .update-stage {
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
    color: var(--text-accent);
  }

  .update-percent {
    font-family: var(--font-mono);
    font-variant-numeric: tabular-nums;
    font-size: var(--fs-xs);
    font-weight: var(--fw-bold);
    color: var(--text-secondary);
    margin-left: auto;
  }

  .update-notes {
    margin: 0;
    font-size: var(--fs-xs);
    color: var(--text-secondary);
    line-height: 1.4;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }

  .update-error-msg {
    margin: 0;
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
    color: var(--status-danger);
    line-height: 1.4;
  }

  .update-banner-actions {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    flex-shrink: 0;
  }

  .update-progress-track {
    width: 100%;
    height: 6px;
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
    border-radius: var(--radius-sm);
    overflow: hidden;
    position: relative;
  }

  .update-progress-fill {
    height: 100%;
    background-color: var(--brand-magenta);
    border-radius: var(--radius-sm);
    transition: width var(--dur-fast) var(--ease-out);
  }

  .update-progress-fill.is-indeterminate {
    width: 30%;
    position: absolute;
    animation: update-indeterminate 1.4s ease-in-out infinite alternate;
  }

  @keyframes update-indeterminate {
    0% {
      left: 0%;
    }
    100% {
      left: 70%;
    }
  }

  /* Contraste reforzado */
  :global([data-contrast='high']) .update-banner {
    border-bottom: 1px solid var(--border-contrast);
  }

  :global([data-contrast='high']) .update-icon-badge,
  :global([data-contrast='high']) .update-progress-track {
    border: 1px solid var(--border-contrast);
  }

  /* Retro JP: consola técnica en Oscuro y Claro */
  :global([data-style='retro-jp']) .update-banner {
    background-color: var(--surface-elevated);
    border-bottom: 1.5px solid var(--divider);
  }

  :global([data-style='retro-jp']) .update-icon-badge {
    box-shadow: none;
    border: 1.5px solid var(--brand-magenta);
    background-color: var(--brand-magenta-subtle);
    color: var(--brand-magenta);
  }

  :global([data-style='retro-jp']) .update-icon-badge.is-error {
    border-color: var(--status-danger);
    background-color: var(--surface);
    color: var(--status-danger);
  }

  :global([data-style='retro-jp']) .update-title {
    font-family: var(--font-mono);
    font-size: var(--fs-xs);
    text-transform: uppercase;
    letter-spacing: 0.06em;
  }

  :global([data-style='retro-jp']) .update-stage {
    font-family: var(--font-mono);
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--text-accent);
  }

  :global([data-style='retro-jp']) .update-percent {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    padding: 1px 9px;
    border-radius: 999px;
  }

  :global([data-style='retro-jp']) .update-progress-track {
    height: 8px;
    box-shadow: none;
    border: 1.5px solid var(--divider);
    background-color: var(--surface);
    border-radius: 999px;
  }

  :global([data-style='retro-jp']) .update-progress-fill {
    background-color: var(--brand-magenta);
    border-radius: 999px;
  }

  :global([data-style='retro-jp'][data-contrast='high']) .update-banner {
    border-bottom: 2px solid var(--border-contrast);
  }

  @media (prefers-reduced-motion: reduce) {
    .update-banner,
    .update-icon-badge.is-spinning :global(.neu-icon),
    .update-progress-fill.is-indeterminate {
      animation: none;
    }

    .update-progress-fill {
      transition: none;
    }
  }

  /* B&W: cabecera editorial con filete 1px y etiquetas mono */
  :global([data-style='bw']) .update-banner {
    background-color: var(--surface-elevated);
    border-bottom: 1px solid var(--text-primary);
    animation: none;
  }
  :global([data-style='bw']) .update-icon-badge {
    border-radius: 0;
    box-shadow: none;
    border: 1px solid var(--text-primary);
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
  }
  :global([data-style='bw']) .update-icon-badge.is-error {
    background-color: transparent;
    border-style: dashed;
    color: var(--status-danger);
  }
  :global([data-style='bw']) .update-title,
  :global([data-style='bw']) .update-stage {
    font-family: var(--font-mono);
    text-transform: uppercase;
    letter-spacing: 0.08em;
  }
  :global([data-style='bw']) .update-percent {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    padding: 1px 8px;
    border-radius: 0;
  }
  :global([data-style='bw']) .update-progress-track {
    height: 4px;
    box-shadow: none;
    border: 1px solid var(--divider);
    background-color: transparent;
    border-radius: 0;
  }
  :global([data-style='bw']) .update-progress-fill {
    background-color: var(--brand-magenta);
    border-radius: 0;
    transition: none;
  }
  :global([data-style='bw'][data-contrast='high']) .update-banner {
    border-bottom: 2px solid var(--border-contrast);
  }
</style>
