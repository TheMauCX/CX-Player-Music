<script lang="ts">
  import type {
    Playlist,
    SmartPlaylistRules,
    SmartRule,
    SmartRuleField,
    SmartRuleOp,
  } from '../ipc/types';
  import Icon from './Icon.svelte';
  import NeuButton from './NeuButton.svelte';
  import NeuIconButton from './NeuIconButton.svelte';

  interface Props {
    open: boolean;
    editingPlaylist?: Playlist | null;
    onClose: () => void;
    onSave: (
      name: string,
      rules: SmartPlaylistRules,
      folderName: string | null,
    ) => Promise<void> | void;
  }

  let { open, editingPlaylist = null, onClose, onSave }: Props = $props();

  let name = $state('');
  let folderName = $state('');
  let matchAll = $state(true);
  let limitInput = $state<string>('');
  let rules = $state<SmartRule[]>([]);
  let isSaving = $state(false);
  let errorMsg = $state<string | null>(null);

  const AVAILABLE_FIELDS: { id: SmartRuleField; label: string }[] = [
    { id: 'title', label: 'Título' },
    { id: 'artist', label: 'Artista' },
    { id: 'album', label: 'Álbum' },
    { id: 'genre', label: 'Género' },
    { id: 'year', label: 'Año' },
    { id: 'playCount', label: 'Reproducciones' },
    { id: 'favorite', label: 'Favorito (true/false)' },
    { id: 'rootKind', label: 'Origen (local/drive)' },
    { id: 'customTags', label: 'Etiquetas personalizadas' },
  ];

  const AVAILABLE_OPS: { id: SmartRuleOp; label: string }[] = [
    { id: 'contains', label: 'Contiene' },
    { id: 'equals', label: 'Es igual a' },
    { id: 'gte', label: 'Mayor o igual (≥)' },
    { id: 'lte', label: 'Menor o igual (≤)' },
  ];

  $effect(() => {
    if (open) {
      errorMsg = null;
      isSaving = false;
      if (editingPlaylist) {
        name = editingPlaylist.name;
        folderName = editingPlaylist.folderName ?? '';
        if (editingPlaylist.rulesJson) {
          try {
            const parsed = JSON.parse(editingPlaylist.rulesJson) as SmartPlaylistRules;
            matchAll = parsed.matchAll ?? true;
            rules =
              Array.isArray(parsed.rules) && parsed.rules.length > 0
                ? parsed.rules.map((r) => ({ ...r }))
                : [{ field: 'artist', op: 'contains', value: '' }];
            limitInput = parsed.limit ? String(parsed.limit) : '';
          } catch {
            matchAll = true;
            rules = [{ field: 'artist', op: 'contains', value: '' }];
            limitInput = '';
          }
        } else {
          matchAll = true;
          rules = [{ field: 'artist', op: 'contains', value: '' }];
          limitInput = '';
        }
      } else {
        name = '';
        folderName = '';
        matchAll = true;
        limitInput = '';
        rules = [{ field: 'artist', op: 'contains', value: '' }];
      }
    }
  });

  function addRule() {
    rules = [...rules, { field: 'artist', op: 'contains', value: '' }];
  }

  function removeRule(index: number) {
    if (rules.length <= 1) return;
    rules = rules.filter((_, i) => i !== index);
  }

  async function handleSave() {
    const trimmedName = name.trim();
    if (!trimmedName) {
      errorMsg = 'Debes introducir un nombre para la Smart Playlist';
      return;
    }

    if (rules.length === 0) {
      errorMsg = 'Debes definir al menos una regla';
      return;
    }

    const validRules = rules.filter((r) => r.value.trim().length > 0);
    if (validRules.length === 0) {
      errorMsg = 'Introduce un valor para al menos una regla';
      return;
    }

    let parsedLimit: number | null = null;
    if (limitInput.trim()) {
      const num = parseInt(limitInput.trim(), 10);
      if (!isNaN(num) && num > 0) {
        parsedLimit = num;
      }
    }

    const payloadRules: SmartPlaylistRules = {
      matchAll,
      rules: validRules,
      limit: parsedLimit,
    };

    isSaving = true;
    errorMsg = null;

    try {
      await onSave(trimmedName, payloadRules, folderName.trim() || null);
      onClose();
    } catch (err) {
      errorMsg = (err as Error)?.message || 'Error guardando la Smart Playlist';
    } finally {
      isSaving = false;
    }
  }

  function handleOverlayKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.stopPropagation();
      onClose();
    }
  }
