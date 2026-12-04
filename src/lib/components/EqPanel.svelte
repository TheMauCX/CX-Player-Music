<script module lang="ts">
  /** Retardo (ms) con el que se agrupan los cambios antes de aplicarlos al motor. */
  export const EQ_APPLY_DEBOUNCE_MS = 50;
</script>

<script lang="ts">
  import { onMount } from 'svelte';
  import type { EqBand, EqBandKind, EqPreset, EqState } from '../ipc/types';
  import { pickOpenFile } from '../ipc';
  import { playerStore } from '../stores';
  import {
    EQ_BAND_KINDS,
    EQ_BAND_KIND_LABELS,
    EQ_MAX_BANDS,
    EQ_MAX_FREQ_HZ,
    EQ_MAX_GAIN_DB,
    EQ_MAX_PREAMP_DB,
    EQ_MAX_Q,
    EQ_MIN_FREQ_HZ,
    EQ_MIN_GAIN_DB,
    EQ_MIN_PREAMP_DB,
    EQ_MIN_Q,
    bandIgnoresGain,
    clampBand,
    clampPreamp,
    createBand,
    suggestNewBandFreq,
  } from '../eq-math';
  import EqCurveCanvas from './EqCurveCanvas.svelte';
  import NeuButton from './NeuButton.svelte';
  import NeuSlider from './NeuSlider.svelte';
  import NeuToggle from './NeuToggle.svelte';
  import Icon from './Icon.svelte';

  interface Props {
    /** Versión reducida (activar, preset y preamplificación) para el acceso rápido de la barra. */
    compact?: boolean;
  }

  let { compact = false }: Props = $props();

  // --- Estado: los cambios locales se muestran al instante y se aplican con debounce ---
  let pending = $state<EqState | null>(null);
  const view = $derived<EqState>(pending ?? playerStore.eq);
  const presets = $derived(playerStore.eqPresets);
  const selectedPreset = $derived<EqPreset | null>(
    presets.find((p) => p.id === view.presetId) ?? null,
  );
  const builtinPresets = $derived(presets.filter((p) => p.source === 'builtin'));
  const userPresets = $derived(presets.filter((p) => p.source === 'user'));
  const autoeqPresets = $derived(presets.filter((p) => p.source === 'autoeq'));

  let selectedBand = $state<number | null>(null);
  let errorMessage = $state<string | null>(null);
  let savingName = $state<string | null>(null);
  let confirmingDelete = $state(false);
  let importing = $state(false);

  let timer: ReturnType<typeof setTimeout> | null = null;
  let sending = false;

  function errorText(err: unknown, fallback: string): string {
    if (err && typeof err === 'object' && 'message' in err) {
      const m = (err as { message?: unknown }).message;
      if (typeof m === 'string' && m.length > 0) return m;
    }
    return fallback;
  }

  async function flush(): Promise<void> {
    timer = null;
    const toSend = pending;
    if (!toSend) return;
    if (sending) return;
    sending = true;
    try {
      await playerStore.setEq(toSend);
      errorMessage = null;
    } catch (err) {
      errorMessage = errorText(err, 'No se pudo aplicar el ecualizador.');
    } finally {
      sending = false;
      if (pending === toSend) pending = null;
      else if (pending && timer === null) void flush();
    }
  }

  function schedule(next: EqState): void {
    pending = next;
    if (timer) clearTimeout(timer);
    timer = setTimeout(() => void flush(), EQ_APPLY_DEBOUNCE_MS);
  }

  function commit(patch: Partial<EqState>): void {
    const base = view;
    schedule({ ...base, bands: base.bands.map((b) => ({ ...b })), ...patch });
  }

  onMount(() => {
    if (playerStore.eqPresets.length === 0) {
      void playerStore.loadEqPresets().catch(() => {
        // Sin backend: la lista de presets queda vacía.
      });
    }
    return () => {
      // Al cerrar el panel no se pierde el último cambio pendiente.
      if (timer) {
        clearTimeout(timer);
        void flush();
      }
    };
  });

  // --- Acciones del EQ ---
  function setEnabled(enabled: boolean): void {
    commit({ enabled });
  }

  function setPreamp(db: number): void {
    commit({ preampDb: clampPreamp(db), presetId: null });
  }

  function applyBands(bands: EqBand[]): void {
    commit({ bands, presetId: null });
  }

  function applyPreset(preset: EqPreset): void {
    selectedBand = null;
    commit({
      presetId: preset.id,
      preampDb: preset.preampDb,
      bands: preset.bands.map((b) => ({ ...b })),
    });
  }

  function handlePresetChange(event: Event): void {
    const raw = (event.currentTarget as HTMLSelectElement).value;
    confirmingDelete = false;
    if (raw === '') {
      commit({ presetId: null });
      return;
    }
    const preset = presets.find((p) => p.id === Number(raw));
    if (preset) applyPreset(preset);
  }

  function addBand(): void {
    if (view.bands.length >= EQ_MAX_BANDS) return;
    const band = createBand('peaking', suggestNewBandFreq(view.bands));
    const index = view.bands.length;
    applyBands([...view.bands.map((b) => ({ ...b })), band]);
    selectedBand = index;
  }

  function removeBand(index: number): void {
    applyBands(view.bands.filter((_, i) => i !== index).map((b) => ({ ...b })));
    selectedBand = null;
  }

  function updateBand(index: number, patch: Partial<EqBand>): void {
    applyBands(view.bands.map((b, i) => (i === index ? clampBand({ ...b, ...patch }) : { ...b })));
  }

  function resetEq(): void {
    selectedBand = null;
    commit({ presetId: null, preampDb: 0, bands: [] });
  }

  function readNumber(event: Event, min: number, max: number): number | null {
    const input = event.currentTarget as HTMLInputElement;
    const value = Number(input.value.replace(',', '.'));
    if (input.value.trim() === '' || !Number.isFinite(value)) return null;
    const clamped = Math.min(max, Math.max(min, value));
    input.value = String(clamped);
    return clamped;
  }

  function onFreqInput(event: Event, index: number): void {
    const v = readNumber(event, EQ_MIN_FREQ_HZ, EQ_MAX_FREQ_HZ);
    if (v !== null) updateBand(index, { freqHz: v });
  }

  function onGainInput(event: Event, index: number): void {
    const v = readNumber(event, EQ_MIN_GAIN_DB, EQ_MAX_GAIN_DB);
    if (v !== null) updateBand(index, { gainDb: v });
  }

  function onQInput(event: Event, index: number): void {
    const v = readNumber(event, EQ_MIN_Q, EQ_MAX_Q);
    if (v !== null) updateBand(index, { q: v });
  }

  function onKindChange(event: Event, index: number): void {
    updateBand(index, { kind: (event.currentTarget as HTMLSelectElement).value as EqBandKind });
  }

  // --- Presets: guardar como, borrar, importar ---
  function startSave(): void {
    errorMessage = null;
    confirmingDelete = false;
    savingName = selectedPreset && selectedPreset.source !== 'builtin' ? selectedPreset.name : '';
  }

  async function confirmSave(): Promise<void> {
    const name = (savingName ?? '').trim();
    if (name.length === 0) {
      errorMessage = 'Escribe un nombre para el preset.';
      return;
    }
    const snapshot = view;
    try {
      const saved = await playerStore.saveEqPreset({
        id: null,
        name,
        preampDb: snapshot.preampDb,
        bands: snapshot.bands.map((b) => ({ ...b })),
      });
      savingName = null;
      errorMessage = null;
      commit({ presetId: saved.id });
    } catch (err) {
      errorMessage = errorText(err, 'No se pudo guardar el preset.');
    }
  }

  function onSaveKeyDown(event: KeyboardEvent): void {
    if (event.key === 'Enter') {
      event.preventDefault();
      void confirmSave();
    } else if (event.key === 'Escape') {
      event.preventDefault();
      savingName = null;
    }
  }

  async function confirmDelete(): Promise<void> {
    const preset = selectedPreset;
    confirmingDelete = false;
    if (!preset || preset.source === 'builtin') return;
    try {
      await playerStore.deleteEqPreset(preset.id);
      if (view.presetId === preset.id) commit({ presetId: null });
      errorMessage = null;
    } catch (err) {
      errorMessage = errorText(err, 'No se pudo borrar el preset.');
    }
  }

  async function importAutoeq(): Promise<void> {
    if (importing) return;
    importing = true;
    try {
      const path = await pickOpenFile([{ name: 'AutoEQ ParametricEQ', extensions: ['txt'] }]);
      if (!path) return;
      const preset = await playerStore.importAutoeq(path);
      applyPreset(preset);
      errorMessage = null;
    } catch (err) {
      errorMessage = errorText(err, 'No se pudo importar el archivo de AutoEQ.');
    } finally {
      importing = false;
    }
  }
