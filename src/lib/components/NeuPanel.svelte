<script lang="ts">
  import type { Snippet } from 'svelte';

  interface Props {
    variant?: 'raised' | 'inset' | 'flat';
    padding?: 'none' | 'sm' | 'md' | 'lg';
    class?: string;
    children?: Snippet;
  }

  let { variant = 'raised', padding = 'md', class: className = '', children }: Props = $props();
</script>

<div class="neu-panel variant-{variant} padding-{padding} {className}">
  {@render children?.()}
</div>

<style>
  .neu-panel {
    border-radius: var(--radius-panel);
    background-color: var(--surface);
    color: var(--text-primary);
    box-sizing: border-box;
    transition: background-color var(--dur-normal) var(--ease-out);
  }

  /* Variantes */
  .variant-raised {
    box-shadow: var(--neu-raised);
  }

  .variant-inset {
    box-shadow: var(--neu-inset);
  }

  .variant-flat {
    box-shadow: var(--neu-flat);
  }

  /* Padding */
  .padding-none {
    padding: 0;
  }

  .padding-sm {
    padding: var(--space-3);
  }

  .padding-md {
    padding: var(--space-5);
  }

  .padding-lg {
    padding: var(--space-6);
  }

  /* High contrast */
  :global([data-contrast='high']) .neu-panel {
    border: 1px solid var(--border-contrast);
  }

  /* Retro JP: tarjeta bento con borde arquitectonico */
  :global([data-style='retro-jp']) .neu-panel {
    border: var(--border-retro);
    background-color: var(--surface-elevated);
  }
  :global([data-style='retro-jp']) .neu-panel.variant-inset {
    background-color: var(--surface);
    border-color: var(--text-secondary);
    box-shadow: none;
  }
  :global([data-style='retro-jp']) .neu-panel.variant-flat {
    background-color: var(--surface);
  }

  /* B&W: marco editorial sin sombras */
  :global([data-style='bw']) .neu-panel {
    border: 1px solid var(--divider);
    border-radius: var(--radius-panel);
    background-color: var(--surface-elevated);
    box-shadow: none;
    transition: none;
  }
  :global([data-style='bw']) .neu-panel.variant-inset {
    background-color: var(--surface);
    border-color: var(--text-secondary);
  }
  :global([data-style='bw']) .neu-panel.variant-flat {
    background-color: var(--surface);
  }
</style>