</script>

{#if open}
  <div
    class="modal-backdrop"
    role="presentation"
    onclick={onClose}
    onkeydown={handleOverlayKeydown}
  >
    <div
      class="modal-dialog"
      role="dialog"
      aria-modal="true"
      aria-label="Editor de Smart Playlist"
      onclick={(e) => e.stopPropagation()}
      onkeydown={handleOverlayKeydown}
      tabindex="-1"
    >
      <!-- Cabecera -->
      <header class="modal-header">
        <div class="header-title-row">
          <Icon name="sparkle" size={20} class="header-icon" />
          <h2 class="modal-title">
            {editingPlaylist ? 'Editar Smart Playlist' : 'Nueva Smart Playlist'}
          </h2>
        </div>
        <NeuIconButton size="sm" ariaLabel="Cerrar modal" onclick={onClose}>
          <Icon name="close" size={15} />
        </NeuIconButton>
      </header>

      <!-- Contenido del modal -->
      <div class="modal-body">
        <!-- Nombre y carpeta -->
        <div class="form-row-two">
          <div class="form-group flex-2">
            <label for="smart-playlist-name" class="field-label">Nombre de la lista *</label>
            <input
              id="smart-playlist-name"
              type="text"
              class="neu-input"
              placeholder="Ej. Favoritos MauCX, Rock 90s, Más escuchadas…"
              bind:value={name}
            />
          </div>

          <div class="form-group flex-1">
            <label for="smart-playlist-folder" class="field-label">Carpeta (opcional)</label>
            <input
              id="smart-playlist-folder"
              type="text"
              class="neu-input"
              placeholder="Ej. Mis mezclas"
              bind:value={folderName}
            />
          </div>
        </div>

        <!-- Coincidencia (matchAll) -->
        <div class="match-mode-selector">
          <span class="field-label">Criterio de coincidencia:</span>
          <div class="match-toggle-group">
            <button
              type="button"
              class="match-option-btn"
              class:is-active={matchAll}
              onclick={() => (matchAll = true)}
            >
              Cumplir todas las reglas (Y)
            </button>
            <button
              type="button"
              class="match-option-btn"
              class:is-active={!matchAll}
              onclick={() => (matchAll = false)}
            >
              Cumplir cualquier regla (O)
            </button>
          </div>
        </div>

        <!-- Constructor dinámico de reglas -->
        <div class="rules-section">
          <div class="rules-header">
            <span class="field-label">Reglas de filtrado dinámico:</span>
            <button type="button" class="add-rule-btn" onclick={addRule}>
              <Icon name="plus" size={13} />
              <span>Añadir regla</span>
            </button>
          </div>

          <div class="rules-list">
            {#each rules as rule, idx (idx)}
              <div class="rule-row">
                <!-- Campo -->
                <select
                  class="neu-select field-select"
                  bind:value={rule.field}
                  aria-label="Campo de la regla {idx + 1}"
                >
                  {#each AVAILABLE_FIELDS as f}
                    <option value={f.id}>{f.label}</option>
                  {/each}
                </select>

                <!-- Operador -->
                <select
                  class="neu-select op-select"
                  bind:value={rule.op}
                  aria-label="Operador de la regla {idx + 1}"
                >
                  {#each AVAILABLE_OPS as o}
                    <option value={o.id}>{o.label}</option>
                  {/each}
                </select>

                <!-- Valor -->
                <input
                  type="text"
                  class="neu-input value-input"
                  placeholder="Valor a comparar…"
                  bind:value={rule.value}
                  aria-label="Valor de la regla {idx + 1}"
                />

                <!-- Botón eliminar regla -->
                <button
                  type="button"
                  class="remove-rule-btn"
                  disabled={rules.length <= 1}
                  onclick={() => removeRule(idx)}
                  aria-label="Eliminar regla {idx + 1}"
                  title="Eliminar regla"
                >
                  <Icon name="trash" size={14} />
                </button>
              </div>
            {/each}
          </div>
        </div>

        <!-- Límite máximo opcional -->
        <div class="form-group limit-group">
          <label for="smart-playlist-limit" class="field-label">
            Límite de canciones (opcional):
          </label>
          <input
            id="smart-playlist-limit"
            type="number"
            min="1"
            max="10000"
            class="neu-input mono-input limit-input"
            placeholder="Sin límite (ej. 50)"
            bind:value={limitInput}
          />
          <span class="field-hint">Deja vacío para incluir todas las pistas coincidentes.</span>
        </div>

        {#if errorMsg}
          <div class="error-banner" role="alert">
            <Icon name="alert-triangle" size={15} />
            <span>{errorMsg}</span>
          </div>
        {/if}
      </div>

      <!-- Pie con acciones -->
      <footer class="modal-footer">
        <NeuButton variant="default" size="sm" onclick={onClose} disabled={isSaving}>
          Cancelar
        </NeuButton>
        <NeuButton
          variant="accent"
          size="sm"
          onclick={handleSave}
          disabled={isSaving || !name.trim()}
        >
          <Icon name="sparkle" size={14} />
          <span>{isSaving ? 'Guardando…' : 'Guardar Smart Playlist'}</span>
        </NeuButton>
      </footer>
    </div>
  </div>
{/if}

<style>
  .modal-backdrop {
    position: fixed;
    inset: 0;
    background-color: var(--surface-overlay);
    backdrop-filter: blur(4px);
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 1000;
    padding: var(--space-4);
    box-sizing: border-box;
  }

  .modal-dialog {
    width: 100%;
    max-width: 620px;
    background-color: var(--surface);
    border-radius: var(--radius-panel);
    box-shadow: var(--neu-raised);
    display: flex;
    flex-direction: column;
    overflow: hidden;
    box-sizing: border-box;
  }

  .modal-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: var(--space-4) var(--space-5);
    border-bottom: 1px solid var(--divider);
  }

  .header-title-row {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  :global(.header-icon) {
    color: var(--brand-magenta);
  }

  .modal-title {
    font-size: var(--fs-lg);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
    margin: 0;
  }

  .modal-body {
    padding: var(--space-5);
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
    max-height: calc(85vh - 140px);
    overflow-y: auto;
  }

  .form-row-two {
    display: flex;
    gap: var(--space-3);
  }

  .flex-2 {
    flex: 2;
  }

  .flex-1 {
    flex: 1;
  }

  .form-group {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }

  .field-label {
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
    color: var(--text-secondary);
  }

  .field-hint {
    font-size: var(--fs-xs);
    color: var(--text-muted);
  }

  .neu-input {
    height: 38px;
    padding: 0 var(--space-3);
    background-color: var(--surface);
    color: var(--text-primary);
    border: none;
    outline: none;
    border-radius: var(--radius-control);
    box-shadow: var(--neu-inset);
    font-family: var(--font-sans);
    font-size: var(--fs-sm);
    box-sizing: border-box;
  }

  .neu-input:focus-visible {
    box-shadow: var(--glow-active);
  }

  .mono-input {
    font-family: var(--font-mono);
    font-variant-numeric: tabular-nums;
  }

  .neu-select {
    height: 38px;
    padding: 0 var(--space-3);
    background-color: var(--surface);
    color: var(--text-primary);
    border: none;
    outline: none;
    border-radius: var(--radius-control);
    box-shadow: var(--neu-raised-sm);
    font-family: var(--font-sans);
    font-size: var(--fs-sm);
    box-sizing: border-box;
    cursor: pointer;
  }

  .neu-select:focus-visible {
    box-shadow: var(--glow-active);
  }

  /* Selector match mode */
  .match-mode-selector {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .match-toggle-group {
    display: flex;
    gap: var(--space-2);
  }

  .match-option-btn {
    flex: 1;
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-control);
    border: none;
    background-color: var(--surface);
    box-shadow: var(--neu-raised-sm);
    color: var(--text-secondary);
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
    cursor: pointer;
    transition:
      background-color var(--dur-fast) var(--ease-out),
      color var(--dur-fast) var(--ease-out);
  }

  .match-option-btn.is-active {
    box-shadow: var(--neu-inset);
    color: var(--brand-magenta);
    font-weight: var(--fw-bold);
  }

  /* Reglas dinámicas */
  .rules-section {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .rules-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  .add-rule-btn {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
    background: none;
    border: none;
    color: var(--brand-magenta);
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
    cursor: pointer;
    padding: var(--space-1) var(--space-2);
    border-radius: var(--radius-sm);
  }

  .add-rule-btn:hover {
    color: var(--brand-magenta-soft);
  }

  .rules-list {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .rule-row {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  .field-select {
    flex: 1.4;
  }

  .op-select {
    flex: 1.1;
  }

  .value-input {
    flex: 1.8;
  }

  .remove-rule-btn {
    width: 36px;
    height: 36px;
    border-radius: var(--radius-control);
    border: none;
    background-color: var(--surface);
    box-shadow: var(--neu-raised-sm);
    color: var(--text-muted);
    display: flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    flex-shrink: 0;
  }

  .remove-rule-btn:hover:not(:disabled) {
    color: var(--status-danger);
  }

  .remove-rule-btn:disabled {
    opacity: 0.35;
    cursor: not-allowed;
  }

  .limit-group {
    max-width: 220px;
  }

  .error-banner {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-control);
    background-color: var(--surface-row-hover);
    color: var(--status-danger);
    font-size: var(--fs-xs);
  }

  .modal-footer {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: var(--space-3);
    padding: var(--space-4) var(--space-5);
    border-top: 1px solid var(--divider);
  }

  /* Retro JP: constructor de reglas con estética de consola retro-espacial */
  :global([data-style='retro-jp']) .modal-dialog {
    background-color: var(--surface-elevated);
    border: var(--border-retro);
    box-shadow: 4px 4px 0 0 var(--shadow-hard);
    border-radius: var(--radius-panel);
  }

  :global([data-style='retro-jp']) .modal-header {
    background-color: var(--surface);
    border-bottom: 1.5px solid var(--divider);
  }

  :global([data-style='retro-jp']) .modal-title {
    font-family: var(--font-mono);
    font-size: var(--fs-md);
    text-transform: uppercase;
    letter-spacing: 0.06em;
  }

  :global([data-style='retro-jp']) .modal-footer {
    background-color: var(--surface);
    border-top: 1.5px solid var(--divider);
  }

  :global([data-style='retro-jp']) .field-label {
    font-family: var(--font-mono);
    font-size: 11px;
    text-transform: uppercase;
    letter-spacing: 0.06em;
  }

  :global([data-style='retro-jp']) .neu-input {
    box-shadow: none;
    border: var(--control-border);
    border-color: var(--text-secondary);
    background-color: var(--surface);
    border-radius: var(--radius-sm);
    transition: border-color var(--dur-fast) var(--ease-out);
  }

  :global([data-style='retro-jp']) .neu-input:focus-visible {
    box-shadow: var(--glow-active);
    border-color: var(--brand-magenta);
  }

  :global([data-style='retro-jp']) .neu-select {
    box-shadow: none;
    border: var(--control-border);
    border-color: var(--text-secondary);
    background-color: var(--surface);
    border-radius: 999px;
    font-family: var(--font-mono);
    font-size: var(--fs-xs);
  }

  :global([data-style='retro-jp']) .neu-select:focus-visible {
    box-shadow: var(--glow-active);
    border-color: var(--brand-magenta);
  }

  :global([data-style='retro-jp']) .match-option-btn {
    border-radius: 999px;
    box-shadow: none;
    border: var(--control-border);
    border-color: var(--text-secondary);
    background-color: var(--surface);
    font-family: var(--font-mono);
  }

  :global([data-style='retro-jp']) .match-option-btn.is-active {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border-color: var(--surface-contrast);
    box-shadow: none;
  }

  :global([data-style='retro-jp']) .match-option-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='retro-jp']) .add-rule-btn {
    border-radius: 999px;
    border: 1.5px solid var(--brand-magenta);
    background-color: var(--brand-magenta-subtle);
    color: var(--text-accent);
    font-family: var(--font-mono);
    text-transform: uppercase;
    letter-spacing: 0.04em;
    padding: 3px 10px;
    transition:
      background-color var(--dur-fast) var(--ease-out),
      color var(--dur-fast) var(--ease-out);
  }

  :global([data-style='retro-jp']) .add-rule-btn:hover {
    background-color: var(--brand-magenta);
    color: var(--surface);
  }

  :global([data-style='retro-jp']) .add-rule-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='retro-jp']) .remove-rule-btn {
    border-radius: 999px;
    box-shadow: none;
    border: var(--control-border);
    background-color: var(--surface);
  }

  :global([data-style='retro-jp']) .remove-rule-btn:hover:not(:disabled) {
    border-color: var(--status-danger);
    color: var(--status-danger);
  }

  :global([data-style='retro-jp']) .remove-rule-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='retro-jp']) .error-banner {
    background-color: var(--surface);
    border: 1.5px solid var(--status-danger);
    border-radius: var(--radius-sm);
  }

  /* B&W: constructor editorial 0px con borde 1px e inversión binaria en chips/botones */
  :global([data-style='bw']) .modal-backdrop {
    backdrop-filter: none;
  }

  :global([data-style='bw']) .modal-dialog {
    background-color: var(--surface-elevated);
    border: 1px solid var(--border-contrast);
    box-shadow: none;
    border-radius: var(--radius-panel);
  }

  :global([data-style='bw']) .modal-header {
    background-color: var(--surface);
    border-bottom: 1px solid var(--divider);
  }

  :global([data-style='bw']) .modal-title {
    font-family: var(--font-mono);
    font-size: var(--fs-md);
    font-weight: var(--fw-bold);
    text-transform: uppercase;
    letter-spacing: 0.06em;
  }

  :global([data-style='bw']) .modal-footer {
    background-color: var(--surface);
    border-top: 1px solid var(--divider);
  }

  :global([data-style='bw']) .field-label {
    font-family: var(--font-mono);
    font-size: 11px;
    text-transform: uppercase;
    letter-spacing: 0.06em;
  }

  :global([data-style='bw']) .neu-input {
    box-shadow: none;
    border: 1px solid var(--divider);
    background-color: var(--surface);
    border-radius: var(--radius-sm);
  }

  :global([data-style='bw']) .neu-input:focus-visible {
    box-shadow: var(--glow-active);
    border-color: var(--border-contrast);
  }

  :global([data-style='bw']) .neu-select {
    box-shadow: none;
    border: 1px solid var(--divider);
    background-color: var(--surface);
    border-radius: var(--radius-control);
    font-family: var(--font-mono);
    font-size: var(--fs-xs);
  }

  :global([data-style='bw']) .neu-select:focus-visible {
    box-shadow: var(--glow-active);
    border-color: var(--border-contrast);
  }

  :global([data-style='bw']) .match-option-btn {
    border-radius: var(--radius-control);
    box-shadow: none;
    border: 1px solid var(--divider);
    background-color: var(--surface);
    font-family: var(--font-mono);
    text-transform: uppercase;
    letter-spacing: 0.04em;
    transition: none;
  }

  :global([data-style='bw']) .match-option-btn:hover {
    background-color: var(--surface-row-hover);
    color: var(--text-primary);
    border-color: var(--border-contrast);
  }

  :global([data-style='bw']) .match-option-btn.is-active {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border-color: var(--surface-contrast);
    box-shadow: none;
  }

  :global([data-style='bw']) .match-option-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='bw']) .add-rule-btn {
    border-radius: var(--radius-control);
    border: 1px solid var(--border-contrast);
    background-color: var(--surface);
    color: var(--text-primary);
    font-family: var(--font-mono);
    text-transform: uppercase;
    letter-spacing: 0.06em;
    padding: 3px 10px;
    transition: none;
  }

  :global([data-style='bw']) .add-rule-btn:hover {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border-color: var(--surface-contrast);
  }

  :global([data-style='bw']) .add-rule-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='bw']) .remove-rule-btn {
    border-radius: var(--radius-control);
    box-shadow: none;
    border: 1px solid var(--divider);
    background-color: var(--surface);
    color: var(--text-secondary);
  }

  :global([data-style='bw']) .remove-rule-btn:hover:not(:disabled) {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border-color: var(--surface-contrast);
  }

  :global([data-style='bw']) .remove-rule-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='bw']) .error-banner {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border: 1px solid var(--surface-contrast);
    border-radius: var(--radius-sm);
    font-family: var(--font-mono);
  }
</style>
