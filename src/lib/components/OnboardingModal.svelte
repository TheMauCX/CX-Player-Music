<script lang="ts">
  import type { LibraryScanEvent } from '../ipc/types';
  import NeuButton from './NeuButton.svelte';
  import NeuIconButton from './NeuIconButton.svelte';
  import Icon from './Icon.svelte';
  import ScanProgressBanner from './ScanProgressBanner.svelte';

  interface Props {
    open?: boolean;
    isScanning?: boolean;
    scanProgress?: LibraryScanEvent | null;
    canClose?: boolean;
    onAddLocalFolder?: () => Promise<void>;
    onAddDriveFolder?: () => Promise<void>;
    onClose?: () => void;
  }

  let {
    open = false,
    isScanning = false,
    scanProgress = null,
    canClose = true,
    onAddLocalFolder,
    onAddDriveFolder,
    onClose,
  }: Props = $props();

  let isAddingLocal = $state(false);
  let isAddingDrive = $state(false);

  async function handleAddLocal() {
    if (isAddingLocal || isScanning) return;
    isAddingLocal = true;
    try {
      await onAddLocalFolder?.();
    } finally {
      isAddingLocal = false;
    }
  }

  async function handleAddDrive() {
    if (isAddingDrive || isScanning) return;
    isAddingDrive = true;
    try {
      await onAddDriveFolder?.();
    } finally {
      isAddingDrive = false;
    }
  }

  function handleKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape' && canClose && open) {
      onClose?.();
    }
  }
</script>

<svelte:window onkeydown={handleKeydown} />

