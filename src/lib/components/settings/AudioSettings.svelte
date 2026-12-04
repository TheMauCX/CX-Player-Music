<script lang="ts">
  import type { DspConfig } from '../../ipc/types';
  import { libraryStore, playerStore, settingsStore } from '../../stores';
  import NeuPanel from '../NeuPanel.svelte';
  import NeuButton from '../NeuButton.svelte';
  import NeuSlider from '../NeuSlider.svelte';
  import NeuToggle from '../NeuToggle.svelte';
  import EqPanel from '../EqPanel.svelte';
  import Icon from '../Icon.svelte';

  /** Retardo (ms) para agrupar cambios consecutivos del DSP antes de enviarlos al motor. */
  const DSP_DEBOUNCE_MS = 50;

  // --- DSP: los cambios se reflejan al instante y se envían agrupados ---
  let pendingDsp = $state<Partial<DspConfig>>({});
  let dspError = $state<string | null>(null);
  let dspTimer: ReturnType<typeof setTimeout> | null = null;

  const dsp = $derived<DspConfig>({ ...playerStore.dsp, ...pendingDsp });
  const crossfadeSeconds = $derived(dsp.crossfadeMs / 1000);
  const settings = $derived(settingsStore.settings);

  function errorText(err: unknown, fallback: string): string {
    if (err && typeof err === 'object' && 'message' in err) {
      const m = (err as { message?: unknown }).message;
      if (typeof m === 'string' && m.length > 0) return m;
    }
    return fallback;
  }

  async function flushDsp(): Promise<void> {
    dspTimer = null;
    const sent = pendingDsp;
    if (Object.keys(sent).length === 0) return;
    try {
      await playerStore.setDsp(sent);
      dspError = null;
    } catch (err) {
      dspError = errorText(err, 'No se pudo aplicar la configuración de audio.');
    } finally {
      // Solo se descartan las claves que no cambiaron mientras se enviaba.
      const rest: Partial<DspConfig> = {};
      for (const key of Object.keys(pendingDsp) as (keyof DspConfig)[]) {
        if (pendingDsp[key] !== sent[key]) Object.assign(rest, { [key]: pendingDsp[key] });
      }
      pendingDsp = rest;
      if (Object.keys(rest).length > 0 && dspTimer === null) void flushDsp();
    }
  }

  function queueDsp(partial: Partial<DspConfig>): void {
    pendingDsp = { ...pendingDsp, ...partial };
    if (dspTimer) clearTimeout(dspTimer);
    dspTimer = setTimeout(() => void flushDsp(), DSP_DEBOUNCE_MS);
  }

  $effect(() => {
    return () => {
      if (dspTimer) {
        clearTimeout(dspTimer);
        void flushDsp();
      }
    };
  });

  function formatCrossfade(seconds: number): string {
    return seconds <= 0 ? 'Desactivado' : `${seconds.toFixed(1)} s`;
  }

  function formatSpeed(speed: number): string {
    return `${speed.toFixed(2)}×`;
  }

  // --- Ajustes persistidos en Settings ---
  let settingsError = $state<string | null>(null);

  async function updateSettings(
    partial: Parameters<typeof settingsStore.update>[0],
  ): Promise<void> {
    try {
      await settingsStore.update(partial);
      settingsError = null;
    } catch (err) {
      settingsError = errorText(err, 'No se pudo guardar el ajuste.');
    }
  }

  // --- Análisis de sonoridad ---
  let loudnessStarted = $state(false);
  let loudnessError = $state<string | null>(null);
  let cancelRequested = $state(false);

  const loudness = $derived(libraryStore.loudnessProgress);
  const loudnessRunning = $derived(loudness?.phase === 'working');
  const loudnessPercent = $derived(
    loudness && loudness.total > 0
      ? Math.min(100, Math.max(0, Math.round((loudness.done / loudness.total) * 100)))
      : 0,
  );
  const showLoudnessStatus = $derived(loudness !== null && (loudnessRunning || loudnessStarted));

  $effect(() => {
    if (!loudnessRunning) cancelRequested = false;
  });

  async function startLoudness(): Promise<void> {
    loudnessError = null;
    loudnessStarted = true;
    cancelRequested = false;
    try {
      // Solo pistas sin ReplayGain: `onlyMissing = true`.
      await libraryStore.analyzeLoudness(null, true);
    } catch (err) {
      loudnessError = errorText(err, 'No se pudo iniciar el análisis de sonoridad.');
    }
  }

  async function cancelLoudness(): Promise<void> {
    cancelRequested = true;
    try {
      await libraryStore.cancelLoudness();
    } catch (err) {
      cancelRequested = false;
      loudnessError = errorText(err, 'No se pudo cancelar el análisis.');
    }
  }
