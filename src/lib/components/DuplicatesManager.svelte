<script module lang="ts">
  import type { DuplicateGroup, DuplicateReason, TrackRow } from '../ipc/types';

  export const DUPLICATE_REASON_LABELS: Record<DuplicateReason, string> = {
    metadata: 'Mismo título y artista (duración ±2 s)',
    fileSize: 'Mismo tamaño de archivo y duración',
  };

  export function duplicateGroupKey(group: DuplicateGroup): string {
    return `${group.reason}:${group.trackIds.join('-')}`;
  }

  /** Pista a conservar por defecto: la primera que no esté perdida (o la primera del grupo). */
  export function defaultKeepId(group: DuplicateGroup, tracks: Record<number, TrackRow>): number {
    return group.trackIds.find((id) => tracks[id] && !tracks[id].missing) ?? group.trackIds[0];
  }

  /** Ids que se quitarían de la biblioteca al conservar `keepId` (todo el grupo salvo esa pista). */
  export function idsToRemove(group: DuplicateGroup, keepId: number): number[] {
    return group.trackIds.filter((id) => id !== keepId);
  }
</script>

<script lang="ts">
  import { untrack } from 'svelte';
  import { tracksQuery, trackGet } from '../ipc';
  import { formatDuration } from '../mock/data';
  import { libraryStore } from '../stores';
  import Icon from './Icon.svelte';
  import NeuButton from './NeuButton.svelte';
  import NeuIconButton from './NeuIconButton.svelte';

  interface Props {
    open: boolean;
    onClose: () => void;
    /** Se invoca tras quitar pistas de la biblioteca (para refrescar listas y contadores). */
    onChanged?: () => void;
  }

  type PendingAction =
    { kind: 'group'; key: string; ids: number[] } | { kind: 'purge'; ids: number[] };

  let { open, onClose, onChanged }: Props = $props();

  let isLoading = $state(false);
  let loadError = $state<string | null>(null);
  let trackMap = $state<Record<number, TrackRow>>({});
  let missingTracks = $state<TrackRow[]>([]);
  let keepChoice = $state<Record<string, number>>({});
  let pending = $state<PendingAction | null>(null);
  let isWorking = $state(false);
  let notice = $state<string | null>(null);

  const groups = $derived(libraryStore.duplicates);

  function keepFor(group: DuplicateGroup): number {
    return keepChoice[duplicateGroupKey(group)] ?? defaultKeepId(group, trackMap);
  }

  function titleOf(id: number): string {
    return trackMap[id]?.title ?? `Pista ${id}`;
  }

  async function reload() {
    isLoading = true;
    loadError = null;
    notice = null;
    pending = null;
    try {
      const [found, missingRes] = await Promise.all([
        libraryStore.findDuplicates(),
        tracksQuery({ missingOnly: true, offset: 0, limit: 10000 }),
      ]);
      // Se filtra de nuevo por `missing` para no depender de que el backend aplique el filtro.
      missingTracks = missingRes.items.filter((t) => t.missing);
      const ids = Array.from(new Set(found.flatMap((g) => g.trackIds)));
      const results = await Promise.allSettled(ids.map((id) => trackGet(id)));
      const next: Record<number, TrackRow> = {};
      results.forEach((r, i) => {
        if (r.status === 'fulfilled') next[ids[i]] = r.value;
      });
      trackMap = next;
      keepChoice = {};
    } catch (err) {
      loadError = (err as Error)?.message || 'No se pudieron buscar duplicados.';
    } finally {
      isLoading = false;
    }
  }

  $effect(() => {
    if (open) {
      untrack(() => {
        void reload();
      });
    }
  });

  /**
   * Quita pistas de la biblioteca sin tocar nunca archivos del disco.
   * Usa `library_remove_tracks`, que también quita pistas presentes en disco.
   */
  async function removeFromLibrary(ids: number[]): Promise<number> {
    return libraryStore.removeTracks(ids);
  }

  async function confirmPending() {
    if (!pending) return;
    const action = pending;
    isWorking = true;
    notice = null;
    try {
      let removed: number;
      if (action.kind === 'purge') {
        removed = await libraryStore.purgeMissing(null);
      } else {
        removed = await removeFromLibrary(action.ids);
      }
      const skipped = action.kind === 'group' ? action.ids.length - removed : 0;
      const message =
        action.kind === 'purge'
          ? `Se quitaron ${removed} pistas perdidas de la biblioteca.`
          : skipped > 0
            ? `Se quitaron ${removed} de ${action.ids.length} pistas; ${skipped} ya no estaban en la biblioteca.`
            : `Se quitaron ${removed} pistas de la biblioteca.`;
      pending = null;
      if (removed > 0) onChanged?.();
      await reload();
      // `reload` limpia el aviso; se restaura para que el usuario vea el resultado.
      notice = message;
    } catch (err) {
      notice = (err as Error)?.message || 'No se pudo completar la operación.';
      pending = null;
    } finally {
      isWorking = false;
    }
  }

  function handleKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.stopPropagation();
      if (pending) pending = null;
      else onClose();
    }
  }
