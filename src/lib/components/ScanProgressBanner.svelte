<script lang="ts">
  import type { LibraryScanEvent } from '../ipc/types';
  import Icon from './Icon.svelte';

  interface Props {
    isScanning?: boolean;
    scanProgress?: LibraryScanEvent | null;
  }

  let { isScanning = false, scanProgress = null }: Props = $props();

  const phaseLabel = $derived.by(() => {
    if (!scanProgress) return 'Escaneando biblioteca…';
    switch (scanProgress.phase) {
      case 'listing':
        return 'Buscando archivos de audio…';
      case 'reading':
        return 'Leyendo metadatos y portadas…';
      case 'done':
        return 'Escaneo finalizado';
      default:
        return 'Escaneando…';
    }
  });

  const percentage = $derived.by(() => {
    if (!scanProgress || scanProgress.total <= 0) return 0;
    return Math.min(
      100,
      Math.max(0, Math.round((scanProgress.scanned / scanProgress.total) * 100)),
    );
  });

  const hasPath = $derived(Boolean(scanProgress?.currentPath));
</script>

{#if isScanning || (scanProgress && scanProgress.phase !== 'done')}
  <div class="scan-banner-container" role="status" aria-live="polite">
    <div class="banner-top-row">
      <div class="banner-left">
        <span class="scan-spinner">
          <Icon name="refresh" size={16} />
        </span>
        <span class="scan-title">{phaseLabel}</span>
      </div>

      {#if scanProgress && scanProgress.total > 0}
        <span class="scan-stats mono-text">
          {scanProgress.scanned.toLocaleString('es-ES')} / {scanProgress.total.toLocaleString(
            'es-ES',
          )} archivos ({percentage}%)
        </span>
      {/if}
    </div>

    <!-- Barra de progreso neumórfica inset -->
    <div class="progress-track" aria-hidden="true">
      <div
        class="progress-fill"
        class:is-indeterminate={!scanProgress || scanProgress.total <= 0}
        style="width: {percentage}%;"
      ></div>
    </div>

    {#if hasPath}
      <div class="scan-path-row">
        <span class="path-label mono-text">{scanProgress?.currentPath}</span>
      </div>
    {/if}
  </div>
{/if}

<style>
  .scan-banner-container {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    padding: var(--space-3) var(--space-5);
    background-color: var(--surface);
    border-bottom: 1px solid var(--divider);
    box-sizing: border-box;
    user-select: none;
    animation: banner-enter var(--dur-normal) var(--ease-out);
  }

  @keyframes banner-enter {
    from {
      opacity: 0;
      transform: translateY(-8px);
    }
    to {
      opacity: 1;
      transform: translateY(0);
    }
  }

  .banner-top-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
  }

  .banner-left {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  .scan-spinner {
    display: inline-flex;
    align-items: center;
    color: var(--brand-magenta-soft);
    animation: spin 1.8s linear infinite;
  }

  @keyframes spin {
    from {
      transform: rotate(0deg);
    }
    to {
      transform: rotate(360deg);
    }
  }

  .scan-title {
    font-size: var(--fs-xs);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
  }

  .scan-stats {
    font-size: var(--fs-xs);
    color: var(--text-muted);
  }

  .mono-text {
    font-family: var(--font-mono);
    font-variant-numeric: tabular-nums;
  }

  .progress-track {
    width: 100%;
    height: 6px;
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
    border-radius: var(--radius-sm);
    overflow: hidden;
    position: relative;
  }

  .progress-fill {
    height: 100%;
    background-color: var(--brand-magenta);
    border-radius: var(--radius-sm);
    transition: width var(--dur-fast) var(--ease-out);
  }

  .progress-fill.is-indeterminate {
    width: 30%;
    position: absolute;
    animation: indeterminate-slide 1.5s ease-in-out infinite alternate;
  }

  @keyframes indeterminate-slide {
    0% {
      left: 0%;
    }
    100% {
      left: 70%;
    }
  }

  .scan-path-row {
    display: flex;
    align-items: center;
    overflow: hidden;
  }

  .path-label {
    font-size: 11px;
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  :global([data-contrast='high']) .scan-banner-container {
    border-bottom: 1px solid var(--border-contrast);
  }

  :global([data-contrast='high']) .progress-track {
    border: 1px solid var(--border-contrast);
  }

  /* Retro JP: barra de telemetría de escaneo con indicador nítido */
  :global([data-style='retro-jp']) .scan-banner-container {
    background-color: var(--surface-elevated);
    border-bottom: 1.5px solid var(--divider);
  }

  :global([data-style='retro-jp']) .scan-spinner {
    color: var(--brand-magenta);
  }

  :global([data-style='retro-jp']) .scan-title {
    font-family: var(--font-mono);
    text-transform: uppercase;
    letter-spacing: 0.06em;
  }

  :global([data-style='retro-jp']) .scan-stats {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    padding: 1px 9px;
    border-radius: 999px;
    font-weight: var(--fw-bold);
  }

  :global([data-style='retro-jp']) .progress-track {
    height: 8px;
    box-shadow: none;
    border: 1.5px solid var(--divider);
    background-color: var(--surface);
    border-radius: 999px;
  }

  :global([data-style='retro-jp']) .progress-fill {
    background-color: var(--brand-magenta);
    border-radius: 999px;
  }

  :global([data-style='retro-jp']) .path-label {
    color: var(--text-secondary);
  }

  /* B&W: barra editorial de progreso 0px con borde 1px y contador invertido */
  :global([data-style='bw']) .scan-banner-container {
    background-color: var(--surface-elevated);
    border-bottom: 1px solid var(--divider);
  }

  :global([data-style='bw']) .scan-spinner {
    color: var(--text-primary);
  }

  :global([data-style='bw']) .scan-title {
    font-family: var(--font-mono);
    text-transform: uppercase;
    letter-spacing: 0.08em;
  }

  :global([data-style='bw']) .scan-stats {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    padding: 1px 8px;
    border-radius: var(--radius-sm);
    font-weight: var(--fw-bold);
  }

  :global([data-style='bw']) .progress-track {
    height: 6px;
    box-shadow: none;
    border: 1px solid var(--divider);
    background-color: var(--surface);
    border-radius: var(--radius-sm);
  }

  :global([data-style='bw']) .progress-fill {
    background-color: var(--surface-contrast);
    border-radius: var(--radius-sm);
  }

  :global([data-style='bw']) .path-label {
    color: var(--text-secondary);
  }
</style>
