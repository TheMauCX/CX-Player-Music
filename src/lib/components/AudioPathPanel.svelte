<script lang="ts">
  import type { AudioPathInfo } from '../ipc/types';
  import { playerStore } from '../stores';
  import Icon from './Icon.svelte';

  interface Props {
    open: boolean;
    onClose: () => void;
  }

  let { open, onClose }: Props = $props();

  let root = $state<HTMLElement | null>(null);

  const info = $derived<AudioPathInfo | null>(playerStore.audioPath);
  const hasTrack = $derived(info !== null && info.trackId !== null);

  function formatChannels(channels: number | null): string | null {
    if (channels === null) return null;
    if (channels === 1) return 'mono';
    if (channels === 2) return 'estéreo';
    return `${channels} canales`;
  }

  function formatRate(rate: number | null): string | null {
    if (rate === null) return null;
    const khz = rate / 1000;
    return `${Number.isInteger(khz) ? khz : khz.toFixed(1)} kHz`;
  }

  function joinParts(parts: (string | null)[]): string {
    const filled = parts.filter((p): p is string => p !== null && p.length > 0);
    return filled.length > 0 ? filled.join(' · ') : 'Sin datos';
  }

  const sourceText = $derived(
    info
      ? joinParts([
          info.sourceCodec ? info.sourceCodec.toUpperCase() : null,
          info.sourceBitDepth !== null ? `${info.sourceBitDepth} bit` : null,
          formatRate(info.sourceSampleRate),
          formatChannels(info.sourceChannels),
        ])
      : 'Sin datos',
  );

  const outputText = $derived(
    info
      ? joinParts([
          info.outputDevice,
          formatRate(info.outputSampleRate),
          formatChannels(info.outputChannels),
        ])
      : 'Sin datos',
  );

  // Al abrirse se refresca la ruta (el evento `player://audio-path` la mantiene al día después).
  $effect(() => {
    if (open) void playerStore.loadAudioPath();
  });

  function onWindowKeyDown(event: KeyboardEvent): void {
    if (open && event.key === 'Escape') {
      event.stopPropagation();
      onClose();
    }
  }

  function onWindowPointerDown(event: PointerEvent): void {
    if (!open || !root) return;
    const scope = root.parentElement ?? root;
    if (event.target instanceof Node && !scope.contains(event.target)) onClose();
  }
</script>

<svelte:window onkeydown={onWindowKeyDown} onpointerdown={onWindowPointerDown} />