</script>

{#if open}
  <div class="modal-backdrop" role="presentation" onclick={onClose} onkeydown={handleKeydown}>
    <div
      class="modal-dialog"
      role="dialog"
      aria-modal="true"
      aria-label="Gestor de duplicados y archivos perdidos"
      tabindex="-1"
      onclick={(e) => e.stopPropagation()}
      onkeydown={handleKeydown}
    >
      <header class="modal-header">
        <div class="header-title-row">
          <Icon name="refresh" size={18} class="header-icon" />
          <h2 class="modal-title">Duplicados y archivos perdidos</h2>
        </div>
        <NeuIconButton size="sm" ariaLabel="Cerrar el gestor" onclick={onClose}>
          <Icon name="close" size={15} />
        </NeuIconButton>
      </header>

      <div class="modal-body">
        <p class="safety-note">
          Quitar pistas solo las elimina de la biblioteca de CX Player. Los archivos del disco nunca
          se borran.
        </p>

        {#if notice}
          <div class="notice-banner" role="status">{notice}</div>
        {/if}

        {#if loadError}
          <div class="error-banner" role="alert">
            <Icon name="alert-triangle" size={15} />
            <span>{loadError}</span>
          </div>
        {:else if isLoading}
          <p class="muted-text" role="status">Buscando duplicados…</p>
        {:else}
          <!-- Sección: duplicados -->
          <section class="manager-section" aria-labelledby="dup-section-title">
            <h3 class="section-heading" id="dup-section-title">
              Duplicados <span class="section-count mono-num">{groups.length}</span>
            </h3>

            {#if groups.length === 0}
              <p class="muted-text">No se encontraron pistas duplicadas.</p>
            {:else}
              <div class="group-list">
                {#each groups as group (duplicateGroupKey(group))}
                  {@const key = duplicateGroupKey(group)}
                  {@const keepId = keepFor(group)}
                  {@const removable = idsToRemove(group, keepId)}
                  <div class="group-card" role="radiogroup" aria-label="Grupo de duplicados">
                    <div class="group-head">
                      <span class="reason-chip">{DUPLICATE_REASON_LABELS[group.reason]}</span>
                      <span class="group-count mono-num">{group.trackIds.length} pistas</span>
                    </div>

                    {#each group.trackIds as id (id)}
                      {@const track = trackMap[id]}
                      <label class="dup-row" class:is-kept={keepId === id}>
                        <input
                          type="radio"
                          class="neu-radio"
                          name="keep-{key}"
                          checked={keepId === id}
                          onchange={() => (keepChoice = { ...keepChoice, [key]: id })}
                        />
                        <span class="dup-info">
                          <span class="dup-title">
                            {titleOf(id)}
                            {#if track?.missing}<span class="missing-badge">Perdida</span>{/if}
                          </span>
                          <span class="dup-sub">
                            {track?.artist ?? '—'} · {track?.album ?? '—'} · {formatDuration(
                              track?.durationMs,
                            )}
                          </span>
                          {#if track?.path}
                            <span class="dup-path" title={track.path}>{track.path}</span>
                          {/if}
                        </span>
                        <span class="keep-label">{keepId === id ? 'Conservar' : 'Quitar'}</span>
                      </label>
                    {/each}

                    <div class="group-actions">
                      <NeuButton
                        variant="default"
                        size="sm"
                        disabled={isWorking || removable.length === 0}
                        onclick={() => (pending = { kind: 'group', key, ids: removable })}
                        ariaLabel="Quitar de la biblioteca el resto del grupo"
                      >
                        <Icon name="trash" size={13} />
                        <span>Quitar el resto de la biblioteca ({removable.length})</span>
                      </NeuButton>
                    </div>
                  </div>
                {/each}
              </div>
            {/if}
          </section>

          <!-- Sección: archivos perdidos -->
          <section class="manager-section" aria-labelledby="missing-section-title">
            <h3 class="section-heading" id="missing-section-title">
              Archivos perdidos <span class="section-count mono-num">{missingTracks.length}</span>
            </h3>

            {#if missingTracks.length === 0}
              <p class="muted-text">No hay pistas perdidas.</p>
            {:else}
              <ul class="missing-list">
                {#each missingTracks.slice(0, 100) as t (t.id)}
                  <li class="missing-row">
                    <span class="dup-title">{t.title ?? `Pista ${t.id}`}</span>
                    <span class="dup-path" title={t.path}>{t.path}</span>
                  </li>
                {/each}
              </ul>
              {#if missingTracks.length > 100}
                <p class="muted-text">
                  … y {missingTracks.length - 100} más (se incluyen al purgar).
                </p>
              {/if}
              <div class="group-actions">
                <NeuButton
                  variant="default"
                  size="sm"
                  disabled={isWorking}
                  onclick={() => (pending = { kind: 'purge', ids: missingTracks.map((t) => t.id) })}
                  ariaLabel="Purgar todas las pistas perdidas"
                >
                  <Icon name="trash" size={13} />
                  <span>Purgar pistas perdidas ({missingTracks.length})</span>
                </NeuButton>
              </div>
            {/if}
          </section>
        {/if}
      </div>

      {#if pending}
        <div class="confirm-bar" role="alertdialog" aria-label="Confirmar la operación">
          <p class="confirm-text">
            {#if pending.kind === 'purge'}
              ¿Quitar {pending.ids.length} pistas perdidas de la biblioteca? No se borra ningún archivo.
            {:else}
              ¿Quitar {pending.ids.length}
              {pending.ids.length === 1 ? 'pista' : 'pistas'} de la biblioteca y conservar la seleccionada?
              No se borra ningún archivo.
            {/if}
          </p>
          <div class="confirm-actions">
            <NeuButton variant="default" size="sm" onclick={() => (pending = null)}>
              Cancelar
            </NeuButton>
            <NeuButton variant="accent" size="sm" onclick={confirmPending} disabled={isWorking}>
              <span>{isWorking ? 'Quitando…' : 'Confirmar'}</span>
            </NeuButton>
          </div>
        </div>
      {/if}

      <footer class="modal-footer">
        <NeuButton variant="default" size="sm" onclick={onClose}>Cerrar</NeuButton>
      </footer>
    </div>
  </div>
{/if}

<style>
  .modal-backdrop {
    position: fixed;
    inset: 0;
    background-color: var(--surface-overlay);
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: var(--z-modal);
    padding: var(--space-4);
    box-sizing: border-box;
  }

  .modal-dialog {
    width: 100%;
    max-width: 760px;
    max-height: 90vh;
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
    color: var(--text-accent);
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
    overflow-y: auto;
    min-height: 0;
  }

  .safety-note,
  .muted-text {
    margin: 0;
    font-size: var(--fs-sm);
    color: var(--text-secondary);
  }

  .notice-banner,
  .error-banner {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-control);
    background-color: var(--surface-row-hover);
    font-size: var(--fs-xs);
    color: var(--text-primary);
  }

  .error-banner {
    color: var(--status-danger);
  }

  .manager-section {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .section-heading {
    margin: 0;
    display: flex;
    align-items: center;
    gap: var(--space-2);
    font-size: var(--fs-md);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
  }

  .section-count {
    font-size: var(--fs-xs);
    color: var(--text-secondary);
  }

  .group-list {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
  }

  .group-card {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    padding: var(--space-3);
    border-radius: var(--radius-control);
    background-color: var(--surface);
    box-shadow: var(--neu-raised-sm);
  }

  .group-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    margin-bottom: var(--space-1);
  }

  .reason-chip {
    padding: 2px 10px;
    border-radius: var(--radius-control);
    background-color: var(--brand-magenta-subtle);
    color: var(--text-accent);
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
  }

  .group-count {
    font-size: var(--fs-xs);
    color: var(--text-secondary);
  }

  /* Filas planas (--neu-flat) */
  .dup-row {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-2) var(--space-2);
    border-top: 1px solid var(--divider);
    box-shadow: var(--neu-flat);
    cursor: pointer;
  }

  .dup-row:hover {
    background-color: var(--surface-row-hover);
  }

  .dup-row.is-kept {
    background-color: var(--surface-row-active);
  }

  .neu-radio {
    accent-color: var(--brand-magenta);
    width: 16px;
    height: 16px;
    flex-shrink: 0;
  }

  .dup-info {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .dup-title {
    font-size: var(--fs-sm);
    font-weight: var(--fw-medium);
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .dup-sub {
    font-size: var(--fs-xs);
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .dup-path {
    font-family: var(--font-mono);
    font-size: 11px;
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .keep-label {
    flex-shrink: 0;
    font-size: var(--fs-xs);
    font-weight: var(--fw-bold);
    color: var(--text-secondary);
  }

  .is-kept .keep-label {
    color: var(--text-accent);
  }

  .missing-badge {
    margin-left: var(--space-2);
    padding: 1px 6px;
    border-radius: var(--radius-sm);
    background-color: var(--divider);
    color: var(--status-warning);
    font-size: 10px;
    font-weight: var(--fw-bold);
  }

  .missing-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    max-height: 220px;
    overflow-y: auto;
  }

  .missing-row {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: var(--space-2);
    border-bottom: 1px solid var(--divider);
    box-shadow: var(--neu-flat);
  }

  .group-actions {
    display: flex;
    justify-content: flex-end;
    padding-top: var(--space-2);
  }

  .confirm-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
    flex-wrap: wrap;
    padding: var(--space-3) var(--space-5);
    border-top: 1px solid var(--divider);
    background-color: var(--surface-row-hover);
  }

  .confirm-text {
    margin: 0;
    flex: 1;
    min-width: 220px;
    font-size: var(--fs-sm);
    color: var(--text-primary);
  }

  .confirm-actions {
    display: flex;
    gap: var(--space-2);
  }

  .modal-footer {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    padding: var(--space-3) var(--space-5);
    border-top: 1px solid var(--divider);
  }

  .mono-num {
    font-family: var(--font-mono);
    font-variant-numeric: tabular-nums;
  }

  :global([data-contrast='high']) .modal-dialog {
    border: 1px solid var(--border-contrast);
  }

  :global([data-style='retro-jp']) .modal-dialog {
    background-color: var(--surface-elevated);
    border: var(--border-retro);
    box-shadow: 4px 4px 0 0 var(--shadow-hard);
  }

  :global([data-style='retro-jp']) .group-card {
    box-shadow: none;
    border: var(--border-retro);
  }

  :global([data-style='retro-jp']) .modal-title,
  :global([data-style='retro-jp']) .section-heading,
  :global([data-style='retro-jp']) .reason-chip {
    font-family: var(--font-mono);
    letter-spacing: 0.04em;
  }

  :global([data-style='bw']) .modal-dialog {
    background-color: var(--surface-elevated);
    border: 1px solid var(--border-contrast);
    box-shadow: none;
  }

  :global([data-style='bw']) .group-card {
    box-shadow: none;
    border: 1px solid var(--divider);
  }

  :global([data-style='bw']) .modal-title,
  :global([data-style='bw']) .section-heading,
  :global([data-style='bw']) .reason-chip {
    font-family: var(--font-mono);
    text-transform: uppercase;
    letter-spacing: 0.06em;
  }

  :global([data-style='bw']) .reason-chip {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border-radius: var(--radius-sm);
  }

  :global([data-style='bw']) .missing-badge {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
  }
</style>
