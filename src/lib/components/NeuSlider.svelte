<script lang="ts">
  interface Props {
    value?: number;
    min?: number;
    max?: number;
    step?: number;
    ariaLabel?: string;
    disabled?: boolean;
    onchange?: (val: number) => void;
    oninput?: (val: number) => void;
  }

  let {
    value = $bindable(0),
    min = 0,
    max = 100,
    step = 1,
    ariaLabel = 'Control deslizante',
    disabled = false,
    onchange,
    oninput,
  }: Props = $props();

  let trackElement = $state<HTMLElement | null>(null);
  let isDragging = $state(false);

  const percentage = $derived(
    max > min ? Math.max(0, Math.min(100, ((value - min) / (max - min)) * 100)) : 0,
  );

  function clampAndStep(rawVal: number): number {
    const clamped = Math.max(min, Math.min(max, rawVal));
    const stepped = Math.round((clamped - min) / step) * step + min;
    const precision = step.toString().includes('.') ? step.toString().split('.')[1].length : 0;
    return Number(stepped.toFixed(precision));
  }

  function updateFromPointer(clientX: number) {
    if (!trackElement || disabled) return;
    const rect = trackElement.getBoundingClientRect();
    const ratio = Math.max(0, Math.min(1, (clientX - rect.left) / rect.width));
    const newVal = clampAndStep(min + ratio * (max - min));
    if (newVal !== value) {
      value = newVal;
      oninput?.(newVal);
      onchange?.(newVal);
    }
  }

  function handlePointerDown(e: PointerEvent) {
    if (disabled || e.button !== 0) return;
    isDragging = true;
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    updateFromPointer(e.clientX);
  }

  function handlePointerMove(e: PointerEvent) {
    if (isDragging && !disabled) {
      updateFromPointer(e.clientX);
    }
  }

  function handlePointerUp(e: PointerEvent) {
    if (isDragging) {
      isDragging = false;
      try {
        (e.currentTarget as HTMLElement).releasePointerCapture(e.pointerId);
      } catch {
        // Ignorar si no estaba capturado
      }
      onchange?.(value);
    }
  }

  function handleKeyDown(e: KeyboardEvent) {
    if (disabled) return;
    let delta = 0;
    if (e.key === 'ArrowRight' || e.key === 'ArrowUp') {
      delta = step;
    } else if (e.key === 'ArrowLeft' || e.key === 'ArrowDown') {
      delta = -step;
    } else if (e.key === 'PageUp') {
      delta = step * 10;
    } else if (e.key === 'PageDown') {
      delta = -step * 10;
    } else if (e.key === 'Home') {
      const newVal = min;
      if (newVal !== value) {
        value = newVal;
        oninput?.(newVal);
        onchange?.(newVal);
      }
      e.preventDefault();
      return;
    } else if (e.key === 'End') {
      const newVal = max;
      if (newVal !== value) {
        value = newVal;
        oninput?.(newVal);
        onchange?.(newVal);
      }
      e.preventDefault();
      return;
    } else {
      return;
    }

    e.preventDefault();
    const newVal = clampAndStep(value + delta);
    if (newVal !== value) {
      value = newVal;
      oninput?.(newVal);
      onchange?.(newVal);
    }
  }
</script>

<div
  class="neu-slider-container"
  class:is-disabled={disabled}
  class:is-dragging={isDragging}
  role="slider"
  tabindex={disabled ? -1 : 0}
  aria-label={ariaLabel}
  aria-valuemin={min}
  aria-valuemax={max}
  aria-valuenow={value}
  onkeydown={handleKeyDown}
  onpointerdown={handlePointerDown}
  onpointermove={handlePointerMove}
  onpointerup={handlePointerUp}
  onpointercancel={handlePointerUp}
>
  <div class="slider-track" bind:this={trackElement}>
    <div class="track-fill" style="width: {percentage}%;"></div>
  </div>

  <div class="slider-thumb" style="left: calc({percentage}% - 10px);" aria-hidden="true">
    <div class="thumb-eye-pupil"></div>
  </div>
</div>

