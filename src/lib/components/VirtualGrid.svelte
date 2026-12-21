<script lang="ts" generics="T">
  /* eslint-disable no-undef */
  import type { Snippet } from 'svelte';
  import { calculateVirtualWindow } from '../mock/data';

  interface Props<T> {
    items: T[];
    minColWidth?: number;
    gap?: number;
    /** Altura fija de fila (incluye gap inferior) cuando las tarjetas tienen alto constante. */
    rowHeight?: number;
    /** Altura adicional (padding + metadatos) sobre una portada cuadrada 1:1 de ancho (colWidth - 24). */
    squareExtraHeight?: number;
    overscanRows?: number;
    class?: string;
    ariaLabel?: string;
    children: Snippet<[{ item: T; index: number }]>;
  }

  let {
    items,
    minColWidth = 176,
    gap = 24,
    rowHeight,
    squareExtraHeight = 122,
    overscanRows = 2,
    class: className = '',
    ariaLabel = 'Cuadrícula',
    children,
  }: Props<T> = $props();

  let container = $state<HTMLElement | null>(null);
  let scrollTop = $state(0);
  let containerHeight = $state(600);
  let containerWidth = $state(900);

  function handleScroll(e: Event) {
    scrollTop = (e.currentTarget as HTMLElement).scrollTop;
  }

  $effect(() => {
    if (!container || typeof ResizeObserver === 'undefined') return;
    const ro = new ResizeObserver((entries) => {
      for (const entry of entries) {
        if (entry.contentRect.height > 0) containerHeight = entry.contentRect.height;
        if (entry.contentRect.width > 0) containerWidth = entry.contentRect.width;
      }
    });
    ro.observe(container);
    if (container.clientHeight > 0) containerHeight = container.clientHeight;
    const style = getComputedStyle(container);
    const padX = parseFloat(style.paddingLeft || '0') + parseFloat(style.paddingRight || '0');
    if (container.clientWidth - padX > 0) containerWidth = container.clientWidth - padX;
    return () => ro.disconnect();
  });

  const columns = $derived(Math.max(1, Math.floor((containerWidth + gap) / (minColWidth + gap))));

  const colWidth = $derived(
    containerWidth > 0 ? (containerWidth - gap * (columns - 1)) / columns : minColWidth,
  );

  const effectiveRowHeight = $derived(
    rowHeight ?? Math.round(Math.max(80, colWidth - 24) + squareExtraHeight + gap),
  );

  const rowCount = $derived(Math.ceil(items.length / columns));

  const win = $derived(
    calculateVirtualWindow(scrollTop, containerHeight, rowCount, effectiveRowHeight, overscanRows),
  );

  $effect(() => {
    const maxScroll = Math.max(0, win.totalHeight - containerHeight);
    if (container && scrollTop > maxScroll) {
      container.scrollTop = 0;
      scrollTop = 0;
    }
  });

  const visibleRows = $derived.by(() => {
    const out: {
      rowIndex: number;
      top: number;
      cells: { item: T; index: number }[];
    }[] = [];
    for (let r = win.startIndex; r < win.endIndex; r++) {
      const start = r * columns;
      const end = Math.min(items.length, start + columns);
      const cells: { item: T; index: number }[] = [];
      for (let i = start; i < end; i++) {
        cells.push({ item: items[i], index: i });
      }
      out.push({
        rowIndex: r,
        top: r * effectiveRowHeight,
        cells,
      });
    }
    return out;
  });
</script>

<div
  bind:this={container}
  class="virtual-grid-container {className}"
  onscroll={handleScroll}
  role="region"
  aria-label={ariaLabel}
>
  <div class="virtual-grid-spacer" style="height: {win.totalHeight}px;">
    {#each visibleRows as row (row.rowIndex)}
      <div
        class="virtual-grid-row"
        style="transform: translateY({row.top}px); --vg-cols: {columns}; --vg-gap: {gap}px;"
      >
        {#each row.cells as cell (cell.index)}
          {@render children({ item: cell.item, index: cell.index })}
        {/each}
      </div>
    {/each}
  </div>
</div>

<style>
  .virtual-grid-container {
    position: relative;
    flex: 1;
    min-height: 0;
    width: calc(100% + var(--space-6) * 2);
    margin: 0 calc(var(--space-6) * -1);
    padding: var(--space-2) var(--space-6) var(--space-6);
    overflow-y: auto;
    overflow-x: hidden;
    box-sizing: border-box;
    outline: none;
  }

  .virtual-grid-spacer {
    position: relative;
    width: 100%;
  }

  .virtual-grid-row {
    position: absolute;
    top: 0;
    left: 0;
    right: 0;
    display: grid;
    grid-template-columns: repeat(var(--vg-cols), minmax(0, 1fr));
    gap: var(--vg-gap);
    contain: layout style;
  }
</style>
