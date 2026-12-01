<script lang="ts">
  import Icon from './Icon.svelte';
  import { settingsStore } from '../stores';
  import type { ThemeMode } from '../ipc/types';

  interface Props {
    ariaLabel?: string;
  }

  let { ariaLabel = 'Cambiar tema' }: Props = $props();

  const theme = $derived<ThemeMode>(settingsStore.theme);
  let transitionTimer: ReturnType<typeof setTimeout> | null = null;

  $effect(() => {
    return () => {
      if (transitionTimer) {
        clearTimeout(transitionTimer);
        transitionTimer = null;
      }
    };
  });

  function setTheme(newTheme: ThemeMode) {
    if (theme === newTheme) return;

    const prefersReducedMotion =
      typeof window !== 'undefined' &&
      typeof window.matchMedia === 'function' &&
      window.matchMedia('(prefers-reduced-motion: reduce)').matches;

    if (typeof document !== 'undefined' && !prefersReducedMotion) {
      document.documentElement.classList.add('theme-transitioning');
      if (transitionTimer) clearTimeout(transitionTimer);
      transitionTimer = setTimeout(() => {
        document.documentElement.classList.remove('theme-transitioning');
        transitionTimer = null;
      }, 250);
    }

    void settingsStore.setTheme(newTheme);
  }
</script>

<div class="theme-switch-container" role="radiogroup" aria-label={ariaLabel}>
  <button
    type="button"
    role="radio"
    aria-checked={theme === 'dark'}
    class="theme-segment"
    class:is-active={theme === 'dark'}
    onclick={() => setTheme('dark')}
    aria-label="Tema oscuro (mitad sombra)"
  >
    <Icon name="moon" size={16} />
    <span class="label">Sombra</span>
  </button>

  <button
    type="button"
    role="radio"
    aria-checked={theme === 'light'}
    class="theme-segment"
    class:is-active={theme === 'light'}
    onclick={() => setTheme('light')}
    aria-label="Tema claro (mitad luz)"
  >
    <Icon name="sun" size={16} />
    <span class="label">Luz</span>
  </button>
</div>

<style>
  .theme-switch-container {
    display: inline-flex;
    padding: var(--space-1);
    border-radius: var(--radius-control);
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
    gap: var(--space-1);
    box-sizing: border-box;
  }

  .theme-segment {
    position: relative;
    border: none;
    outline: none;
    background-color: transparent;
    color: var(--text-secondary);
    font-family: var(--font-sans);
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-sm);
    cursor: pointer;
    user-select: none;
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    transition:
      color var(--dur-fast) var(--ease-out),
      background-color var(--dur-fast) var(--ease-out);
    box-sizing: border-box;
  }

  .theme-segment:hover:not(.is-active) {
    color: var(--text-primary);
  }

  /* Doble codificación: relieve inset + color magenta */
  .theme-segment.is-active {
    background-color: var(--surface);
    color: var(--brand-magenta);
    box-shadow: var(--neu-inset);
  }

  .theme-segment:focus-visible {
    box-shadow: var(--glow-active);
  }

  .label {
    line-height: 1;
  }

  /* High contrast */
  :global([data-contrast='high']) .theme-switch-container {
    border: 1px solid var(--border-contrast);
  }

  :global([data-contrast='high']) .theme-segment.is-active {
    border: 1px solid var(--border-contrast);
  }

  /* Barrido vertical sutil al cambiar de tema si no hay prefers-reduced-motion */
  :global(html.theme-transitioning *) {
    transition:
      background-color var(--dur-normal) var(--ease-out),
      color var(--dur-normal) var(--ease-out),
      border-color var(--dur-normal) var(--ease-out) !important;
  }

  /* Retro JP: selector plano de cápsulas contrastadas sin sombra neumórfica */
  :global([data-style='retro-jp']) .theme-switch-container {
    background-color: var(--surface);
    box-shadow: none;
    border: 1.5px solid var(--divider);
    border-radius: var(--radius-control);
    padding: 3px;
    gap: 3px;
  }

  :global([data-style='retro-jp']) .theme-segment {
    border-radius: var(--radius-control);
    font-family: var(--font-mono);
    font-size: 11px;
    font-weight: var(--fw-bold);
    letter-spacing: 0.05em;
    text-transform: uppercase;
    padding: 5px var(--space-3);
    border: 1px solid transparent;
  }

  :global([data-style='retro-jp']) .theme-segment:hover:not(.is-active) {
    background-color: var(--surface-row-hover);
    color: var(--text-primary);
  }

  :global([data-style='retro-jp']) .theme-segment.is-active {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border-color: var(--brand-magenta);
    box-shadow: none;
  }

  :global([data-style='retro-jp']) .theme-segment:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='retro-jp'][data-contrast='high']) .theme-switch-container {
    border: 2px solid var(--border-contrast);
  }

  :global([data-style='retro-jp'][data-contrast='high']) .theme-segment.is-active {
    border: 2px solid var(--brand-magenta);
  }

  /* B&W: conmutador rectangular afilado 1px con inversión binaria sin relieve blando */
  :global([data-style='bw']) .theme-switch-container {
    background-color: var(--surface);
    box-shadow: none;
    border: 1px solid var(--divider);
    border-radius: var(--radius-sm);
    padding: 2px;
    gap: 2px;
  }

  :global([data-style='bw']) .theme-segment {
    border-radius: var(--radius-sm);
    font-family: var(--font-mono);
    font-size: 11px;
    font-weight: var(--fw-bold);
    letter-spacing: 0.06em;
    text-transform: uppercase;
    padding: 5px var(--space-3);
    border: 1px solid transparent;
    color: var(--text-secondary);
    transition: none;
  }

  :global([data-style='bw']) .theme-segment:hover:not(.is-active),
  :global([data-style='bw']) .theme-segment.is-active {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border-color: var(--surface-contrast);
    box-shadow: none;
  }

  :global([data-style='bw']) .theme-segment:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='bw'][data-contrast='high']) .theme-switch-container {
    border: 2px solid var(--border-contrast);
  }

  :global([data-style='bw'][data-contrast='high']) .theme-segment.is-active {
    border: 2px solid var(--border-contrast);
  }
</style>