<style>
  .neu-slider-container {
    position: relative;
    width: 100%;
    height: 32px;
    display: flex;
    align-items: center;
    cursor: pointer;
    touch-action: none;
    user-select: none;
    outline: none;
  }

  .slider-track {
    position: relative;
    width: 100%;
    height: 8px;
    border-radius: var(--radius-sm);
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
    overflow: hidden;
  }

  .track-fill {
    height: 100%;
    background-color: var(--brand-magenta);
    border-radius: var(--radius-sm);
    transition: width var(--dur-press) var(--ease-out);
  }

  .is-dragging .track-fill {
    transition: none;
  }

  /* Thumb tipo "ojo" */
  .slider-thumb {
    position: absolute;
    top: 50%;
    transform: translateY(-50%);
    width: 20px;
    height: 20px;
    border-radius: var(--radius-round);
    background-color: var(--surface);
    box-shadow: var(--neu-raised-sm);
    display: flex;
    align-items: center;
    justify-content: center;
    pointer-events: none;
    transition:
      transform var(--dur-fast) var(--ease-out),
      left var(--dur-press) var(--ease-out);
    box-sizing: border-box;
  }

  .is-dragging .slider-thumb {
    transition: transform var(--dur-fast) var(--ease-out);
    transform: translateY(-50%) scale(1.12);
  }

  /* Pupila del ojo en brand-magenta */
  .thumb-eye-pupil {
    width: 6px;
    height: 6px;
    border-radius: var(--radius-round);
    background-color: var(--brand-magenta);
  }

  /* Focus visible */
  .neu-slider-container:focus-visible .slider-thumb {
    box-shadow: var(--glow-active);
  }

  /* Disabled state */
  .neu-slider-container.is-disabled {
    cursor: not-allowed;
    opacity: 0.5;
  }

  /* High contrast */
  :global([data-contrast='high']) .slider-track {
    border: 1px solid var(--border-contrast);
  }

  :global([data-contrast='high']) .slider-thumb {
    border: 1px solid var(--border-contrast);
  }

  /* Retro JP: pista plana, thumb capsula vertical */
  :global([data-style='retro-jp']) .slider-track {
    box-shadow: none;
    border: 1.5px solid var(--text-secondary);
    box-sizing: border-box;
    background-color: var(--surface-elevated);
    border-radius: 999px;
  }
  :global([data-style='retro-jp']) .track-fill {
    border-radius: 0;
  }
  :global([data-style='retro-jp']) .slider-thumb {
    width: 12px;
    height: 24px;
    border-radius: 999px;
    background-color: var(--surface-contrast);
    box-shadow: 0 0 0 1.5px var(--brand-magenta);
  }
  :global([data-style='retro-jp']) .thumb-eye-pupil {
    width: 4px;
    height: 10px;
    border-radius: 999px;
    background-color: var(--brand-magenta);
  }
  :global([data-style='retro-jp']) .neu-slider-container:focus-visible .slider-thumb {
    box-shadow: var(--glow-active);
  }

  /* B&W: riel fino de regla editorial, thumb rectangular vertical */
  :global([data-style='bw']) .slider-track {
    height: 2px;
    box-shadow: none;
    border-radius: 0;
    background-color: var(--divider);
    overflow: visible;
  }
  :global([data-style='bw']) .track-fill {
    border-radius: 0;
    background-color: var(--brand-magenta);
    transition: none;
  }
  :global([data-style='bw']) .slider-thumb {
    width: 8px;
    height: 22px;
    border-radius: 0;
    background-color: var(--surface-contrast);
    border: 1px solid var(--surface);
    box-shadow: none;
    transition: none;
  }
  :global([data-style='bw']) .is-dragging .slider-thumb {
    transform: translateY(-50%);
    background-color: var(--surface);
    border-color: var(--text-primary);
  }
  :global([data-style='bw']) .thumb-eye-pupil {
    display: none;
  }
  :global([data-style='bw']) .neu-slider-container:focus-visible .slider-thumb {
    box-shadow: var(--glow-active);
  }
</style>
