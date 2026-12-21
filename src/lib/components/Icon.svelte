<script lang="ts">
  export type IconName =
    | 'play'
    | 'pause'
    | 'skip-forward'
    | 'skip-back'
    | 'search'
    | 'close'
    | 'sun'
    | 'moon'
    | 'star'
    | 'volume'
    | 'volume-x'
    | 'sliders'
    | 'contrast'
    | 'music'
    | 'folder'
    | 'cloud'
    | 'heart'
    | 'heart-fill'
    | 'queue'
    | 'gear'
    | 'repeat'
    | 'repeat-one'
    | 'shuffle'
    | 'expand'
    | 'miniplayer'
    | 'check'
    | 'arrow-left'
    | 'arrow-right'
    | 'arrow-up'
    | 'arrow-down'
    | 'sidebar'
    | 'home'
    | 'catalog'
    | 'visualizer'
    | 'dots'
    | 'alert-triangle'
    | 'cloud-off'
    | 'refresh'
    | 'trash'
    | 'plus'
    | 'pencil'
    | 'disc'
    | 'user'
    | 'sparkle'
    | 'tag'
    | 'caret-right'
    | 'caret-down'
    | 'chevron-down'
    | 'download'
    | 'upload'
    | 'export'
    | 'external-link'
    | 'youtube'
    | 'soundcloud'
    | 'spotify'
    | 'bandcamp'
    | 'apple-music';

  interface Props {
    name: IconName;
    size?: number;
    class?: string;
  }

  let { name, size = 20, class: className = '' }: Props = $props();
</script>

<svg
  class="neu-icon {className}"
  width={size}
  height={size}
  viewBox="0 0 256 256"
  fill="none"
  stroke="currentColor"
  stroke-width="16"
  stroke-linecap="round"
  stroke-linejoin="round"
  aria-hidden="true"
