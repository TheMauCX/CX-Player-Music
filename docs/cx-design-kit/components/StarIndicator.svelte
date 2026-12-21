<script lang="ts">
  interface Props {
    active?: boolean;
    size?: number;
    class?: string;
  }

  let { active = false, size = 20, class: className = '' }: Props = $props();
</script>

<span
  class="star-indicator {className}"
  class:is-active={active}
  style="--star-size: {size}px;"
  aria-hidden="true"
>
  <svg width={size} height={size} viewBox="0 0 24 24" fill="currentColor" class="star-svg">
    <!-- Estrella de 4 puntas de marca CX (vertical alargada) -->
    <path
      d="M12,2 C12.4,8.5 13.5,10.8 21,11.5 C13.5,12.2 12.4,14.5 12,22 C11.6,14.5 10.5,12.2 3,11.5 C10.5,10.8 11.6,8.5 12,2 Z"
    />
  </svg>
</span>

<style>
  .star-indicator {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: var(--star-size);
    height: var(--star-size);
    color: var(--text-muted);
    transition:
      color var(--dur-normal) var(--ease-out),
      filter var(--dur-normal) var(--ease-out),
      transform var(--dur-normal) var(--ease-out);
  }

  .star-svg {
    width: 100%;
    height: 100%;
  }

  /* Destello sutil al activarse */
  .star-indicator.is-active {
    color: var(--brand-magenta);
    filter: drop-shadow(0 0 6px var(--brand-magenta-glow));
    animation: star-pulse var(--dur-normal) var(--ease-out);
  }

  @keyframes star-pulse {
    0% {
      transform: scale(0.85);
      opacity: 0.6;
    }
    50% {
      transform: scale(1.2);
      opacity: 1;
    }
    100% {
      transform: scale(1);
      opacity: 1;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .star-indicator.is-active {
      animation: none !important;
    }
  }

  /* Retro JP: acento terracota con resplandor tecnico nitido */
  :global([data-style='retro-jp']) .star-indicator.is-active {
    color: var(--brand-magenta);
    filter: drop-shadow(0 0 0 var(--brand-magenta));
  }

  /* B&W: estrella afilada monocroma sin resplandor */
  :global([data-style='bw']) .star-indicator {
    color: var(--text-secondary);
  }
  :global([data-style='bw']) .star-indicator.is-active {
    color: var(--brand-magenta);
    filter: none;
    animation: none;
  }
  :global([data-style='bw']) .star-svg {
    stroke-linejoin: miter;
  }
</style>