</script>

<section class="settings-section" id="settings-audio" aria-labelledby="settings-audio-title">
  <NeuPanel variant="raised" padding="md">
    <div class="section-title-wrap">
      <Icon name="sliders" size={20} />
      <h2 class="section-title" id="settings-audio-title">Audio</h2>
    </div>

    <!-- Ecualizador -->
    <div class="audio-block">
      <h3 class="block-title">Ecualizador</h3>
      <EqPanel />
      <div class="setting-row">
        <div class="setting-text">
          <span class="setting-name">Preset propio por pista</span>
          <span class="setting-hint">
            Usa el preset de ecualizador asignado a cada pista (desde su ficha) en lugar del global
          </span>
        </div>
        <NeuToggle
          checked={settings.perTrackEq ?? true}
          ariaLabel="Usar el preset de ecualizador propio de cada pista"
          onchange={(v) => void updateSettings({ perTrackEq: v })}
        />
      </div>
    </div>

    <!-- Reproducción: crossfade, silencios, velocidad, mono -->
    <div class="audio-block">
      <h3 class="block-title">Reproducción</h3>

      <div class="setting-row">
        <div class="setting-text">
          <span class="setting-name">Crossfade</span>
          <span class="setting-hint">
            Fundido entre pistas (0 a 12 s). Con 0 se mantiene la reproducción sin pausas (gapless)
          </span>
        </div>
        <div class="slider-group">
          <div class="slider-wrap">
            <NeuSlider
              value={crossfadeSeconds}
              min={0}
              max={12}
              step={0.5}
              ariaLabel="Duración del crossfade en segundos"
              onchange={(v) => queueDsp({ crossfadeMs: Math.round(v * 1000) })}
            />
          </div>
          <span class="value-text">{formatCrossfade(crossfadeSeconds)}</span>
        </div>
      </div>

      <div class="setting-row">
        <div class="setting-text">
          <span class="setting-name">Crossfade también al saltar</span>
          <span class="setting-hint">Aplica el fundido al pulsar siguiente o anterior</span>
        </div>
        <NeuToggle
          checked={dsp.crossfadeOnManualSkip}
          disabled={dsp.crossfadeMs === 0}
          ariaLabel="Aplicar el crossfade también al saltar de pista"
          onchange={(v) => queueDsp({ crossfadeOnManualSkip: v })}
        />
      </div>

      <div class="setting-row">
        <div class="setting-text">
          <span class="setting-name">Saltar silencios</span>
          <span class="setting-hint">Recorta los silencios de inicio y fin de cada pista</span>
        </div>
        <NeuToggle
          checked={dsp.skipSilence}
          ariaLabel="Saltar silencios"
          onchange={(v) => queueDsp({ skipSilence: v })}
        />
      </div>

      <div class="setting-row">
        <div class="setting-text">
          <span class="setting-name">Velocidad de reproducción</span>
          <span class="setting-hint">De 0.5× a 2.0×</span>
        </div>
        <div class="slider-group">
          <div class="slider-wrap">
            <NeuSlider
              value={dsp.speed}
              min={0.5}
              max={2}
              step={0.05}
              ariaLabel="Velocidad de reproducción"
              onchange={(v) => queueDsp({ speed: v })}
            />
          </div>
          <span class="value-text">{formatSpeed(dsp.speed)}</span>
          <button
            type="button"
            class="mini-btn"
            onclick={() => queueDsp({ speed: 1 })}
            disabled={dsp.speed === 1}
            aria-label="Restablecer la velocidad a 1×"
            title="Restablecer a 1×"
          >
            <Icon name="refresh" size={14} />
          </button>
        </div>
      </div>

      <div class="setting-row">
        <div class="setting-text">
          <span class="setting-name-with-badge">
            <span class="setting-name">Conservar tono</span>
            <span class="experimental-badge" title="Función experimental">Experimental</span>
          </span>
          <span class="setting-hint">
            Mantiene el tono al cambiar la velocidad (estiramiento temporal WSOLA, experimental:
            puede introducir artefactos). Desactivado, el tono cambia con la velocidad
          </span>
        </div>
        <NeuToggle
          checked={dsp.preservePitch}
          ariaLabel="Conservar tono al cambiar la velocidad (experimental)"
          onchange={(v) => queueDsp({ preservePitch: v })}
        />
      </div>

      <div class="setting-row">
        <div class="setting-text">
          <span class="setting-name">Modo mono</span>
          <span class="setting-hint">Mezcla los canales izquierdo y derecho en uno solo</span>
        </div>
        <NeuToggle
          checked={dsp.mono}
          ariaLabel="Modo mono"
          onchange={(v) => queueDsp({ mono: v })}
        />
      </div>

      {#if dspError}
        <div class="status-error" role="alert">
          <Icon name="alert-triangle" size={14} />
          <span>{dspError}</span>
        </div>
      {/if}
    </div>

    <!-- Dispositivos -->
    <div class="audio-block">
      <h3 class="block-title">Dispositivos</h3>

      <div class="setting-row">
        <div class="setting-text">
          <span class="setting-name">Pausar al desconectar los auriculares</span>
          <span class="setting-hint"
            >Detiene la reproducción si se retira el dispositivo de salida</span
          >
        </div>
        <NeuToggle
          checked={settings.pauseOnHeadphoneDisconnect ?? true}
          ariaLabel="Pausar al desconectar los auriculares"
          onchange={(v) => void updateSettings({ pauseOnHeadphoneDisconnect: v })}
        />
      </div>

      <div class="setting-row">
        <div class="setting-text">
          <span class="setting-name">Seguir el dispositivo predeterminado</span>
          <span class="setting-hint">
            Cambia la salida cuando cambia el dispositivo predeterminado de Windows
          </span>
        </div>
        <NeuToggle
          checked={settings.followDefaultDevice ?? true}
          ariaLabel="Seguir el dispositivo de audio predeterminado"
          onchange={(v) => void updateSettings({ followDefaultDevice: v })}
        />
      </div>

      {#if settingsError}
        <div class="status-error" role="alert">
          <Icon name="alert-triangle" size={14} />
          <span>{settingsError}</span>
        </div>
      {/if}
    </div>

    <!-- Sonoridad -->
    <div class="audio-block">
      <h3 class="block-title">Sonoridad</h3>

      <div class="setting-row">
        <div class="setting-text">
          <span class="setting-name">Analizar sonoridad</span>
          <span class="setting-hint">
            Calcula la ganancia (EBU R128) solo de las pistas que no tienen ReplayGain
          </span>
        </div>
        <div class="loudness-actions">
          <NeuButton
            size="sm"
            variant="accent"
            onclick={() => void startLoudness()}
            disabled={loudnessRunning}
            ariaLabel="Analizar sonoridad de las pistas sin ReplayGain"
          >
            <Icon name="refresh" size={14} />
            <span>Analizar sonoridad</span>
          </NeuButton>
          {#if loudnessRunning}
            <NeuButton
              size="sm"
              onclick={() => void cancelLoudness()}
              disabled={cancelRequested}
              ariaLabel="Cancelar el análisis de sonoridad"
            >
              <Icon name="close" size={14} />
              <span>{cancelRequested ? 'Cancelando…' : 'Cancelar'}</span>
            </NeuButton>
          {/if}
        </div>
      </div>

      {#if showLoudnessStatus && loudness}
        <div class="loudness-status" class:is-error={loudness.phase === 'error'}>
          <div class="loudness-status-row">
            <span class="loudness-status-title">
              {#if loudness.phase === 'working'}
                Analizando…
              {:else if loudness.phase === 'done'}
                Análisis finalizado
              {:else}
                Error en el análisis
              {/if}
            </span>
            <span class="value-text">{loudness.done} / {loudness.total}</span>
          </div>
          <div
            class="loudness-bar"
            role="progressbar"
            aria-label="Progreso del análisis de sonoridad"
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={loudnessPercent}
          >
            <div class="loudness-bar-fill" style="width: {loudnessPercent}%;"></div>
          </div>
          {#if loudness.message}
            <span class="setting-hint">{loudness.message}</span>
          {/if}
        </div>
      {/if}

      {#if loudnessError}
        <div class="status-error" role="alert">
          <Icon name="alert-triangle" size={14} />
          <span>{loudnessError}</span>
        </div>
      {/if}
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
    color: var(--brand-magenta);
  }

  .section-title {
    font-size: var(--fs-md);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
    margin: 0;
  }

  .audio-block {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    margin-top: var(--space-5);
    padding-top: var(--space-4);
    border-top: 1px solid var(--divider);
  }

  .block-title {
    margin: 0;
    font-size: var(--fs-xs);
    font-weight: var(--fw-bold);
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--text-secondary);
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

  .setting-name-with-badge {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  .setting-hint {
    font-size: var(--fs-xs);
    color: var(--text-muted);
    line-height: 1.5;
  }

  .experimental-badge {
    display: inline-flex;
    align-items: center;
    padding: 1px var(--space-2);
    border-radius: var(--radius-sm);
    border: 1px solid var(--status-warning);
    color: var(--status-warning);
    font-family: var(--font-mono);
    font-size: 10px;
    font-weight: var(--fw-bold);
    text-transform: uppercase;
    letter-spacing: 0.05em;
  }

  .slider-group {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    min-width: 300px;
    flex-shrink: 0;
  }

  .slider-wrap {
    flex: 1;
  }

  .value-text {
    font-family: var(--font-mono);
    font-variant-numeric: tabular-nums;
    font-size: var(--fs-xs);
    color: var(--text-secondary);
    min-width: 72px;
    text-align: right;
    white-space: nowrap;
  }

  .mini-btn {
    width: 28px;
    height: 28px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    padding: 0;
    border: none;
    outline: none;
    background: transparent;
    color: var(--text-secondary);
    border-radius: var(--radius-sm);
    cursor: pointer;
  }

  .mini-btn:hover:not(:disabled) {
    color: var(--text-primary);
  }

  .mini-btn:disabled {
    opacity: 0.4;
    cursor: not-allowed;
  }

  .mini-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  .loudness-actions {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    flex-wrap: wrap;
    justify-content: flex-end;
  }

  .loudness-status {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    padding: var(--space-3);
    border-radius: var(--radius-control);
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
  }

  .loudness-status.is-error .loudness-status-title {
    color: var(--status-danger);
  }

  .loudness-status-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
  }

  .loudness-status-title {
    font-size: var(--fs-sm);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
  }

  .loudness-bar {
    height: 6px;
    border-radius: var(--radius-round);
    background-color: var(--divider);
    overflow: hidden;
  }

  .loudness-bar-fill {
    height: 100%;
    background-color: var(--brand-magenta);
    border-radius: var(--radius-round);
    transition: width var(--dur-fast) var(--ease-out);
  }

  .status-error {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    font-size: var(--fs-xs);
    color: var(--status-danger);
  }

  :global([data-contrast='high']) .loudness-status {
    border: 1px solid var(--border-contrast);
  }

  :global([data-style='retro-jp']) .section-title {
    font-family: var(--font-mono);
    font-size: var(--fs-sm);
    text-transform: uppercase;
    letter-spacing: 0.07em;
  }

  :global([data-style='retro-jp']) .block-title {
    font-family: var(--font-mono);
    color: var(--retro-champagne);
  }

  :global([data-style='retro-jp']) .experimental-badge {
    border-radius: 999px;
  }

  :global([data-style='retro-jp']) .loudness-status {
    box-shadow: none;
    border: 1.5px solid var(--text-secondary);
  }

  :global([data-style='retro-jp']) .loudness-bar {
    border-radius: 0;
  }

  :global([data-style='retro-jp']) .loudness-bar-fill {
    border-radius: 0;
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

  :global([data-style='bw']) .block-title {
    font-family: var(--font-mono);
    color: var(--text-primary);
  }

  :global([data-style='bw']) .experimental-badge {
    border-radius: 0;
    border-color: var(--text-primary);
    color: var(--text-primary);
  }

  :global([data-style='bw']) .loudness-status {
    box-shadow: none;
    border: 1px solid var(--divider);
    border-radius: 0;
  }

  :global([data-style='bw']) .loudness-bar,
  :global([data-style='bw']) .loudness-bar-fill {
    border-radius: 0;
  }

  :global([data-style='bw']) .loudness-bar-fill {
    transition: none;
  }

  @media (max-width: 720px) {
    .setting-row {
      flex-direction: column;
      align-items: flex-start;
    }

    .slider-group {
      width: 100%;
      min-width: 0;
    }
  }
</style>