>
  {#if name === 'play'}
    <polygon points="74,40 202,128 74,216" fill="currentColor" stroke="none" />
  {:else if name === 'pause'}
    <line x1="200" y1="40" x2="200" y2="216" stroke-width="20" />
    <line x1="56" y1="40" x2="56" y2="216" stroke-width="20" />
  {:else if name === 'skip-forward'}
    <polygon points="64,48 168,128 64,208" fill="currentColor" stroke="none" />
    <line x1="192" y1="48" x2="192" y2="208" stroke-width="20" />
  {:else if name === 'skip-back'}
    <polygon points="192,48 88,128 192,208" fill="currentColor" stroke="none" />
    <line x1="64" y1="48" x2="64" y2="208" stroke-width="20" />
  {:else if name === 'search'}
    <circle cx="112" cy="112" r="80" />
    <line x1="168.5" y1="168.5" x2="224" y2="224" />
  {:else if name === 'close'}
    <line x1="200" y1="56" x2="56" y2="200" />
    <line x1="200" y1="200" x2="56" y2="56" />
  {:else if name === 'sun'}
    <circle cx="128" cy="128" r="60" />
    <line x1="128" y1="24" x2="128" y2="48" />
    <line x1="128" y1="208" x2="128" y2="232" />
    <line x1="24" y1="128" x2="48" y2="128" />
    <line x1="208" y1="128" x2="232" y2="128" />
    <line x1="54.46" y1="54.46" x2="71.43" y2="71.43" />
    <line x1="184.57" y1="184.57" x2="201.54" y2="201.54" />
    <line x1="54.46" y1="201.54" x2="71.43" y2="184.57" />
    <line x1="184.57" y1="71.43" x2="201.54" y2="54.46" />
  {:else if name === 'moon'}
    <path d="M216.48,154.51A96,96,0,1,1,101.49,39.52,80,80,0,0,0,216.48,154.51Z" />
  {:else if name === 'star'}
    <polygon
      points="128,24 156.4,92.6 230,98.2 173.6,146.4 191.2,218 128,179.6 64.8,218 82.4,146.4 26,98.2 99.6,92.6"
    />
  {:else if name === 'volume'}
    <path d="M80,88H40a8,8,0,0,0-8,8v64a8,8,0,0,0,8,8H80l72,56V32Z" fill="currentColor" />
    <path d="M192,106.85a32,32,0,0,1,0,42.3" />
    <path d="M218.67,80a72,72,0,0,1,0,96" />
  {:else if name === 'volume-x'}
    <path d="M80,88H40a8,8,0,0,0-8,8v64a8,8,0,0,0,8,8H80l72,56V32Z" fill="currentColor" />
    <line x1="200" y1="104" x2="232" y2="136" />
    <line x1="232" y1="104" x2="200" y2="136" />
  {:else if name === 'sliders'}
    <line x1="40" y1="128" x2="88" y2="128" />
    <line x1="136" y1="128" x2="216" y2="128" />
    <circle cx="112" cy="128" r="24" />
    <line x1="40" y1="64" x2="168" y2="64" />
    <line x1="216" y1="64" x2="216" y2="64" />
    <circle cx="192" cy="64" r="24" />
    <line x1="40" y1="192" x2="64" y2="192" />
    <line x1="112" y1="192" x2="216" y2="192" />
    <circle cx="88" cy="192" r="24" />
  {:else if name === 'contrast'}
    <circle cx="128" cy="128" r="96" />
    <path d="M128,32a96,96,0,0,1,0,192Z" fill="currentColor" />
  {:else if name === 'music'}
    <circle cx="80" cy="184" r="24" />
    <circle cx="200" cy="168" r="24" />
    <polyline points="200 168 200 48 80 64 80 184" />
    <line x1="80" y1="104" x2="200" y2="88" />
  {:else if name === 'folder'}
    <path
      d="M216,72H130.67L102.93,44.27A8,8,0,0,0,97.27,42H40A16,16,0,0,0,24,58V198a16,16,0,0,0,16,16H216a16,16,0,0,0,16-16V88A16,16,0,0,0,216,72Z"
    />
  {:else if name === 'cloud'}
    <path d="M80,192H160a56,56,0,0,0,11.23-110.88,80,80,0,0,0-142.46,31A48,48,0,0,0,80,192Z" />
  {:else if name === 'heart'}
    <path
      d="M128,216S28,160,28,92A52,52,0,0,1,128,72h0A52,52,0,0,1,228,92C228,160,128,216,128,216Z"
    />
  {:else if name === 'heart-fill'}
    <path
      d="M128,216S28,160,28,92A52,52,0,0,1,128,72h0A52,52,0,0,1,228,92C228,160,128,216,128,216Z"
      fill="currentColor"
      stroke="none"
    />
  {:else if name === 'queue'}
    <line x1="40" y1="64" x2="216" y2="64" />
    <line x1="40" y1="128" x2="216" y2="128" />
    <line x1="40" y1="192" x2="144" y2="192" />
    <circle cx="196" cy="192" r="20" />
  {:else if name === 'gear'}
    <circle cx="128" cy="128" r="40" />
    <path
      d="M128,24V48m0,160v24M48,128H24m208,0H208m-30.06-73.94l-17,17m-65.88,65.88l-17,17m116.88,0l-17-17m-65.88-65.88l-17-17"
    />
  {:else if name === 'repeat'}
    <polyline points="208 80 232 56 208 32" />
    <path d="M28,128A76,76,0,0,1,180,64L232,56" />
    <polyline points="48 176 24 200 48 224" />
    <path d="M228,128A76,76,0,0,1,76,192L24,200" />
  {:else if name === 'repeat-one'}
    <polyline points="208 80 232 56 208 32" />
    <path d="M28,128A76,76,0,0,1,180,64L232,56" />
    <polyline points="48 176 24 200 48 224" />
    <path d="M228,128A76,76,0,0,1,76,192L24,200" />
    <line x1="128" y1="108" x2="128" y2="148" />
    <polyline points="120 116 128 108" />
  {:else if name === 'shuffle'}
    <polyline points="184 48 224 48 224 88" />
    <polyline points="184 208 224 208 224 168" />
    <path d="M40,72h48a40,40,0,0,1,32,16l48,80a40,40,0,0,0,32,16h24" />
    <path d="M40,184h48a40,40,0,0,0,32-16l16-26.67" />
    <path d="M168,88l8-13.33A40,40,0,0,1,208,72h16" />
  {:else if name === 'expand'}
    <polyline points="168 40 216 40 216 88" />
    <line x1="216" y1="40" x2="144" y2="112" />
    <polyline points="88 216 40 216 40 168" />
    <line x1="40" y1="216" x2="112" y2="144" />
  {:else if name === 'miniplayer'}
    <rect x="32" y="56" width="192" height="144" rx="16" />
    <rect x="120" y="120" width="80" height="56" rx="8" fill="currentColor" stroke="none" />
  {:else if name === 'check'}
    <polyline points="48 136 96 184 208 72" />
  {:else if name === 'arrow-left'}
    <line x1="216" y1="128" x2="40" y2="128" />
    <polyline points="112 56 40 128 112 200" />
  {:else if name === 'arrow-up'}
    <line x1="128" y1="216" x2="128" y2="40" />
    <polyline points="56 112 128 40 200 112" />
  {:else if name === 'arrow-down'}
    <line x1="128" y1="40" x2="128" y2="216" />
    <polyline points="56 144 128 216 200 144" />
  {:else if name === 'dots'}
    <circle cx="64" cy="128" r="16" fill="currentColor" stroke="none" />
    <circle cx="128" cy="128" r="16" fill="currentColor" stroke="none" />
    <circle cx="192" cy="128" r="16" fill="currentColor" stroke="none" />
  {:else if name === 'alert-triangle'}
    <path d="M128,40,232,216H24Z" />
    <line x1="128" y1="112" x2="128" y2="152" />
    <circle cx="128" cy="184" r="6" fill="currentColor" stroke="none" />
  {:else if name === 'cloud-off'}
    <path d="M80,192H160a56,56,0,0,0,11.23-110.88,80,80,0,0,0-142.46,31A48,48,0,0,0,80,192Z" />
    <line x1="40" y1="40" x2="216" y2="216" />
  {:else if name === 'refresh'}
    <path d="M176.36,80H224V32" />
    <path d="M79.64,176H32v48" />
    <path d="M192,128A64,64,0,0,1,80,192L32,176" />
    <path d="M64,128A64,64,0,0,1,176,64L224,80" />
  {:else if name === 'trash'}
    <line x1="216" y1="56" x2="40" y2="56" />
    <line x1="104" y1="104" x2="104" y2="168" />
    <line x1="152" y1="104" x2="152" y2="168" />
    <path d="M200,56V208a8,8,0,0,1-8,8H64a8,8,0,0,1-8-8V56" />
    <path d="M168,56V40a16,16,0,0,0-16-16H104A16,16,0,0,0,88,40V56" />
  {:else if name === 'plus'}
    <line x1="128" y1="48" x2="128" y2="208" stroke-width="20" />
    <line x1="48" y1="128" x2="208" y2="128" stroke-width="20" />
  {:else if name === 'pencil'}
    <path d="M128,40l88,88-128,128H40V208Z" />
    <line x1="184" y1="96" x2="144" y2="56" />
  {:else if name === 'disc'}
    <circle cx="128" cy="128" r="96" />
    <circle cx="128" cy="128" r="32" />
    <line x1="128" y1="32" x2="128" y2="56" />
    <line x1="128" y1="200" x2="128" y2="224" />
  {:else if name === 'user'}
    <circle cx="128" cy="96" r="64" />
    <path d="M32,216c0-44.18,43-80,96-80s96,35.82,96,80" />
  {:else if name === 'sparkle'}
    <path d="M128,24L144,96L216,112L144,128L128,200L112,128L40,112L112,96Z" />
  {:else if name === 'tag'}
    <path
      d="M224,128l-80,80a16,16,0,0,1-22.63,0L35.06,121.66A16,16,0,0,1,30.34,110.34V46.34A16,16,0,0,1,46.34,30.34h64a16,16,0,0,1,11.32,4.69L224,105.37A16,16,0,0,1,224,128Z"
    />
    <circle cx="84" cy="84" r="12" fill="currentColor" stroke="none" />
  {:else if name === 'caret-right'}
    <polyline points="96 48 176 128 96 208" />
  {:else if name === 'caret-down'}
    <polyline points="208 96 128 176 48 96" />
  {:else if name === 'chevron-down'}
    <polyline points="48 96 128 176 208 96" />
  {:else if name === 'download'}
    <path d="M80,152l48,48,48-48" />
    <line x1="128" y1="40" x2="128" y2="200" />
    <path d="M216,152v56a8,8,0,0,1-8,8H48a8,8,0,0,1-8-8V152" />
  {:else if name === 'upload'}
    <path d="M80,88l48-48,48,48" />
    <line x1="128" y1="40" x2="128" y2="200" />
    <path d="M216,152v56a8,8,0,0,1-8,8H48a8,8,0,0,1-8-8V152" />
  {:else if name === 'export'}
    <path d="M176,128v72a8,8,0,0,1-8,8H48a8,8,0,0,1-8-8V88a8,8,0,0,1,8-8h72" />
    <polyline points="152 40 216 40 216 104" />
    <line x1="104" y1="152" x2="216" y2="40" />
  {:else if name === 'external-link'}
    <path d="M184,136v64a16,16,0,0,1-16,16H56a16,16,0,0,1-16-16V88A16,16,0,0,1,56,72h64" />
    <polyline points="152 40 216 40 216 104" />
    <line x1="120" y1="136" x2="216" y2="40" />
  {:else if name === 'youtube'}
    <path
      d="M224,78.4C221.6,69.2,214.4,62,205.2,59.6C188.6,55,128,55,128,55S67.4,55,50.8,59.6C41.6,62,34.4,69.2,32,78.4C27.5,95.1,27.5,128,27.5,128S27.5,160.9,32,177.6C34.4,186.8,41.6,194,50.8,196.4C67.4,201,128,201,128,201S188.6,201,205.2,196.4C214.4,194,221.6,186.8,224,177.6C228.5,160.9,228.5,128,228.5,128S228.5,95.1,224,78.4ZM108,159V97L162,128Z"
      fill="currentColor"
      fill-rule="evenodd"
      stroke="none"
    />
  {:else if name === 'soundcloud'}
    <line x1="28" y1="142" x2="28" y2="176" stroke-width="14" />
    <line x1="54" y1="122" x2="54" y2="180" stroke-width="14" />
    <line x1="80" y1="108" x2="80" y2="180" stroke-width="14" />
    <line x1="106" y1="96" x2="106" y2="180" stroke-width="14" />
    <path
      d="M128,186H204A36,36,0,0,0,208,114.2A56,56,0,0,0,128,74Z"
      fill="currentColor"
      stroke="none"
    />
  {:else if name === 'spotify'}
    <circle cx="128" cy="128" r="96" />
    <path d="M70,104Q128,86,186,110" />
    <path d="M82,138Q128,124,174,142" />
    <path d="M94,170Q128,160,162,174" />
  {:else if name === 'bandcamp'}
    <polygon points="24,184 96,72 232,72 160,184" fill="currentColor" stroke="none" />
  {:else if name === 'apple-music'}
    <rect x="32" y="32" width="192" height="192" rx="44" />
    <path d="M104,166V94L168,78V152" stroke-width="16" />
    <circle cx="88" cy="166" r="18" fill="currentColor" stroke="none" />
    <circle cx="152" cy="152" r="18" fill="currentColor" stroke="none" />
  {:else if name === 'arrow-right'}
    <line x1="40" y1="128" x2="216" y2="128" />
    <polyline points="144 56 216 128 144 200" />
  {:else if name === 'sidebar'}
    <rect x="32" y="44" width="192" height="168" rx="16" />
    <line x1="92" y1="44" x2="92" y2="212" />
  {:else if name === 'home'}
    <path d="M40,116L128,40l88,76v92a12,12,0,0,1-12,12H156V152H100v68H52a12,12,0,0,1-12-12Z" />
  {:else if name === 'catalog'}
    <rect x="40" y="40" width="72" height="72" rx="14" />
    <rect x="144" y="40" width="72" height="72" rx="14" />
    <rect x="40" y="144" width="72" height="72" rx="14" />
    <rect x="144" y="144" width="72" height="72" rx="14" />
  {:else if name === 'visualizer'}
    <line x1="48" y1="96" x2="48" y2="160" stroke-width="18" />
    <line x1="88" y1="64" x2="88" y2="192" stroke-width="18" />
    <line x1="128" y1="40" x2="128" y2="216" stroke-width="18" />
    <line x1="168" y1="72" x2="168" y2="184" stroke-width="18" />
    <line x1="208" y1="104" x2="208" y2="152" stroke-width="18" />
  {/if}
</svg>

<style>
  .neu-icon {
    display: inline-block;
    vertical-align: middle;
    flex-shrink: 0;
  }
</style>
