<script lang="ts">
  import NeuButton from '../components/NeuButton.svelte';
  import NeuToggle from '../components/NeuToggle.svelte';
  import { CX_STYLES, CX_STYLE_LABELS, type CxThemeStore } from './theme.svelte';

  interface Props {
    store: CxThemeStore;
  }

  let { store }: Props = $props();
</script>

<div class="cx-theme-controls">
  <div class="group" role="radiogroup" aria-label="Estilo visual">
    {#each CX_STYLES as style (style)}
      <NeuButton
        size="sm"
        variant={store.style === style ? 'accent' : 'default'}
        ariaLabel="Estilo {CX_STYLE_LABELS[style]}"
        onclick={() => store.setStyle(style)}
      >
        {CX_STYLE_LABELS[style]}
      </NeuButton>
    {/each}
  </div>

  <div class="group" role="radiogroup" aria-label="Tema">
    <NeuButton
      size="sm"
      variant={store.theme === 'dark' ? 'accent' : 'default'}
      onclick={() => store.setTheme('dark')}>Oscuro</NeuButton
    >
    <NeuButton
      size="sm"
      variant={store.theme === 'light' ? 'accent' : 'default'}
      onclick={() => store.setTheme('light')}>Claro</NeuButton
    >
  </div>

  <label class="contrast">
    <span>Alto contraste</span>
    <NeuToggle
      checked={store.highContrast}
      ariaLabel="Alto contraste"
      onchange={(on) => store.setHighContrast(on)}
    />
  </label>
</div>

<style>
  .cx-theme-controls {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-4);
  }

  .group {
    display: inline-flex;
    gap: var(--space-2);
  }

  .contrast {
    display: inline-flex;
    align-items: center;
    gap: var(--space-3);
    font-size: var(--fs-sm);
    color: var(--text-secondary);
  }
</style>