</script>

<div class="eq-panel" class:is-compact={compact}>
  <div class="eq-toolbar">
    <div class="eq-enable">
      <NeuToggle checked={view.enabled} ariaLabel="Activar ecualizador" onchange={setEnabled} />
      <span class="eq-title">Ecualizador</span>
      <span class="eq-state-pill" class:is-on={view.enabled}>
        {#if view.enabled}
          <Icon name="check" size={11} />
        {/if}
        <span>{view.enabled ? 'Activo' : 'Desactivado'}</span>
      </span>
    </div>

    <div class="eq-preset-controls">
      <select
        class="eq-select"
        value={view.presetId === null ? '' : String(view.presetId)}
        onchange={handlePresetChange}
        aria-label="Preset del ecualizador"
      >
        <option value="">Personalizado</option>
        {#if builtinPresets.length > 0}
          <optgroup label="Integrados">
            {#each builtinPresets as p (p.id)}
              <option value={String(p.id)}>{p.name}</option>
            {/each}
          </optgroup>
        {/if}
        {#if userPresets.length > 0}
          <optgroup label="Mis presets">
            {#each userPresets as p (p.id)}
              <option value={String(p.id)}>{p.name}</option>
            {/each}
          </optgroup>
        {/if}
        {#if autoeqPresets.length > 0}
          <optgroup label="AutoEQ">
            {#each autoeqPresets as p (p.id)}
              <option value={String(p.id)}>{p.name}</option>
            {/each}
          </optgroup>
        {/if}
      </select>

      {#if !compact}
        <NeuButton size="sm" onclick={startSave} ariaLabel="Guardar como preset de usuario">
          <Icon name="plus" size={14} />
          <span>Guardar como</span>
        </NeuButton>
        <NeuButton
          size="sm"
          onclick={() => (confirmingDelete = true)}
          disabled={!selectedPreset || selectedPreset.source === 'builtin'}
          ariaLabel="Borrar el preset seleccionado"
        >
          <Icon name="trash" size={14} />
          <span>Borrar</span>
        </NeuButton>
        <NeuButton
          size="sm"
          onclick={importAutoeq}
          disabled={importing}
          ariaLabel="Importar AutoEQ"
        >
          <Icon name="download" size={14} />
          <span>Importar AutoEQ</span>
        </NeuButton>
      {/if}
    </div>
  </div>

  {#if !compact && selectedPreset?.source === 'builtin'}
    <p class="eq-note">
      Los presets integrados no se editan: cualquier cambio crea una curva personalizada que puedes
      guardar con «Guardar como».
    </p>
  {/if}

  {#if savingName !== null}
    <div class="eq-inline-form" role="group" aria-label="Guardar preset">
      <input
        class="eq-input eq-name-input"
        type="text"
        maxlength="60"
        placeholder="Nombre del preset"
        aria-label="Nombre del preset"
        bind:value={savingName}
        onkeydown={onSaveKeyDown}
      />
      <NeuButton size="sm" variant="accent" onclick={() => void confirmSave()}>
        <Icon name="check" size={14} />
        <span>Guardar</span>
      </NeuButton>
      <NeuButton size="sm" onclick={() => (savingName = null)}>
        <Icon name="close" size={14} />
        <span>Cancelar</span>
      </NeuButton>
    </div>
  {/if}

  {#if confirmingDelete && selectedPreset}
    <div class="eq-inline-form" role="alertdialog" aria-label="Confirmar borrado">
      <span class="eq-confirm-text">¿Borrar el preset «{selectedPreset.name}»?</span>
      <NeuButton size="sm" variant="accent" onclick={() => void confirmDelete()}>
        <Icon name="trash" size={14} />
        <span>Borrar</span>
      </NeuButton>
      <NeuButton size="sm" onclick={() => (confirmingDelete = false)}>
        <span>Conservar</span>
      </NeuButton>
    </div>
  {/if}

  <div class="eq-preamp-row">
    <span class="eq-label">Preamplificación</span>
    <div class="eq-preamp-slider">
      <NeuSlider
        value={view.preampDb}
        min={EQ_MIN_PREAMP_DB}
        max={EQ_MAX_PREAMP_DB}
        step={0.5}
        ariaLabel="Preamplificación del ecualizador"
        onchange={setPreamp}
      />
    </div>
    <span class="eq-value">{view.preampDb > 0 ? '+' : ''}{view.preampDb.toFixed(1)} dB</span>
  </div>

  {#if !compact}
    <EqCurveCanvas
      bands={view.bands}
      preampDb={view.preampDb}
      enabled={view.enabled}
      selectedIndex={selectedBand}
      onselect={(i) => (selectedBand = i)}
      onchange={applyBands}
      onremove={removeBand}
    />
    <p class="eq-hint">
      Arrastra los puntos para cambiar frecuencia y ganancia; la rueda del ratón ajusta Q. Con el
      teclado: Tab entre bandas, flechas para frecuencia y ganancia, Re Pág / Av Pág para Q, Supr
      para quitar.
    </p>

    <div class="eq-bands-head">
      <span class="eq-label">Bandas ({view.bands.length}/{EQ_MAX_BANDS})</span>
      <div class="eq-bands-actions">
        <NeuButton
          size="sm"
          onclick={addBand}
          disabled={view.bands.length >= EQ_MAX_BANDS}
          ariaLabel="Añadir banda"
        >
          <Icon name="plus" size={14} />
          <span>Añadir banda</span>
        </NeuButton>
        <NeuButton
          size="sm"
          onclick={resetEq}
          disabled={view.bands.length === 0 && view.preampDb === 0}
          ariaLabel="Restablecer ecualizador"
        >
          <Icon name="refresh" size={14} />
          <span>Restablecer</span>
        </NeuButton>
      </div>
    </div>

    {#if view.bands.length === 0}
      <p class="eq-empty">Sin bandas: elige un preset o añade una banda.</p>
    {:else}
      <div class="eq-band-list" role="list">
        <div class="eq-band-row eq-band-header" aria-hidden="true">
          <span>#</span>
          <span>Tipo</span>
          <span>Frecuencia (Hz)</span>
          <span>Ganancia (dB)</span>
          <span>Q</span>
          <span></span>
        </div>
        {#each view.bands as band, i (i)}
          <div
            class="eq-band-row"
            class:is-selected={selectedBand === i}
            role="listitem"
            onfocusin={() => (selectedBand = i)}
          >
            <span class="eq-band-num">{i + 1}</span>
            <select
              class="eq-select eq-select-sm"
              value={band.kind}
              onchange={(e) => onKindChange(e, i)}
              aria-label="Tipo de filtro de la banda {i + 1}"
            >
              {#each EQ_BAND_KINDS as kind (kind)}
                <option value={kind}>{EQ_BAND_KIND_LABELS[kind]}</option>
              {/each}
            </select>
            <input
              class="eq-input"
              type="number"
              min={EQ_MIN_FREQ_HZ}
              max={EQ_MAX_FREQ_HZ}
              step="1"
              value={band.freqHz}
              onchange={(e) => onFreqInput(e, i)}
              aria-label="Frecuencia de la banda {i + 1} en hercios"
            />
            <input
              class="eq-input"
              type="number"
              min={EQ_MIN_GAIN_DB}
              max={EQ_MAX_GAIN_DB}
              step="0.1"
              value={band.gainDb}
              disabled={bandIgnoresGain(band.kind)}
              onchange={(e) => onGainInput(e, i)}
              aria-label="Ganancia de la banda {i + 1} en decibelios"
            />
            <input
              class="eq-input"
              type="number"
              min={EQ_MIN_Q}
              max={EQ_MAX_Q}
              step="0.1"
              value={band.q}
              onchange={(e) => onQInput(e, i)}
              aria-label="Q de la banda {i + 1}"
            />
            <button
              type="button"
              class="eq-remove-btn"
              onclick={() => removeBand(i)}
              aria-label="Quitar banda {i + 1}"
              title="Quitar banda"
            >
              <Icon name="trash" size={14} />
            </button>
          </div>
        {/each}
      </div>
    {/if}
  {/if}

  {#if errorMessage}
    <div class="eq-error" role="alert">
      <Icon name="alert-triangle" size={14} />
      <span>{errorMessage}</span>
    </div>
  {/if}
</div>

<style>
  .eq-panel {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    width: 100%;
    box-sizing: border-box;
  }

  .eq-toolbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    flex-wrap: wrap;
  }

  .eq-enable {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  .eq-title {
    font-size: var(--fs-sm);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
  }

  .eq-state-pill {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px var(--space-2);
    border-radius: var(--radius-sm);
    font-family: var(--font-mono);
    font-size: 11px;
    color: var(--text-muted);
    border: 1px solid var(--divider);
  }

  .eq-state-pill.is-on {
    color: var(--text-accent);
    background-color: var(--brand-magenta-subtle);
    border-color: transparent;
  }

  .eq-preset-controls {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    flex-wrap: wrap;
  }

  .eq-select,
  .eq-input {
    background-color: var(--surface);
    color: var(--text-primary);
    box-shadow: var(--neu-inset);
    border: 1px solid var(--divider);
    border-radius: var(--radius-control);
    padding: var(--space-2) var(--space-3);
    font-family: var(--font-sans);
    font-size: var(--fs-xs);
    outline: none;
    box-sizing: border-box;
    min-width: 0;
  }

  .eq-select {
    cursor: pointer;
    min-width: 160px;
  }

  .eq-select-sm {
    min-width: 0;
    width: 100%;
  }

  .eq-input {
    width: 100%;
    font-family: var(--font-mono);
    font-variant-numeric: tabular-nums;
  }

  .eq-name-input {
    flex: 1;
    min-width: 160px;
    font-family: var(--font-sans);
  }

  .eq-input:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .eq-select:focus-visible,
  .eq-input:focus-visible {
    box-shadow: var(--glow-active);
  }

  .eq-note,
  .eq-hint,
  .eq-empty {
    margin: 0;
    font-size: var(--fs-xs);
    color: var(--text-muted);
    line-height: 1.5;
  }

  .eq-inline-form {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    flex-wrap: wrap;
  }

  .eq-confirm-text {
    font-size: var(--fs-sm);
    color: var(--text-primary);
  }

  .eq-preamp-row {
    display: flex;
    align-items: center;
    gap: var(--space-3);
  }

  .eq-label {
    font-size: var(--fs-xs);
    font-weight: var(--fw-bold);
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--text-secondary);
    white-space: nowrap;
  }

  .eq-preamp-slider {
    flex: 1;
    min-width: 120px;
  }

  .eq-value {
    font-family: var(--font-mono);
    font-variant-numeric: tabular-nums;
    font-size: var(--fs-xs);
    color: var(--text-secondary);
    min-width: 64px;
    text-align: right;
  }

  .eq-bands-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    flex-wrap: wrap;
  }

  .eq-bands-actions {
    display: flex;
    gap: var(--space-2);
  }

  /* Lista de bandas: filas planas (--neu-flat), sin sombras */
  .eq-band-list {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .eq-band-row {
    display: grid;
    grid-template-columns: 28px minmax(110px, 1.4fr) repeat(3, minmax(64px, 1fr)) 32px;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-1) var(--space-2);
    border-left: 3px solid transparent;
    border-radius: var(--radius-sm);
    box-shadow: var(--neu-flat);
  }

  .eq-band-row:not(.eq-band-header):hover {
    background-color: var(--surface-row-hover);
  }

  .eq-band-row.is-selected {
    background-color: var(--surface-row-active);
    border-left-color: var(--brand-magenta);
  }

  .eq-band-header {
    font-size: 10px;
    font-weight: var(--fw-bold);
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--text-muted);
  }

  .eq-band-num {
    font-family: var(--font-mono);
    font-variant-numeric: tabular-nums;
    font-size: var(--fs-xs);
    font-weight: var(--fw-bold);
    color: var(--text-secondary);
    text-align: center;
  }

  .eq-band-row.is-selected .eq-band-num {
    color: var(--text-accent);
  }

  .eq-remove-btn {
    width: 28px;
    height: 28px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    border: none;
    outline: none;
    background: transparent;
    color: var(--text-muted);
    border-radius: var(--radius-sm);
    cursor: pointer;
    padding: 0;
  }

  .eq-remove-btn:hover {
    color: var(--status-danger);
  }

  .eq-remove-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  .eq-error {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    font-size: var(--fs-xs);
    color: var(--status-danger);
  }

  .is-compact .eq-toolbar {
    flex-direction: column;
    align-items: stretch;
  }

  .is-compact .eq-preamp-row {
    flex-wrap: wrap;
    gap: var(--space-1) var(--space-3);
  }

  .is-compact .eq-label {
    flex-basis: 100%;
  }

  .is-compact .eq-select {
    flex: 1;
    min-width: 0;
  }

  .is-compact .eq-preset-controls {
    flex: 1;
    min-width: 0;
  }

  :global([data-contrast='high']) .eq-select,
  :global([data-contrast='high']) .eq-input {
    border: 1px solid var(--border-contrast);
  }

  /* retro-jp: controles de cápsula con contorno técnico */
  :global([data-style='retro-jp']) .eq-select,
  :global([data-style='retro-jp']) .eq-input {
    box-shadow: none;
    border: var(--control-border);
    border-color: var(--text-secondary);
    border-radius: 999px;
    font-family: var(--font-mono);
  }

  :global([data-style='retro-jp']) .eq-select:focus-visible,
  :global([data-style='retro-jp']) .eq-input:focus-visible {
    box-shadow: var(--glow-active);
    border-color: var(--brand-magenta);
  }

  :global([data-style='retro-jp']) .eq-state-pill {
    border-radius: 999px;
    border-color: var(--text-secondary);
  }

  :global([data-style='retro-jp']) .eq-state-pill.is-on {
    border-color: var(--retro-amber);
    color: var(--retro-amber);
  }

  :global([data-style='retro-jp']) .eq-label,
  :global([data-style='retro-jp']) .eq-band-header {
    font-family: var(--font-mono);
  }

  /* bw: controles rectangulares de regla editorial; la fila activa se invierte */
  :global([data-style='bw']) .eq-select,
  :global([data-style='bw']) .eq-input {
    box-shadow: none;
    border: 1px solid var(--divider);
    font-family: var(--font-mono);
  }

  :global([data-style='bw']) .eq-select:focus-visible,
  :global([data-style='bw']) .eq-input:focus-visible {
    box-shadow: var(--glow-active);
    border-color: var(--border-contrast);
  }

  :global([data-style='bw']) .eq-state-pill {
    border-radius: 0;
    border-color: var(--text-secondary);
  }

  :global([data-style='bw']) .eq-state-pill.is-on {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border-color: var(--surface-contrast);
  }

  :global([data-style='bw']) .eq-label,
  :global([data-style='bw']) .eq-band-header {
    font-family: var(--font-mono);
  }

  :global([data-style='bw']) .eq-band-row.is-selected {
    background-color: var(--surface-contrast);
    border-left-color: var(--surface-contrast);
  }

  :global([data-style='bw']) .eq-band-row.is-selected .eq-band-num {
    color: var(--text-on-contrast);
  }

  @media (max-width: 640px) {
    .eq-band-row {
      grid-template-columns: 24px 1fr 1fr 28px;
    }

    .eq-band-header {
      display: none;
    }
  }
</style>
