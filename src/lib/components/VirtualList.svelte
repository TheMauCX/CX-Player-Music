<script lang="ts" generics="T">
  /* eslint-disable no-undef */
  import type { Snippet } from 'svelte';
  import { calculateVirtualWindow } from '../mock/data';

  interface Props<T> {
    items: T[];
    itemHeight?: number;
    overscan?: number;
    class?: string;
    ariaLabel?: string;
    onrangechange?: (startIndex: number, endIndex: number) => void;
    children: Snippet<[{ item: T; index: number }]>;
  }

  let {
    items,
    itemHeight = 44,
    overscan = 8,
    class: className = '',
    ariaLabel = 'Lista de pistas',
    onrangechange,
    children,
  }: Props<T> = $props();

  let container = $state<HTMLElement | null>(null);
  let scrollTop = $state(0);
  let containerHeight = $state(600);

  function handleScroll(e: Event) {
    const target = e.currentTarget as HTMLElement;
    scrollTop = target.scrollTop;
  }

  $effect(() => {
    if (!container) return;
    const ro = new ResizeObserver((entries) => {
      for (const entry of entries) {
        if (entry.contentRect.height > 0) {
          containerHeight = entry.contentRect.height;
        }
      }
    });
    ro.observe(container);
    if (container.clientHeight > 0) {
      containerHeight = container.clientHeight;
    }
    return () => ro.disconnect();
  });

  const win = $derived(
    calculateVirtualWindow(scrollTop, containerHeight, items.length, itemHeight, overscan),
  );

  $effect(() => {
    onrangechange?.(win.startIndex, win.endIndex);
  });

  const visibleSlice = $derived(
    items.slice(win.startIndex, win.endIndex).map((item, idx) => ({
      item,
      index: win.startIndex + idx,
      top: (win.startIndex + idx) * itemHeight,
    })),
  );
</script>

<div
  bind:this={container}
  class="virtual-list-container {className}"
  onscroll={handleScroll}
  role="region"
  aria-label={ariaLabel}
>
  <div class="virtual-spacer" style="height: {win.totalHeight}px;">
    {#each visibleSlice as v (v.index)}
      <div class="virtual-row" style="height: {itemHeight}px; transform: translateY({v.top}px);">
        {@render children({ item: v.item, index: v.index })}
      </div>
    {/each}
  </div>
</div>

<style>
  .virtual-list-container {
    position: relative;
    width: 100%;
    height: 100%;
    overflow-y: auto;
    overflow-x: hidden;
    outline: none;
    box-sizing: border-box;
  }

  .virtual-spacer {
    position: relative;
    width: 100%;
    pointer-events: auto;
  }

  .virtual-row {
    position: absolute;
    top: 0;
    left: 0;
    right: 0;
    width: 100%;
    box-sizing: border-box;
    contain: layout style paint;
  }
</style>
