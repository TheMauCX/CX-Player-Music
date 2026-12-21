<script lang="ts">
  import type { Snippet } from 'svelte';
  import Icon from './Icon.svelte';

  interface Props {
    value?: string;
    placeholder?: string;
    disabled?: boolean;
    type?: string;
    ariaLabel?: string;
    clearable?: boolean;
    oninput?: (value: string) => void;
    onchange?: (value: string) => void;
    children?: Snippet;
  }

  let {
    value = $bindable(''),
    placeholder = '',
    disabled = false,
    type = 'text',
    ariaLabel,
    clearable = false,
    oninput,
    onchange,
    children,
  }: Props = $props();

  let isFocused = $state(false);
  let inputElement = $state<HTMLInputElement | null>(null);

  function handleInput(e: Event) {
    const target = e.target as HTMLInputElement;
    value = target.value;
    oninput?.(value);
  }

  function handleChange(e: Event) {
    const target = e.target as HTMLInputElement;
    value = target.value;
    onchange?.(value);
  }

  function handleClear() {
    value = '';
    oninput?.('');
    onchange?.('');
    inputElement?.focus();
  }
</script>

<div class="neu-input-wrapper" class:is-focused={isFocused} class:is-disabled={disabled}>
  {#if children}
    <span class="left-icon-slot">
      {@render children()}
    </span>
  {/if}

  <input
    bind:this={inputElement}
    {type}
    {placeholder}
    {disabled}
    aria-label={ariaLabel}
    {value}
    oninput={handleInput}
    onchange={handleChange}
    onfocus={() => (isFocused = true)}
    onblur={() => (isFocused = false)}
  />

  {#if clearable && value && !disabled}
    <button type="button" class="clear-button" aria-label="Limpiar campo" onclick={handleClear}>
      <Icon name="close" size={14} />
    </button>
  {/if}
</div>

<style>
  .neu-input-wrapper {
    position: relative;
    display: inline-flex;
    align-items: center;
    width: 100%;
    height: 40px;
    padding: 0 var(--space-3);
    border-radius: var(--radius-control);
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
    box-sizing: border-box;
    transition:
      background-color var(--dur-fast) var(--ease-out),
      border-color var(--dur-fast) var(--ease-out);
  }

  .left-icon-slot {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-muted);
    margin-right: var(--space-2);
    flex-shrink: 0;
  }

  input {
    flex: 1;
    min-width: 0;
    height: 100%;
    border: none;
    outline: none;
    background: transparent;
    color: var(--text-primary);
    font-family: var(--font-sans);
    font-size: var(--fs-md);
    padding: 0;
  }

  input::placeholder {
    color: var(--text-muted);
    opacity: 0.8;
  }

  .clear-button {
    border: none;
    outline: none;
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 24px;
    height: 24px;
    border-radius: var(--radius-round);
    padding: 0;
    margin-left: var(--space-2);
    transition: color var(--dur-fast) var(--ease-out);
  }

  .clear-button:hover {
    color: var(--text-primary);
  }

  .clear-button:focus-visible {
    box-shadow: var(--glow-active);
  }

  /* Focus visible del input reflejado en el wrapper */
  .neu-input-wrapper.is-focused {
    box-shadow: var(--neu-inset), var(--glow-active);
  }

  .neu-input-wrapper.is-disabled {
    cursor: not-allowed;
    opacity: 0.5;
  }

  .neu-input-wrapper.is-disabled input {
    cursor: not-allowed;
  }

  /* High contrast */
  :global([data-contrast='high']) .neu-input-wrapper {
    border: 1px solid var(--border-contrast);
  }

  /* Retro JP: consola de entrada plana */
  :global([data-style='retro-jp']) .neu-input-wrapper {
    box-shadow: none;
    border: var(--control-border);
    border-color: var(--text-secondary);
    background-color: var(--surface-elevated);
    transition: border-color var(--dur-fast) var(--ease-out);
  }
  :global([data-style='retro-jp']) .neu-input-wrapper.is-focused {
    box-shadow: var(--glow-active);
    border-color: var(--brand-magenta);
  }

  /* B&W: campo rectangular con borde wireframe nitido */
  :global([data-style='bw']) .neu-input-wrapper {
    border-radius: 0;
    box-shadow: none;
    border: var(--control-border);
    border-color: var(--text-secondary);
    background-color: transparent;
    transition: none;
  }
  :global([data-style='bw']) .neu-input-wrapper input {
    font-family: var(--font-mono);
  }
  :global([data-style='bw']) .neu-input-wrapper.is-focused {
    box-shadow: var(--glow-active);
    border-color: var(--brand-magenta);
  }
</style>
