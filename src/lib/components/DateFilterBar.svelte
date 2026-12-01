<script lang="ts">
  import type { DateField } from '../ipc/types';
  import type { DateFilterState, DateRangePreset } from '../date-filter';
  import { isDateFilterActive } from '../date-filter';
  import Icon from './Icon.svelte';

  interface Props {
    filter: DateFilterState;
    onChange?: (next: DateFilterState) => void;
  }

  let { filter, onChange }: Props = $props();

  const fields: { value: DateField; label: string }[] = [
    { value: 'mtime', label: 'Modificación' },
    { value: 'ctime', label: 'Creación' },
    { value: 'addedAt', label: 'Añadida a la biblioteca' },
  ];

  const ranges: { value: DateRangePreset; label: string }[] = [
    { value: 'all', label: 'Cualquier fecha' },
    { value: 'today', label: 'Hoy' },
    { value: '7d', label: 'Últimos 7 días' },
    { value: '30d', label: 'Últimos 30 días' },
    { value: 'year', label: 'Este año' },
    { value: 'custom', label: 'Rango personalizado…' },
  ];

  const active = $derived(isDateFilterActive(filter));

  function update(patch: Partial<DateFilterState>) {
    onChange?.({ ...filter, ...patch });
  }

  function clear() {
    onChange?.({ ...filter, range: 'all', from: '', to: '' });
  }
</script>

<div
  class="date-filter-bar"
  class:is-active={active}
  role="group"
  aria-label="Filtrar pistas por fecha"