{#if open}
  <div
    class="onboarding-overlay"
    role="dialog"
    aria-modal="true"
    aria-labelledby="onboarding-title"
  >
    <div class="onboarding-card">
      {#if canClose}
        <div class="close-corner">
          <NeuIconButton
            ariaLabel="Cerrar ventana de onboarding"
            size="sm"
            onclick={() => onClose?.()}
          >
            <Icon name="close" size={14} />
          </NeuIconButton>
        </div>
      {/if}

      <!-- Cabecera principal del onboarding -->
      <div class="onboarding-header">
        <div class="icon-ring">
          <Icon name="folder" size={36} />
        </div>
        <h2 id="onboarding-title" class="onboarding-title">
          Elige tu carpeta de música (Local o Google Drive)
        </h2>
        <p class="onboarding-subtitle">
          CX Player reproduce tu colección personal sin duplicar archivos. Selecciona una carpeta en
          tu equipo o una unidad montada de Google Drive para comenzar.
        </p>
      </div>

      <!-- Live scan progress if currently scanning -->
      {#if isScanning || (scanProgress && scanProgress.phase !== 'done')}
        <div class="onboarding-scan-wrap">
          <ScanProgressBanner {isScanning} {scanProgress} />
        </div>
      {/if}

      <!-- Opciones de fuentes: Local y Google Drive -->
      <div class="source-cards-grid">
        <!-- Tarjeta 1: Carpeta Local -->
        <div class="source-card">
          <div class="source-icon local-icon">
            <Icon name="folder" size={24} />
          </div>
          <div class="source-info">
            <h3 class="source-title">Carpeta local</h3>
            <p class="source-desc">
              Escanea tu disco (ej. <code>C:\Música</code> o <code>D:\Audio</code>) a máxima
              velocidad con soporte completo FLAC, MP3, WAV, AAC y Opus.
            </p>
          </div>
          <NeuButton
            variant="accent"
            size="md"
            onclick={handleAddLocal}
            ariaLabel="Elegir carpeta local de música"
          >
            <Icon name="folder" size={16} />
            <span>{isAddingLocal ? 'Seleccionando…' : 'Elegir carpeta local'}</span>
          </NeuButton>
        </div>

        <!-- Tarjeta 2: Google Drive Streaming -->
        <div class="source-card">
          <div class="source-icon drive-icon">
            <Icon name="cloud" size={24} />
          </div>
          <div class="source-info">
            <h3 class="source-title">Google Drive (Streaming)</h3>
            <p class="source-desc">
              Indexa tu unidad de Google Drive (ej. <code>G:\Mi unidad\Música</code>) para
              reproducir por streaming inteligente sin descargar toda tu colección.
            </p>
          </div>
          <NeuButton
            variant="default"
            size="md"
            onclick={handleAddDrive}
            ariaLabel="Vincular carpeta de Google Drive"
          >
            <Icon name="cloud" size={16} />
            <span>{isAddingDrive ? 'Seleccionando…' : 'Vincular Google Drive'}</span>
          </NeuButton>
        </div>
      </div>
    </div>
  </div>
{/if}

<style>
  .onboarding-overlay {
    position: fixed;
    inset: 0;
    z-index: 1100;
    background-color: var(--surface-overlay);
    backdrop-filter: blur(8px);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: var(--space-4);
    box-sizing: border-box;
    animation: overlay-fade var(--dur-normal) var(--ease-out);
  }

  @keyframes overlay-fade {
    from {
      opacity: 0;
    }
    to {
      opacity: 1;
    }
  }

  .onboarding-card {
    position: relative;
    max-width: 640px;
    width: 100%;
    background-color: var(--surface);
    box-shadow: var(--neu-raised);
    border-radius: var(--radius-panel);
    padding: var(--space-6);
    display: flex;
    flex-direction: column;
    gap: var(--space-5);
    box-sizing: border-box;
    animation: card-scale var(--dur-normal) var(--ease-out);
  }

  @keyframes card-scale {
    from {
      opacity: 0;
      transform: scale(0.95) translateY(8px);
    }
    to {
      opacity: 1;
      transform: scale(1) translateY(0);
    }
  }

  .close-corner {
    position: absolute;
    top: var(--space-4);
    right: var(--space-4);
  }

  .onboarding-header {
    display: flex;
    flex-direction: column;
    align-items: center;
    text-align: center;
    gap: var(--space-3);
  }

  .icon-ring {
    width: 72px;
    height: 72px;
    border-radius: var(--radius-round);
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--brand-magenta);
  }

  .onboarding-title {
    font-size: var(--fs-lg);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
    margin: 0;
    line-height: 1.3;
  }

  .onboarding-subtitle {
    font-size: var(--fs-xs);
    color: var(--text-secondary);
    line-height: 1.6;
    margin: 0;
    max-width: 500px;
  }

  .onboarding-scan-wrap {
    border-radius: var(--radius-control);
    overflow: hidden;
    box-shadow: var(--neu-inset);
  }

  .source-cards-grid {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: var(--space-4);
  }

  @media (max-width: 600px) {
    .source-cards-grid {
      grid-template-columns: 1fr;
    }
  }

  .source-card {
    display: flex;
    flex-direction: column;
    justify-content: space-between;
    gap: var(--space-3);
    padding: var(--space-4);
    border-radius: var(--radius-control);
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
    box-sizing: border-box;
  }

  .source-icon {
    width: 44px;
    height: 44px;
    border-radius: var(--radius-round);
    background-color: var(--surface);
    box-shadow: var(--neu-raised-sm);
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .local-icon {
    color: var(--brand-magenta);
  }

  .drive-icon {
    color: var(--brand-magenta-soft);
  }

  .source-info {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    flex: 1;
  }

  .source-title {
    font-size: var(--fs-sm);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
    margin: 0;
  }

  .source-desc {
    font-size: 11px;
    color: var(--text-secondary);
    line-height: 1.5;
    margin: 0;
  }

  .source-desc code {
    font-family: var(--font-mono);
    color: var(--brand-magenta-soft);
    background-color: var(--divider);
    padding: 1px 4px;
    border-radius: var(--radius-sm);
  }

  :global([data-contrast='high']) .onboarding-card {
    border: 1px solid var(--border-contrast);
  }

  :global([data-contrast='high']) .source-card {
    border: 1px solid var(--border-contrast);
  }

  :global([data-contrast='high']) .icon-ring {
    border: 1px solid var(--border-contrast);
  }

  /* Retro JP: modal de consola modular con bordes arquitectónicos */
  :global([data-style='retro-jp']) .onboarding-card {
    background-color: var(--surface-elevated);
    border: var(--border-retro);
    box-shadow: 4px 4px 0 0 var(--shadow-hard);
    border-radius: var(--radius-panel);
  }

  :global([data-style='retro-jp']) .icon-ring {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    box-shadow: none;
    border: 1.5px solid var(--divider);
  }

  :global([data-style='retro-jp']) .onboarding-title {
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }

  :global([data-style='retro-jp']) .onboarding-scan-wrap {
    box-shadow: none;
    border: var(--border-retro);
    border-radius: var(--radius-panel);
  }

  :global([data-style='retro-jp']) .source-card {
    background-color: var(--surface);
    border: var(--border-retro);
    border-radius: var(--radius-panel);
    box-shadow: none;
  }

  :global([data-style='retro-jp']) .source-icon {
    box-shadow: none;
    border: 1.5px solid var(--divider);
    background-color: var(--surface-elevated);
  }

  :global([data-style='retro-jp']) .source-title {
    font-family: var(--font-mono);
    text-transform: uppercase;
    letter-spacing: 0.05em;
  }

  :global([data-style='retro-jp']) .source-desc code {
    color: var(--text-accent);
    background-color: var(--surface-elevated);
    border: 1px solid var(--divider);
  }

  /* B&W: marco editorial 0px con borde 1px y tarjetas wireframe monocromas */
  :global([data-style='bw']) .onboarding-overlay {
    backdrop-filter: none;
  }

  :global([data-style='bw']) .onboarding-card {
    background-color: var(--surface-elevated);
    border: 1px solid var(--border-contrast);
    box-shadow: none;
    border-radius: var(--radius-panel);
  }

  :global([data-style='bw']) .icon-ring {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    box-shadow: none;
    border: 1px solid var(--surface-contrast);
    border-radius: var(--radius-sm);
  }

  :global([data-style='bw']) .onboarding-title {
    font-family: var(--font-display);
    font-weight: var(--fw-bold);
    text-transform: uppercase;
    letter-spacing: -0.02em;
  }

  :global([data-style='bw']) .onboarding-scan-wrap {
    box-shadow: none;
    border: 1px solid var(--divider);
    border-radius: var(--radius-panel);
  }

  :global([data-style='bw']) .source-card {
    background-color: var(--surface);
    border: 1px solid var(--divider);
    border-radius: var(--radius-panel);
    box-shadow: none;
  }

  :global([data-style='bw']) .source-icon {
    box-shadow: none;
    border: 1px solid var(--divider);
    border-radius: var(--radius-sm);
    background-color: var(--surface-elevated);
  }

  :global([data-style='bw']) .local-icon,
  :global([data-style='bw']) .drive-icon {
    color: var(--text-primary);
  }

  :global([data-style='bw']) .source-title {
    font-family: var(--font-mono);
    text-transform: uppercase;
    letter-spacing: 0.06em;
  }

  :global([data-style='bw']) .source-desc code {
    color: var(--text-primary);
    background-color: var(--surface-elevated);
    border: 1px solid var(--divider);
    border-radius: var(--radius-sm);
  }
</style>
