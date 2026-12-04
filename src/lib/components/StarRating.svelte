<script module lang="ts">
  /** Número de estrellas de la escala de valoración (contrato v3: 1..5). */
  export const STAR_COUNT = 5;

  /**
   * Valoración resultante de pulsar `key` con la valoración vigente `current`.
   * Devuelve `undefined` si la tecla no afecta a la valoración. `null` quita la valoración.
   */
  export function ratingFromKey(current: number | null, key: string): number | null | undefined {
    if (key === '0') return null;
    if (key.length === 1 && key >= '1' && key <= '5') return Number(key);
    const cur = current ?? 0;
    switch (key) {
      case 'ArrowRight':
      case 'ArrowUp':
        return Math.min(STAR_COUNT, cur + 1);
      case 'ArrowLeft':
      case 'ArrowDown':
        return cur <= 1 ? null : cur - 1;
      case 'Home':
        return null;
      case 'End':
        return STAR_COUNT;
      default:
        return undefined;
    }
  }
</script>

<script lang="ts">
  interface Props {
    /** Valoración actual (1..5) o `null`/`undefined` si no hay. */
    value?: number | null;
    /** Se invoca con 1..5 o `null` (quitar valoración). */
    onChange?: (value: number | null) => void;
    /** Versión compacta para filas de listas. */
    compact?: boolean;
    /** Solo lectura: se muestran las estrellas sin permitir cambios. */
    readonly?: boolean;
    /** Tamaño de cada estrella en px (por defecto 20, o 13 en modo compacto). */
    size?: number;
    /** Etiqueta accesible del grupo. */
    label?: string;
  }

  let {
    value = null,
    onChange,
    compact = false,
    readonly = false,
    size,
    label = 'Valoración',
  }: Props = $props();

  const stars = Array.from({ length: STAR_COUNT }, (_, i) => i + 1);
  const starSize = $derived(size ?? (compact ? 13 : 20));
  const current = $derived(value ?? null);
  let hovered = $state<number | null>(null);
  let groupEl = $state<HTMLDivElement | null>(null);

  const shown = $derived(hovered ?? current ?? 0);
  // Una sola estrella forma parte del orden de tabulación (patrón radiogroup).
  const tabStop = $derived(current ?? 1);

  function commit(next: number | null) {
    if (readonly) return;
    onChange?.(next);
  }

  function focusStar(n: number | null) {
    const buttons = groupEl?.querySelectorAll<HTMLButtonElement>('button[role="radio"]');
    buttons?.[(n ?? 1) - 1]?.focus();
  }

  function handleClick(e: MouseEvent, n: number) {
    e.stopPropagation();
    // Pulsar la valoración vigente la quita.
    commit(current === n ? null : n);
  }

  function handleKeydown(e: KeyboardEvent) {
    if (readonly) return;
    if (e.key === ' ' || e.key === 'Enter') {
      // Evita los atajos globales de la ventana; el clic nativo del botón sigue activo.
      e.stopPropagation();
      return;
    }
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    const next = ratingFromKey(current, e.key);
    if (next === undefined) return;
    e.preventDefault();
    e.stopPropagation();
    commit(next);
    focusStar(next);
  }
</script>

<div
  bind:this={groupEl}
  class="star-rating"
  class:is-compact={compact}
  class:is-readonly={readonly}
  role="radiogroup"
  aria-label={label}
  aria-readonly={readonly}
  data-rating={current ?? 0}
  tabindex="-1"
  onkeydown={handleKeydown}
  onmouseleave={() => (hovered = null)}
>
  {#each stars as n (n)}
    <button
      type="button"
      class="star-btn"
      class:is-filled={n <= shown}
      class:is-preview={hovered !== null && n <= hovered}
      role="radio"
      aria-checked={current === n}
      aria-label={n === 1 ? '1 estrella' : `${n} estrellas`}
      tabindex={readonly ? -1 : tabStop === n ? 0 : -1}
      disabled={readonly}
      onclick={(e) => handleClick(e, n)}
      onmouseenter={() => {
        if (!readonly) hovered = n;
      }}
    >
      <svg
        width={starSize}
        height={starSize}
        viewBox="0 0 24 24"
        class="star-glyph"
        aria-hidden="true"
      >
        <path d="M12 2.6l2.9 6 6.6.9-4.8 4.6 1.2 6.6L12 17.5l-5.9 3.2 1.2-6.6L2.5 9.5l6.6-.9z" />
      </svg>
    </button>
  {/each}
</div>

<style>
  .star-rating {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
    outline: none;
  }

  .star-rating.is-compact {
    gap: 0;
  }

  .star-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    padding: 2px;
    margin: 0;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    border-radius: var(--radius-sm);
    cursor: pointer;
    transition: color var(--dur-fast) var(--ease-out);
  }

  .is-compact .star-btn {
    padding: 1px;
  }

  .star-btn:disabled {
    cursor: default;
  }

  .star-glyph {
    fill: none;
    stroke: currentColor;
    stroke-width: 1.8;
    stroke-linejoin: round;
  }

  .star-btn.is-filled {
    color: var(--text-accent);
  }

  .star-btn.is-filled .star-glyph {
    fill: currentColor;
  }

  .star-btn.is-preview {
    color: var(--brand-magenta);
  }

  .star-btn:focus-visible {
    outline: none;
    box-shadow: var(--glow-active);
  }

  :global([data-style='retro-jp']) .star-btn {
    border-radius: 0;
  }

  :global([data-style='bw']) .star-btn {
    border-radius: 0;
    transition: none;
  }

  :global([data-style='bw']) .star-btn.is-filled,
  :global([data-style='bw']) .star-btn.is-preview {
    color: var(--text-primary);
  }

  :global([data-style='bw']) .star-glyph {
    stroke-linejoin: miter;
  }
</style>