>
  <label class="field">
    <span class="field-label">Fecha de</span>
    <select
      class="control"
      class:is-active={active}
      value={filter.field}
      onchange={(e) => update({ field: e.currentTarget.value as DateField })}
    >
      {#each fields as f (f.value)}
        <option value={f.value}>{f.label}</option>
      {/each}
    </select>
  </label>

  <label class="field">
    <span class="field-label">Rango</span>
    <select
      class="control"
      class:is-active={filter.range !== 'all'}
      value={filter.range}
      onchange={(e) => update({ range: e.currentTarget.value as DateRangePreset })}
    >
      {#each ranges as r (r.value)}
        <option value={r.value}>{r.label}</option>
      {/each}
    </select>
  </label>

  {#if filter.range === 'custom'}
    <label class="field">
      <span class="field-label">Desde</span>
      <input
        class="control"
        class:is-active={Boolean(filter.from)}
        type="date"
        value={filter.from}
        max={filter.to || undefined}
        onchange={(e) => update({ from: e.currentTarget.value })}
      />
    </label>
    <label class="field">
      <span class="field-label">Hasta</span>
      <input
        class="control"
        class:is-active={Boolean(filter.to)}
        type="date"
        value={filter.to}
        min={filter.from || undefined}
        onchange={(e) => update({ to: e.currentTarget.value })}
      />
    </label>
  {/if}

  {#if active}
    <button type="button" class="clear-btn" onclick={clear} aria-label="Quitar filtro de fecha">
      <Icon name="close" size={12} />
      <span>Quitar filtro</span>
    </button>
  {/if}
</div>

<style>
  .date-filter-bar {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-end;
    gap: var(--space-3);
    padding: var(--space-2) var(--space-5);
    border-bottom: 1px solid var(--divider);
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .field-label {
    font-size: var(--fs-xs);
    font-weight: var(--fw-bold);
    color: var(--text-muted);
    text-transform: uppercase;
    letter-spacing: 0.05em;
  }

  .control {
    height: 30px;
    padding: 0 var(--space-3);
    border: none;
    outline: none;
    border-radius: var(--radius-control);
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
    color: var(--text-primary);
    font-family: inherit;
    font-size: var(--fs-sm);
    color-scheme: inherit;
  }

  .control:focus-visible {
    box-shadow: var(--glow-active);
  }

  .clear-btn {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
    height: 30px;
    padding: 0 var(--space-3);
    border: none;
    border-radius: var(--radius-control);
    background-color: var(--brand-magenta-subtle);
    color: var(--brand-magenta-soft);
    font-family: inherit;
    font-size: var(--fs-xs);
    font-weight: var(--fw-bold);
    cursor: pointer;
  }

  .clear-btn:hover {
    color: var(--text-primary);
  }

  .clear-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-contrast='high']) .control {
    border: 1px solid var(--border-contrast);
  }

  /* Retro JP: barra de telemetría con cápsulas nítidas */
  :global([data-style='retro-jp']) .date-filter-bar {
    background-color: var(--surface-elevated);
    border-bottom: 1.5px solid var(--divider);
  }

  :global([data-style='retro-jp']) .field-label {
    font-family: var(--font-mono);
    font-size: 10px;
    letter-spacing: 0.08em;
    color: var(--text-secondary);
  }

  :global([data-style='retro-jp']) .control {
    border-radius: 999px;
    box-shadow: none;
    border: var(--control-border);
    border-color: var(--text-secondary);
    background-color: var(--surface);
    font-family: var(--font-mono);
    font-size: var(--fs-xs);
    transition: border-color var(--dur-fast) var(--ease-out);
  }

  :global([data-style='retro-jp']) .control:hover {
    border-color: var(--brand-magenta);
  }

  :global([data-style='retro-jp']) .control:focus-visible {
    box-shadow: var(--glow-active);
    border-color: var(--brand-magenta);
  }

  :global([data-style='retro-jp']) .clear-btn {
    border-radius: 999px;
    border: 1.5px solid var(--brand-magenta);
    background-color: var(--brand-magenta-subtle);
    color: var(--text-accent);
    font-family: var(--font-mono);
    text-transform: uppercase;
    letter-spacing: 0.05em;
    transition:
      background-color var(--dur-fast) var(--ease-out),
      color var(--dur-fast) var(--ease-out);
  }

  :global([data-style='retro-jp']) .clear-btn:hover {
    background-color: var(--brand-magenta);
    color: var(--surface);
  }

  :global([data-style='retro-jp']) .clear-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  /* B&W: barra rectangular afilada 0px con inversión binaria en filtros activos */
  :global([data-style='bw']) .date-filter-bar {
    background-color: var(--surface-elevated);
    border-bottom: 1px solid var(--divider);
  }

  :global([data-style='bw']) .field-label {
    font-family: var(--font-mono);
    font-size: 10px;
    font-weight: var(--fw-bold);
    letter-spacing: 0.08em;
    color: var(--text-secondary);
  }

  :global([data-style='bw']) .control {
    border-radius: var(--radius-sm);
    box-shadow: none;
    border: 1px solid var(--divider);
    background-color: var(--surface);
    color: var(--text-primary);
    font-family: var(--font-mono);
    font-size: var(--fs-xs);
    font-variant-numeric: tabular-nums;
  }

  :global([data-style='bw']) .control:hover {
    border-color: var(--border-contrast);
  }

  :global([data-style='bw']) .control.is-active {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border-color: var(--surface-contrast);
    font-weight: var(--fw-bold);
  }

  :global([data-style='bw']) .control option {
    background-color: var(--surface);
    color: var(--text-primary);
  }

  :global([data-style='bw']) .control:focus-visible {
    box-shadow: var(--glow-active);
    border-color: var(--border-contrast);
  }

  :global([data-style='bw']) .clear-btn {
    border-radius: var(--radius-sm);
    border: 1px solid var(--surface-contrast);
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    font-family: var(--font-mono);
    text-transform: uppercase;
    letter-spacing: 0.06em;
    transition: none;
  }

  :global([data-style='bw']) .clear-btn:hover {
    background-color: var(--surface);
    color: var(--text-primary);
    border-color: var(--border-contrast);
  }

  :global([data-style='bw']) .clear-btn:focus-visible {
    box-shadow: var(--glow-active);
  }
</style>
