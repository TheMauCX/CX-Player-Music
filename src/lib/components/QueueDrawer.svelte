<script lang="ts">
  import type { TrackDetail, TrackRow } from '../ipc/types';
  import { trackGet } from '../ipc';
  import { exploreStore, playerStore, queueStore } from '../stores';
  import { formatDuration } from '../mock/data';
  import VirtualList from './VirtualList.svelte';
  import NeuIconButton from './NeuIconButton.svelte';
  import Icon from './Icon.svelte';
  import StarIndicator from './StarIndicator.svelte';

  interface Props {
    open: boolean;
    tracks?: TrackRow[];
    onClose: () => void;
  }

  let { open, tracks = [], onClose }: Props = $props();

  let fetchedDetailsMap = $state<Map<number, TrackDetail>>(new Map());
  let visibleRange = $state<{ start: number; end: number }>({ start: 0, end: 40 });
  const inFlightIds = new Set<number>();

  // Índice rápido de pistas visibles solo mientras el drawer está abierto
  const libraryTracksMap = $derived.by(() => {
    const map = new Map<number, TrackRow>();
    if (!open) return map;
    for (const t of tracks) {
      map.set(t.id, t);
    }
    return map;
  });

  function resolveTrack(trackId: number): TrackRow | TrackDetail | undefined {
    if (playerStore.currentTrack?.id === trackId) {
      return playerStore.currentTrack;
    }
    return libraryTracksMap.get(trackId) ?? fetchedDetailsMap.get(trackId);
  }

  // Cargar vía trackGet únicamente las pistas visibles de la cola que falten y solo si está abierto
  $effect(() => {
    if (!open) return;

    const slice = queueStore.trackIds.slice(visibleRange.start, visibleRange.end);
    const missingIds: number[] = [];
    const seen = new Set<number>();

    for (const id of slice) {
      if (seen.has(id) || inFlightIds.has(id)) continue;
      seen.add(id);
      if (resolveTrack(id)) continue;
      missingIds.push(id);
      inFlightIds.add(id);
    }

    if (missingIds.length === 0) return;

    let cancelled = false;
    void Promise.allSettled(missingIds.map((id) => trackGet(id))).then((results) => {
      for (const id of missingIds) {
        inFlightIds.delete(id);
      }
      if (cancelled) return;
      let nextMap: Map<number, TrackDetail> | null = null;
      results.forEach((res, idx) => {
        if (res.status === 'fulfilled') {
          if (!nextMap) nextMap = new Map(fetchedDetailsMap);
          nextMap.set(missingIds[idx], res.value);
        }
      });
      if (nextMap) {
        fetchedDetailsMap = nextMap;
      }
    });

    return () => {
      cancelled = true;
    };
  });

  const isOnlineActive = $derived(
    playerStore.currentTrack?.id === -1 && exploreStore.onlineQueue.length > 0,
  );
  let forcedQueueTab = $state<'auto' | 'online' | 'local'>('auto');
  const activeQueueTab = $derived<'online' | 'local'>(
    forcedQueueTab === 'online' && exploreStore.onlineQueue.length > 0
      ? 'online'
      : forcedQueueTab === 'local'
        ? 'local'
        : isOnlineActive
          ? 'online'
          : 'local',
  );

  $effect(() => {
    if (!open) {
      forcedQueueTab = 'auto';
    }
  });

  function handlePlayIndex(index: number) {
    void playerStore.playTracks(queueStore.trackIds, index);
  }

  function handlePlayOnlineIndex(index: number) {
    void playerStore.playOnlineAtIndex(index);
  }

  function handleMoveUp(e: MouseEvent, index: number) {
    e.stopPropagation();
    if (index > 0) {
      void queueStore.move(index, index - 1);
    }
  }

  function handleMoveDown(e: MouseEvent, index: number) {
    e.stopPropagation();
    if (index < queueStore.trackIds.length - 1) {
      void queueStore.move(index, index + 1);
    }
  }

  function handleRemove(e: MouseEvent, index: number) {
    e.stopPropagation();
    void queueStore.remove(index);
  }

  // WP50: repetir la pista actual N veces más (2×, 3×, 5× o personalizado)
  const REPEAT_N_PRESETS = [2, 3, 5] as const;
  let repeatNOpen = $state(false);
  let repeatNCustom = $state('');
  let repeatNError = $state<string | null>(null);
  const canRepeatN = $derived(queueStore.currentIndex !== null);

  /** Convierte el texto del campo personalizado en 1..99, o `null` si no es válido. */
  function parseRepeatN(raw: string): number | null {
    const value = Number(raw.trim());
    return Number.isInteger(value) && value >= 1 && value <= 99 ? value : null;
  }

  async function applyRepeatN(count: number | null) {
    repeatNError = null;
    try {
      await queueStore.setRepeatN(count);
      repeatNOpen = false;
    } catch (err) {
      repeatNError = (err as Error)?.message || 'No se pudo cambiar la repetición.';
    }
  }

  function handleCustomRepeatN(e: SubmitEvent) {
    e.preventDefault();
    const count = parseRepeatN(repeatNCustom);
    if (count === null) {
      repeatNError = 'Introduce un número entero entre 1 y 99.';
      return;
    }
    void applyRepeatN(count);
  }

  function handleKeyDown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.stopPropagation();
      if (repeatNOpen) {
        repeatNOpen = false;
        return;
      }
      onClose();
    }
  }