{#if open}
  <div
    class="audio-path-panel"
    bind:this={root}
    role="dialog"
    aria-label="Ruta de audio"
    aria-modal="false"
  >
    <header class="ap-header">
      <h3 class="ap-title">Ruta de audio</h3>
      {#if hasTrack && info}
        <span class="ap-badge" class:is-bitperfect={info.bitPerfect}>
          <Icon name={info.bitPerfect ? 'check' : 'sliders'} size={12} />
          <span>{info.bitPerfect ? 'Bit-perfect' : 'Procesado'}</span>
        </span>
      {/if}
      <button type="button" class="ap-close" onclick={onClose} aria-label="Cerrar ruta de audio">
        <Icon name="close" size={14} />
      </button>
    </header>

    {#if !hasTrack || !info}
      <p class="ap-empty">Reproduce una pista para ver su ruta de audio.</p>
    {:else}
      <p class="ap-summary">
        {#if info.bitPerfect}
          La señal llega al dispositivo sin ninguna etapa que la modifique.
        {:else}
          Alguna etapa modifica la señal, por lo que no es bit-perfect.
        {/if}
      </p>

      <dl class="ap-endpoints">
        <div class="ap-endpoint">
          <dt>Origen</dt>
          <dd>{sourceText}</dd>
        </div>
        <div class="ap-endpoint">
          <dt>Salida</dt>
          <dd>{outputText}</dd>
        </div>
      </dl>

      <ol class="ap-stages">
        {#each info.stages as stage, i (i)}
          <li class="ap-stage" class:is-active={stage.active}>
            <span class="ap-stage-mark" aria-hidden="true">
              {#if stage.active}
                <Icon name="check" size={12} />
              {:else}
                <span class="ap-stage-dash"></span>
              {/if}
            </span>
            <span class="ap-stage-label">{stage.label}</span>
            <span class="ap-stage-detail">{stage.detail}</span>
            <span class="ap-stage-state">{stage.active ? 'Activa' : 'Omitida'}</span>
          </li>
        {/each}
      </ol>
    {/if}
  </div>
{/if}

<style>
  .audio-path-panel {
    position: absolute;
    bottom: calc(100% + 8px);
    right: 0;
    width: 340px;
    max-width: calc(100vw - 32px);
    box-sizing: border-box;
    padding: var(--space-3);
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    background-color: var(--surface);
    box-shadow: var(--neu-raised);
    border-radius: var(--radius-control);
    z-index: 60;
    color: var(--text-primary);
    user-select: text;
  }

  .ap-header {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  .ap-title {
    margin: 0;
    flex: 1;
    font-size: var(--fs-sm);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
  }

  .ap-badge {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px var(--space-2);
    border-radius: var(--radius-sm);
    border: 1px solid var(--divider);
    font-family: var(--font-mono);
    font-size: 11px;
    font-weight: var(--fw-bold);
    color: var(--text-secondary);
  }

  .ap-badge.is-bitperfect {
    color: var(--text-accent);
    background-color: var(--brand-magenta-subtle);
    border-color: transparent;
  }

  .ap-close {
    width: 24px;
    height: 24px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    padding: 0;
    border: none;
    outline: none;
    background: transparent;
    color: var(--text-muted);
    border-radius: var(--radius-sm);
    cursor: pointer;
  }

  .ap-close:hover {
    color: var(--text-primary);
  }

  .ap-close:focus-visible {
    box-shadow: var(--glow-active);
  }

  .ap-empty,
  .ap-summary {
    margin: 0;
    font-size: var(--fs-xs);
    color: var(--text-secondary);
    line-height: 1.5;
  }

  .ap-endpoints {
    margin: 0;
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .ap-endpoint {
    display: flex;
    gap: var(--space-3);
    font-size: var(--fs-xs);
  }

  .ap-endpoint dt {
    width: 52px;
    flex-shrink: 0;
    font-weight: var(--fw-bold);
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--text-secondary);
  }

  .ap-endpoint dd {
    margin: 0;
    font-family: var(--font-mono);
    font-variant-numeric: tabular-nums;
    color: var(--text-primary);
    overflow-wrap: anywhere;
  }

  /* Etapas: filas planas */
  .ap-stages {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .ap-stage {
    display: grid;
    grid-template-columns: 16px 1fr auto;
    grid-template-areas:
      'mark label state'
      'mark detail detail';
    column-gap: var(--space-2);
    padding: var(--space-1) var(--space-2);
    border-radius: var(--radius-sm);
    box-shadow: var(--neu-flat);
    color: var(--text-muted);
  }

  .ap-stage.is-active {
    background-color: var(--surface-row-active);
    color: var(--text-primary);
  }

  .ap-stage-mark {
    grid-area: mark;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-accent);
  }

  .ap-stage-dash {
    width: 8px;
    height: 2px;
    background-color: var(--text-muted);
  }

  .ap-stage-label {
    grid-area: label;
    font-size: var(--fs-xs);
    font-weight: var(--fw-bold);
  }

  .ap-stage-state {
    grid-area: state;
    font-family: var(--font-mono);
    font-size: 10px;
    text-transform: uppercase;
    letter-spacing: 0.05em;
  }

  .ap-stage-detail {
    grid-area: detail;
    font-family: var(--font-mono);
    font-variant-numeric: tabular-nums;
    font-size: 11px;
    color: var(--text-secondary);
  }

  :global([data-contrast='high']) .audio-path-panel {
    border: 1px solid var(--border-contrast);
  }

  :global([data-style='retro-jp']) .audio-path-panel {
    border-radius: var(--radius-panel);
    background-color: var(--surface-elevated);
  }

  :global([data-style='retro-jp']) .ap-badge {
    border-radius: 999px;
    border-color: var(--text-secondary);
  }

  :global([data-style='retro-jp']) .ap-badge.is-bitperfect {
    border-color: var(--retro-amber);
    color: var(--retro-amber);
  }

  :global([data-style='bw']) .audio-path-panel {
    border-radius: 0;
    background-color: var(--surface);
    border: var(--control-border);
    border-color: var(--border-contrast);
  }

  :global([data-style='bw']) .ap-title,
  :global([data-style='bw']) .ap-endpoint dt {
    font-family: var(--font-mono);
    text-transform: uppercase;
  }

  :global([data-style='bw']) .ap-badge {
    border-radius: 0;
    border-color: var(--text-secondary);
  }

  :global([data-style='bw']) .ap-badge.is-bitperfect {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border-color: var(--surface-contrast);
  }

  :global([data-style='bw']) .ap-stage.is-active {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
  }

  :global([data-style='bw']) .ap-stage.is-active .ap-stage-detail,
  :global([data-style='bw']) .ap-stage.is-active .ap-stage-mark {
    color: var(--text-on-contrast);
  }
</style>