</script>

{#if open}
  <div class="queue-drawer-overlay" role="presentation" onclick={onClose} onkeydown={handleKeyDown}>
    <div
      class="queue-drawer-panel"
      role="dialog"
      aria-modal="true"
      aria-label="Cola de reproducción"
      tabindex="-1"
      onclick={(e) => e.stopPropagation()}
      onkeydown={handleKeyDown}
    >
      <!-- Cabecera del drawer -->
      <header class="queue-drawer-header">
        <div class="header-title-slot">
          <Icon name={activeQueueTab === 'online' ? 'cloud' : 'queue'} size={18} />
          <h2 class="drawer-title">
            {activeQueueTab === 'online' ? 'Cola online' : 'Cola de reproducción'}
          </h2>
          <span class="queue-count mono-tabular">
            ({activeQueueTab === 'online'
              ? exploreStore.onlineQueue.length
              : queueStore.totalTracks})
          </span>
        </div>

        <div class="header-actions">
          {#if activeQueueTab === 'local'}
            <!-- Toggle Repeat -->
            <NeuIconButton
              size="sm"
              ariaLabel="Modo de repetición: {queueStore.repeat}"
              active={queueStore.repeat !== 'off'}
              onclick={() => queueStore.toggleRepeat()}
            >
              {#if queueStore.repeat === 'one'}
                <Icon name="repeat-one" size={15} />
              {:else}
                <Icon name="repeat" size={15} />
              {/if}
            </NeuIconButton>

            <!-- Repetir la pista actual N veces (WP50) -->
            <div class="repeat-n-wrap">
              <button
                type="button"
                class="repeat-n-btn"
                class:is-active={queueStore.repeatN !== null}
                disabled={!canRepeatN}
                aria-expanded={repeatNOpen}
                aria-label={queueStore.repeatN !== null
                  ? `Repitiendo la pista ${queueStore.repeatN} veces más`
                  : 'Repetir la pista actual varias veces'}
                title="Repetir la pista actual N veces"
                onclick={() => {
                  repeatNOpen = !repeatNOpen;
                  repeatNError = null;
                }}
              >
                <Icon name="repeat-one" size={14} />
                <span class="repeat-n-label mono-tabular">
                  {queueStore.repeatN !== null ? `${queueStore.repeatN}×` : 'N×'}
                </span>
              </button>

              {#if repeatNOpen && canRepeatN}
                <div class="repeat-n-popover" role="dialog" aria-label="Repetir la pista actual">
                  <span class="repeat-n-title">Repetir esta pista N veces más</span>
                  <div class="repeat-n-chips">
                    {#each REPEAT_N_PRESETS as n (n)}
                      <button
                        type="button"
                        class="repeat-n-chip mono-tabular"
                        class:is-active={queueStore.repeatN === n}
                        onclick={() => applyRepeatN(n)}
                      >
                        {n}×
                      </button>
                    {/each}
                  </div>
                  <form class="repeat-n-custom" onsubmit={handleCustomRepeatN}>
                    <input
                      class="repeat-n-input mono-tabular"
                      type="number"
                      min="1"
                      max="99"
                      step="1"
                      inputmode="numeric"
                      placeholder="Otro (1–99)"
                      aria-label="Número de repeticiones personalizado"
                      bind:value={repeatNCustom}
                    />
                    <button type="submit" class="repeat-n-chip">Aplicar</button>
                  </form>
                  {#if repeatNError}
                    <p class="repeat-n-error" role="alert">{repeatNError}</p>
                  {/if}
                  {#if queueStore.repeatN !== null}
                    <button
                      type="button"
                      class="repeat-n-chip clear"
                      onclick={() => applyRepeatN(null)}
                    >
                      Quitar repetición ({queueStore.repeatN}× restantes)
                    </button>
                  {/if}
                </div>
              {/if}
            </div>

            <!-- Toggle Shuffle -->
            <NeuIconButton
              size="sm"
              ariaLabel="Reproducción aleatoria"
              active={queueStore.shuffle}
              onclick={() => queueStore.toggleShuffle()}
            >
              <Icon name="shuffle" size={15} />
            </NeuIconButton>
          {/if}

          <!-- Botón Cerrar -->
          <NeuIconButton size="sm" ariaLabel="Cerrar cola" onclick={onClose}>
            <Icon name="close" size={15} />
          </NeuIconButton>
        </div>
      </header>

      {#if exploreStore.onlineQueue.length > 0 && queueStore.totalTracks > 0}
        <div class="queue-source-tabs" role="tablist" aria-label="Origen de la cola">
          <button
            type="button"
            role="tab"
            aria-selected={activeQueueTab === 'online'}
            class="queue-source-tab"
            class:is-active={activeQueueTab === 'online'}
            onclick={() => (forcedQueueTab = 'online')}
          >
            Online ({exploreStore.onlineQueue.length})
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={activeQueueTab === 'local'}
            class="queue-source-tab"
            class:is-active={activeQueueTab === 'local'}
            onclick={() => (forcedQueueTab = 'local')}
          >
            Local ({queueStore.totalTracks})
          </button>
        </div>
      {/if}

      <!-- Lista virtualizada de pistas de la cola (Online o Local) -->
      <div class="queue-tracks-list" role="list">
        {#if activeQueueTab === 'online'}
          {#if exploreStore.onlineQueue.length === 0}
            <div class="queue-empty-state">
              <div class="empty-icon-wrap">
                <Icon name="cloud" size={32} />
              </div>
              <p class="empty-title">Sin cola online</p>
              <p class="empty-subtitle">Reproduce una canción en Explorar Online para crearla.</p>
            </div>
          {:else}
            <div class="online-queue-scroll">
              {#each exploreStore.onlineQueue as oTrack, index (oTrack.videoId + ':' + index)}
                {@const isCurrent =
                  playerStore.currentTrack?.id === -1 && index === exploreStore.onlineQueueIndex}
                <div class="queue-row" class:is-active={isCurrent}>
                  <button
                    type="button"
                    class="queue-row-main"
                    onclick={() => handlePlayOnlineIndex(index)}
                    aria-label="Reproducir {oTrack.title}"
                  >
                    <div class="queue-row-index">
                      {#if isCurrent}
                        {#if playerStore.isPlaying}
                          <span class="active-pulse">
                            <Icon name="volume" size={14} />
                          </span>
                        {:else}
                          <Icon name="play" size={12} />
                        {/if}
                      {:else}
                        <span class="index-num mono-tabular">{index + 1}</span>
                      {/if}
                    </div>

                    <div class="queue-row-meta">
                      <span class="row-title" title={oTrack.title}>{oTrack.title}</span>
                      <span class="row-artist" title={oTrack.artist}>{oTrack.artist}</span>
                    </div>

                    <span class="queue-row-duration mono-tabular">
                      {oTrack.durationMs ? formatDuration(oTrack.durationMs) : '—'}
                    </span>
                  </button>

                  <div class="queue-row-actions">
                    <button
                      type="button"
                      class="action-btn"
                      disabled={index === 0}
                      title="Mover arriba"
                      aria-label="Mover arriba"
                      onclick={(e) => {
                        e.stopPropagation();
                        exploreStore.moveOnlineQueueItem(index, index - 1);
                      }}
                    >
                      <Icon name="arrow-up" size={13} />
                    </button>
                    <button
                      type="button"
                      class="action-btn"
                      disabled={index === exploreStore.onlineQueue.length - 1}
                      title="Mover abajo"
                      aria-label="Mover abajo"
                      onclick={(e) => {
                        e.stopPropagation();
                        exploreStore.moveOnlineQueueItem(index, index + 1);
                      }}
                    >
                      <Icon name="arrow-down" size={13} />
                    </button>
                    <button
                      type="button"
                      class="action-btn remove-btn"
                      title="Quitar de la cola"
                      aria-label="Quitar de la cola"
                      onclick={(e) => {
                        e.stopPropagation();
                        exploreStore.removeFromOnlineQueue(index);
                      }}
                    >
                      <Icon name="close" size={13} />
                    </button>
                  </div>
                </div>
              {/each}
            </div>
          {/if}
        {:else if queueStore.isEmpty}
          <div class="queue-empty-state">
            <div class="empty-icon-wrap">
              <Icon name="queue" size={32} />
            </div>
            <p class="empty-title">La cola está vacía</p>
            <p class="empty-subtitle">Reproduce una canción o álbum para comenzar.</p>
          </div>
        {:else}
          <VirtualList
            items={queueStore.trackIds}
            itemHeight={52}
            overscan={8}
            ariaLabel="Lista de pistas en cola"
            onrangechange={(start, end) => {
              if (visibleRange.start !== start || visibleRange.end !== end) {
                visibleRange = { start, end };
              }
            }}
          >
            {#snippet children({ item: trackId, index })}
              {@const isCurrent = index === queueStore.currentIndex}
              {@const track = resolveTrack(trackId)}
              <div class="queue-row" class:is-active={isCurrent}>
                <!-- Botón principal para saltar a esta pista -->
                <button
                  type="button"
                  class="queue-row-main"
                  onclick={() => handlePlayIndex(index)}
                  aria-label="Reproducir {track?.title ?? `pista ${index + 1}`}"
                >
                  <!-- Indicador de pista actual / índice -->
                  <div class="queue-row-index">
                    {#if isCurrent}
                      {#if track?.artist === 'MauCX'}
                        <StarIndicator active={playerStore.isPlaying} size={16} />
                      {:else if playerStore.isPlaying}
                        <span class="active-pulse">
                          <Icon name="volume" size={14} />
                        </span>
                      {:else}
                        <Icon name="play" size={12} />
                      {/if}
                    {:else}
                      <span class="index-num mono-tabular">{index + 1}</span>
                    {/if}
                  </div>

                  <!-- Metadatos de la pista -->
                  <div class="queue-row-meta">
                    <span class="row-title" title={track?.title ?? `Pista #${trackId}`}>
                      {track?.title ?? `Pista #${trackId}`}
                    </span>
                    <span class="row-artist" title={track?.artist ?? 'Artista desconocido'}>
                      {track?.artist ?? 'Artista desconocido'}
                    </span>
                  </div>

                  <!-- Duración -->
                  <span class="queue-row-duration mono-tabular">
                    {formatDuration(track?.durationMs ?? 0)}
                  </span>
                </button>

                <!-- Acciones de fila: mover arriba, mover abajo, quitar -->
                <div class="queue-row-actions">
                  <button
                    type="button"
                    class="action-btn"
                    disabled={index === 0}
                    title="Mover arriba"
                    aria-label="Mover arriba"
                    onclick={(e) => handleMoveUp(e, index)}
                  >
                    <Icon name="arrow-up" size={13} />
                  </button>

                  <button
                    type="button"
                    class="action-btn"
                    disabled={index === queueStore.trackIds.length - 1}
                    title="Mover abajo"
                    aria-label="Mover abajo"
                    onclick={(e) => handleMoveDown(e, index)}
                  >
                    <Icon name="arrow-down" size={13} />
                  </button>

                  <button
                    type="button"
                    class="action-btn remove-btn"
                    title="Quitar de la cola"
                    aria-label="Quitar de la cola"
                    onclick={(e) => handleRemove(e, index)}
                  >
                    <Icon name="close" size={13} />
                  </button>
                </div>
              </div>
            {/snippet}
          </VirtualList>
        {/if}
      </div>
    </div>
  </div>
{/if}

<style>
  .queue-drawer-overlay {
    position: fixed;
    inset: 0;
    background-color: var(--surface-overlay);
    display: flex;
    justify-content: flex-end;
    z-index: var(--z-drawer);
    animation: fade-in var(--dur-fast) var(--ease-out);
  }

  @keyframes fade-in {
    from {
      opacity: 0;
    }
    to {
      opacity: 1;
    }
  }

  .queue-drawer-panel {
    width: 360px;
    max-width: 90vw;
    height: 100%;
    background-color: var(--surface);
    border-left: 1px solid var(--divider);
    box-shadow: var(--neu-raised);
    display: flex;
    flex-direction: column;
    outline: none;
    animation: slide-in var(--dur-normal) var(--ease-out);
  }

  @keyframes slide-in {
    from {
      transform: translateX(100%);
    }
    to {
      transform: translateX(0);
    }
  }

  .queue-drawer-header {
    height: 64px;
    padding: 0 var(--space-4);
    border-bottom: 1px solid var(--divider);
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    flex-shrink: 0;
  }

  .header-title-slot {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-width: 0;
    color: var(--text-primary);
  }

  .drawer-title {
    font-size: var(--fs-md);
    font-weight: var(--fw-bold);
    margin: 0;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .queue-count {
    font-size: var(--fs-xs);
    color: var(--text-muted);
  }

  .queue-source-tabs {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    padding: var(--space-2) var(--space-4);
    border-bottom: 1px solid var(--divider);
    flex-shrink: 0;
  }

  .queue-source-tab {
    flex: 1;
    padding: 5px var(--space-2);
    border: var(--control-border);
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--text-secondary);
    font-family: var(--font-sans);
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
    cursor: pointer;
    transition:
      background-color var(--dur-fast) var(--ease-out),
      color var(--dur-fast) var(--ease-out);
  }

  .queue-source-tab.is-active {
    background-color: var(--surface-row-active);
    color: var(--brand-magenta-soft);
    font-weight: var(--fw-bold);
  }

  .online-queue-scroll {
    height: 100%;
    overflow-y: auto;
  }

  .header-actions {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    flex-shrink: 0;
  }

  /* WP50: repetir N veces */
  .repeat-n-wrap {
    position: relative;
    display: flex;
    align-items: center;
  }

  .repeat-n-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 28px;
    padding: 0 var(--space-2);
    border: none;
    outline: none;
    background: transparent;
    color: var(--text-muted);
    border-radius: var(--radius-sm);
    cursor: pointer;
    font-size: 11px;
  }

  .repeat-n-btn:hover:not(:disabled) {
    color: var(--text-primary);
  }

  .repeat-n-btn:disabled {
    opacity: 0.4;
    cursor: default;
  }

  .repeat-n-btn.is-active {
    color: var(--brand-magenta-soft);
    background-color: var(--brand-magenta-subtle);
  }

  .repeat-n-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  .repeat-n-label {
    font-family: var(--font-mono);
    font-weight: var(--fw-bold);
  }

  .repeat-n-popover {
    position: absolute;
    top: calc(100% + 8px);
    right: 0;
    width: 232px;
    box-sizing: border-box;
    padding: var(--space-3);
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    background-color: var(--surface);
    box-shadow: var(--neu-raised);
    border-radius: var(--radius-control);
    z-index: 5;
  }

  .repeat-n-title {
    font-size: var(--fs-xs);
    font-weight: var(--fw-bold);
    color: var(--text-secondary);
  }

  .repeat-n-chips,
  .repeat-n-custom {
    display: flex;
    gap: var(--space-2);
  }

  .repeat-n-chip {
    flex: 1;
    padding: var(--space-1) var(--space-2);
    border: var(--control-border);
    border-radius: var(--radius-control);
    background-color: var(--surface);
    box-shadow: var(--neu-raised-sm);
    color: var(--text-secondary);
    font-family: var(--font-sans);
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
    cursor: pointer;
  }

  .repeat-n-chip.is-active {
    box-shadow: var(--neu-inset);
    color: var(--text-accent);
    font-weight: var(--fw-bold);
  }

  .repeat-n-chip:focus-visible {
    outline: none;
    box-shadow: var(--glow-active);
  }

  .repeat-n-input {
    flex: 1;
    min-width: 0;
    box-sizing: border-box;
    padding: var(--space-1) var(--space-2);
    border: var(--control-border);
    border-radius: var(--radius-control);
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
    color: var(--text-primary);
    font-family: var(--font-mono);
    font-size: var(--fs-xs);
    outline: none;
  }

  .repeat-n-input:focus-visible {
    box-shadow: var(--glow-active);
  }

  .repeat-n-error {
    margin: 0;
    font-size: var(--fs-xs);
    color: var(--text-accent);
  }

  :global([data-contrast='high']) .repeat-n-popover {
    border: 1px solid var(--border-contrast);
  }

  :global([data-style='retro-jp']) .repeat-n-popover {
    background-color: var(--surface-elevated);
    border-radius: var(--radius-panel);
  }

  :global([data-style='retro-jp']) .repeat-n-chip {
    box-shadow: none;
    border-color: var(--text-secondary);
    font-family: var(--font-mono);
  }

  :global([data-style='retro-jp']) .repeat-n-chip.is-active {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
  }

  :global([data-style='bw']) .repeat-n-popover {
    border-radius: 0;
    border: var(--control-border);
    border-color: var(--border-contrast);
  }

  :global([data-style='bw']) .repeat-n-chip,
  :global([data-style='bw']) .repeat-n-input {
    box-shadow: none;
    border: 1px solid var(--divider);
    border-radius: 0;
    font-family: var(--font-mono);
  }

  :global([data-style='bw']) .repeat-n-chip.is-active {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
  }

  /* Tracks list */
  .queue-tracks-list {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    padding: var(--space-2) 0;
  }

  /* Empty state */
  .queue-empty-state {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    padding: var(--space-7) var(--space-4);
    text-align: center;
    color: var(--text-muted);
    gap: var(--space-2);
  }

  .empty-icon-wrap {
    width: 56px;
    height: 56px;
    border-radius: var(--radius-round);
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
    display: flex;
    align-items: center;
    justify-content: center;
    margin-bottom: var(--space-2);
    color: var(--text-secondary);
  }

  .empty-title {
    font-size: var(--fs-md);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
    margin: 0;
  }

  .empty-subtitle {
    font-size: var(--fs-xs);
    margin: 0;
    max-width: 200px;
  }

  /* Queue rows: flat design (§AGENTS.md) */
  .queue-row {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    height: 52px;
    padding: var(--space-1) var(--space-4);
    box-sizing: border-box;
    background: transparent;
    border: none;
    box-shadow: var(--neu-flat);
    user-select: none;
    transition: background-color var(--dur-fast) var(--ease-out);
    position: relative;
    contain: layout style paint;
  }

  .queue-row:hover {
    background-color: var(--surface-row-hover);
  }

  .queue-row.is-active {
    background-color: var(--surface-row-active);
  }

  .queue-row-main {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: var(--space-2);
    background: transparent;
    border: none;
    outline: none;
    cursor: pointer;
    text-align: left;
    padding: var(--space-1) 0;
    color: inherit;
    font: inherit;
  }

  .queue-row-main:focus-visible {
    box-shadow: var(--glow-active);
    border-radius: var(--radius-sm);
  }

  .queue-row-index {
    width: 24px;
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    color: var(--text-muted);
  }

  .queue-row.is-active .queue-row-index {
    color: var(--brand-magenta);
  }

  .index-num {
    font-size: var(--fs-xs);
  }

  .active-pulse {
    display: inline-flex;
    animation: pulse 1.8s ease-in-out infinite alternate;
  }

  @keyframes pulse {
    0% {
      opacity: 0.6;
    }
    100% {
      opacity: 1;
    }
  }

  .queue-row-meta {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .row-title {
    font-size: var(--fs-sm);
    font-weight: var(--fw-medium);
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .queue-row.is-active .row-title {
    color: var(--text-accent);
    font-weight: var(--fw-bold);
  }

  .row-artist {
    font-size: var(--fs-xs);
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .queue-row-duration {
    font-size: var(--fs-xs);
    color: var(--text-muted);
    min-width: 34px;
    text-align: right;
    flex-shrink: 0;
  }

  .mono-tabular {
    font-family: var(--font-mono);
    font-variant-numeric: tabular-nums;
  }

  /* Action buttons per row */
  .queue-row-actions {
    display: flex;
    align-items: center;
    gap: 2px;
    opacity: 0;
    transition: opacity var(--dur-fast) var(--ease-out);
    flex-shrink: 0;
  }

  .queue-row:hover .queue-row-actions,
  .queue-row:focus-within .queue-row-actions {
    opacity: 1;
  }

  .action-btn {
    border: none;
    outline: none;
    background: transparent;
    cursor: pointer;
    color: var(--text-secondary);
    padding: var(--space-1);
    border-radius: var(--radius-sm);
    display: flex;
    align-items: center;
    justify-content: center;
    transition:
      color var(--dur-fast) var(--ease-out),
      background-color var(--dur-fast) var(--ease-out);
  }

  .action-btn:hover:not(:disabled) {
    color: var(--text-primary);
    background-color: var(--surface);
  }

  .action-btn.remove-btn:hover:not(:disabled) {
    color: var(--status-danger);
  }

  .action-btn:disabled {
    opacity: 0.3;
    cursor: not-allowed;
  }

  .action-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  @media (prefers-reduced-motion: reduce) {
    .queue-drawer-overlay,
    .queue-drawer-panel,
    .active-pulse {
      animation: none !important;
    }
  }

  /* High contrast */
  :global([data-contrast='high']) .queue-drawer-panel {
    border-left: 1px solid var(--border-contrast);
  }

  :global([data-contrast='high']) .queue-drawer-header {
    border-bottom: 1px solid var(--border-contrast);
  }

  :global([data-contrast='high']) .queue-row.is-active {
    border: 1px solid var(--border-contrast);
  }

  /* Retro JP: consola lateral de cola con bordes nítidos y filas planas */
  :global([data-style='retro-jp']) .queue-drawer-panel {
    background-color: var(--surface-elevated);
    border-left: 1.5px solid var(--divider);
    box-shadow: -3px 0 0 0 var(--shadow-hard);
  }

  :global([data-style='retro-jp']) .queue-drawer-header {
    background-color: var(--surface);
    border-bottom: 1.5px solid var(--divider);
  }

  :global([data-style='retro-jp']) .drawer-title {
    font-family: var(--font-mono);
    font-size: var(--fs-sm);
    text-transform: uppercase;
    letter-spacing: 0.06em;
  }

  :global([data-style='retro-jp']) .queue-count {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    padding: 1px 8px;
    border-radius: 999px;
    font-weight: var(--fw-bold);
  }

  :global([data-style='retro-jp']) .empty-icon-wrap {
    box-shadow: none;
    border: var(--border-retro);
    background-color: var(--surface);
  }

  :global([data-style='retro-jp']) .queue-row {
    box-shadow: var(--neu-flat);
    border-bottom: 1px solid var(--divider);
    border-left: 3px solid transparent;
  }

  :global([data-style='retro-jp']) .queue-row.is-active {
    background-color: var(--surface-row-active);
    border-left-color: var(--brand-magenta);
  }

  :global([data-style='retro-jp']) .action-btn {
    border-radius: 999px;
    border: 1px solid transparent;
  }

  :global([data-style='retro-jp']) .action-btn:hover:not(:disabled) {
    border-color: var(--divider);
    background-color: var(--surface);
  }

  :global([data-style='retro-jp']) .action-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  /* B&W: drawer editorial 0px con borde 1px, filas SIEMPRE planas (--neu-flat) e inversión binaria */
  :global([data-style='bw']) .queue-drawer-panel {
    background-color: var(--surface-elevated);
    border-left: 1px solid var(--border-contrast);
    border-radius: var(--radius-panel);
    box-shadow: none;
  }

  :global([data-style='bw']) .queue-drawer-header {
    background-color: var(--surface);
    border-bottom: 1px solid var(--divider);
  }

  :global([data-style='bw']) .drawer-title {
    font-family: var(--font-mono);
    font-size: var(--fs-sm);
    font-weight: var(--fw-bold);
    text-transform: uppercase;
    letter-spacing: 0.08em;
  }

  :global([data-style='bw']) .queue-count {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    padding: 1px 7px;
    border-radius: var(--radius-sm);
    font-weight: var(--fw-bold);
  }

  :global([data-style='bw']) .empty-icon-wrap {
    box-shadow: none;
    border: 1px solid var(--divider);
    border-radius: var(--radius-sm);
    background-color: var(--surface);
    color: var(--text-primary);
  }

  :global([data-style='bw']) .queue-row {
    box-shadow: var(--neu-flat);
    border-bottom: 1px solid var(--divider);
    border-left: 3px solid transparent;
    transition: none;
  }

  :global([data-style='bw']) .queue-row:hover {
    background-color: var(--surface-row-hover);
    box-shadow: var(--neu-flat);
  }

  :global([data-style='bw']) .queue-row.is-active {
    background-color: var(--surface-row-active);
    border-left-color: var(--surface-contrast);
    box-shadow: var(--neu-flat);
  }

  :global([data-style='bw']) .queue-row.is-active .queue-row-index,
  :global([data-style='bw']) .queue-row.is-active .row-title {
    color: var(--text-primary);
  }

  :global([data-style='bw']) .queue-row-main:focus-visible {
    box-shadow: var(--glow-active);
    border-radius: var(--radius-sm);
  }

  :global([data-style='bw']) .action-btn {
    border-radius: var(--radius-sm);
    border: 1px solid transparent;
    transition: none;
  }

  :global([data-style='bw']) .action-btn:hover:not(:disabled),
  :global([data-style='bw']) .action-btn.remove-btn:hover:not(:disabled) {
    border-color: var(--surface-contrast);
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
  }

  :global([data-style='bw']) .action-btn:focus-visible {
    box-shadow: var(--glow-active);
  }
</style>
