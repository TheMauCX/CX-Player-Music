<script lang="ts">
  import NeuButton from '../lib/components/NeuButton.svelte';
  import NeuIconButton from '../lib/components/NeuIconButton.svelte';
  import PlayButton from '../lib/components/PlayButton.svelte';
  import NeuSlider from '../lib/components/NeuSlider.svelte';
  import NeuToggle from '../lib/components/NeuToggle.svelte';
  import NeuInput from '../lib/components/NeuInput.svelte';
  import NeuPanel from '../lib/components/NeuPanel.svelte';
  import StarIndicator from '../lib/components/StarIndicator.svelte';
  import ThemeSwitch from '../lib/components/ThemeSwitch.svelte';
  import Icon from '../lib/components/Icon.svelte';

  // Estados interactivos para el showcase
  let isPlaying = $state(false);
  let playbackProgress = $state(0.35);
  let volume = $state(75);
  let searchValue = $state('');
  let toggleStateA = $state(true);
  let toggleStateB = $state(false);
  let iconActiveA = $state(true);
  let iconActiveB = $state(false);
  let highContrast = $state(false);
  let favoriteActive = $state(true);

  // Toggle de contraste reforzado
  function toggleContrast() {
    highContrast = !highContrast;
    if (highContrast) {
      document.documentElement.dataset.contrast = 'high';
    } else {
      delete document.documentElement.dataset.contrast;
    }
  }

  // Previsualización rápida de estilo visual (data-style)
  let previewStyle = $state<'neumorphic' | 'retro-jp' | 'bw'>(
    document.documentElement.dataset.style === 'retro-jp'
      ? 'retro-jp'
      : document.documentElement.dataset.style === 'bw'
        ? 'bw'
        : 'neumorphic',
  );

  function selectStyle(style: 'neumorphic' | 'retro-jp' | 'bw') {
    previewStyle = style;
    document.documentElement.dataset.style = style;
  }

  const styleMatrix = [
    { style: 'neumorphic', theme: 'dark', label: 'Neumorfismo · Oscuro' },
    { style: 'neumorphic', theme: 'light', label: 'Neumorfismo · Claro' },
    { style: 'retro-jp', theme: 'dark', label: 'Retro JP · Oscuro' },
    { style: 'retro-jp', theme: 'light', label: 'Retro JP · Claro' },
    { style: 'bw', theme: 'dark', label: 'B&W · Oscuro' },
    { style: 'bw', theme: 'light', label: 'B&W · Claro' },
  ] as const;

  // Toggle play/pause
  function handlePlayClick() {
    isPlaying = !isPlaying;
  }
</script>

<div class="showcase-layout">
  <!-- Cabecera principal -->
  <header class="showcase-header">
    <div class="brand-block">
      <img
        src="/assets/brand/logo-mark.png"
        alt="CX Player Logo"
        class="showcase-logo"
        width="56"
        height="56"
      />
      <div>
        <h1 class="brand-title">CX Player</h1>
        <p class="brand-subtitle">Showcase de Componentes Neumórficos</p>
      </div>
    </div>

    <div class="header-controls">
      <NeuButton
        variant={highContrast ? 'accent' : 'default'}
        size="sm"
        onclick={toggleContrast}
        ariaLabel="Alternar alto contraste"
      >
        <Icon name="contrast" size={14} />
        <span>Alto Contraste: {highContrast ? 'ON' : 'OFF'}</span>
      </NeuButton>
      <div class="style-picker" role="group" aria-label="Estilo visual">
        <NeuButton
          size="sm"
          variant={previewStyle === 'neumorphic' ? 'accent' : 'default'}
          onclick={() => selectStyle('neumorphic')}
          ariaLabel="Estilo Neumorfismo"
        >
          Neumorfismo
        </NeuButton>
        <NeuButton
          size="sm"
          variant={previewStyle === 'retro-jp' ? 'accent' : 'default'}
          onclick={() => selectStyle('retro-jp')}
          ariaLabel="Estilo Retro JP"
        >
          Retro JP
        </NeuButton>
        <NeuButton
          size="sm"
          variant={previewStyle === 'bw' ? 'accent' : 'default'}
          onclick={() => selectStyle('bw')}
          ariaLabel="Estilo B&W"
        >
          B&amp;W
        </NeuButton>
      </div>
      <ThemeSwitch />
    </div>
  </header>

  <main class="showcase-grid">
    <!-- 0. Matriz de estilos: Neumorfismo / Retro JP en Oscuro y Claro -->
    <section class="showcase-section style-matrix-section">
      <h2 class="section-title">Matriz de estilos</h2>
      <div class="style-matrix">
        {#each styleMatrix as cell (cell.label)}
          <div
            class="style-cell"
            data-style={cell.style}
            data-theme={cell.theme}
            data-testid="style-cell"
          >
            <h3 class="cell-title">{cell.label}</h3>
            <div class="demo-row">
              <NeuButton>Default</NeuButton>
              <NeuButton variant="accent">Accent</NeuButton>
              <NeuIconButton ariaLabel="Favorito" active>
                <Icon name="star" size={16} />
              </NeuIconButton>
              <PlayButton size={56} progress={0.6} playing ariaLabel="Reproducir muestra" />
            </div>
            <div class="demo-row">
              <NeuSlider value={60} ariaLabel="Muestra de deslizador" />
            </div>
            <div class="demo-row">
              <NeuToggle checked ariaLabel="Muestra de interruptor" />
              <NeuInput placeholder="Buscar…" ariaLabel="Muestra de entrada" />
            </div>
            <div class="retro-blocks">
              <span class="block-obsidian">Obsidiana</span>
              <span class="block-cream">Crema</span>
              <span class="block-capsule">Cápsula</span>
            </div>
            {#if cell.style === 'bw'}
              <div class="bw-glyphs" data-testid="bw-sample">
                <span class="bw-glyph-invert">&gt;&gt; late</span>
                <span class="bw-glyph-frame">◆ again</span>
                <span class="bw-glyph-frame">09:12:35</span>
              </div>
            {/if}
          </div>
        {/each}
      </div>
    </section>
    <!-- 1. Botones principales (NeuButton) -->
    <section class="showcase-section">
      <NeuPanel variant="raised" padding="md">
        <h2 class="section-title">NeuButton</h2>
        <p class="section-desc">
          Elevación <code>raised</code> que transiciona a <code>inset</code> mediante
          pseudo-elementos y <code>opacity</code> (sin animar sombras).
        </p>

        <div class="demo-row">
          <NeuButton variant="default">Default</NeuButton>
          <NeuButton variant="accent">
            <Icon name="star" size={14} />
            <span>Accent</span>
          </NeuButton>
          <NeuButton variant="ghost">Ghost</NeuButton>
          <NeuButton disabled>Disabled</NeuButton>
        </div>

        <div class="demo-subgroup">
          <span class="subgroup-label">Tamaños:</span>
          <div class="demo-row">
            <NeuButton size="sm">Pequeño (sm)</NeuButton>
            <NeuButton size="md">Medio (md)</NeuButton>
            <NeuButton size="lg">Grande (lg)</NeuButton>
          </div>
        </div>
      </NeuPanel>
    </section>

    <!-- 2. Botones circulares de icono (NeuIconButton) -->
    <section class="showcase-section">
      <NeuPanel variant="raised" padding="md">
        <h2 class="section-title">NeuIconButton</h2>
        <p class="section-desc">
          Botones circulares (<code>--radius-round</code>) con doble codificación para estado activo
          (<code>inset</code> + <code>--brand-magenta</code>).
        </p>

        <div class="demo-row">
          <NeuIconButton
            ariaLabel="Favorito activo"
            active={iconActiveA}
            onclick={() => (iconActiveA = !iconActiveA)}
          >
            <Icon name="star" size={18} />
          </NeuIconButton>

          <NeuIconButton
            ariaLabel="Ecualizador"
            active={iconActiveB}
            onclick={() => (iconActiveB = !iconActiveB)}
          >
            <Icon name="sliders" size={18} />
          </NeuIconButton>

          <NeuIconButton ariaLabel="Pista anterior">
            <Icon name="skip-back" size={18} />
          </NeuIconButton>

          <NeuIconButton ariaLabel="Pista siguiente">
            <Icon name="skip-forward" size={18} />
          </NeuIconButton>

          <NeuIconButton ariaLabel="Deshabilitado" disabled>
            <Icon name="moon" size={18} />
          </NeuIconButton>
        </div>

        <div class="demo-subgroup">
          <span class="subgroup-label">Tamaños:</span>
          <div class="demo-row">
            <NeuIconButton ariaLabel="Icono pequeño" size="sm">
              <Icon name="star" size={14} />
            </NeuIconButton>
            <NeuIconButton ariaLabel="Icono mediano" size="md">
              <Icon name="star" size={18} />
            </NeuIconButton>
            <NeuIconButton ariaLabel="Icono grande" size="lg">
              <Icon name="star" size={22} />
            </NeuIconButton>
          </div>
        </div>
      </NeuPanel>
    </section>

    <!-- 3. Controles de Reproducción y Deslizadores -->
    <section class="showcase-section">
      <NeuPanel variant="raised" padding="md">
        <h2 class="section-title">PlayButton & NeuSlider</h2>
        <p class="section-desc">
          Botón protagonista con anillo exterior SVG y slider con pista <code>inset</code>
          y thumb tipo "ojo".
        </p>

        <div class="player-demo-container">
          <div class="play-center">
            <PlayButton
              playing={isPlaying}
              progress={playbackProgress}
              size={72}
              onclick={handlePlayClick}
            />
            <div class="play-meta">
              <span class="status-badge" class:active={isPlaying}>
                {isPlaying ? 'Reproduciendo' : 'En pausa'}
              </span>
              <span class="tabular-time">01:18 / 03:42</span>
            </div>
          </div>

          <div class="slider-group">
            <div class="slider-item">
              <div class="slider-header">
                <span class="slider-label">Progreso de pista</span>
                <span class="tabular-number">
                  {Math.round(playbackProgress * 100)}%
                </span>
              </div>
              <NeuSlider
                min={0}
                max={1}
                step={0.01}
                value={playbackProgress}
                ariaLabel="Progreso de reproducción"
                oninput={(val) => (playbackProgress = val)}
              />
            </div>

            <div class="slider-item">
              <div class="slider-header">
                <span class="slider-label">Volumen</span>
                <span class="tabular-number">{volume}%</span>
              </div>
              <NeuSlider
                min={0}
                max={100}
                step={1}
                value={volume}
                ariaLabel="Volumen principal"
                oninput={(val) => (volume = val)}
              />
            </div>

            <div class="slider-item">
              <div class="slider-header">
                <span class="slider-label">Deshabilitado</span>
                <span class="tabular-number">40%</span>
              </div>
              <NeuSlider min={0} max={100} value={40} disabled ariaLabel="Slider deshabilitado" />
            </div>
          </div>
        </div>
      </NeuPanel>
    </section>

    <!-- 4. Entradas y Conmutadores (NeuInput & NeuToggle) -->
    <section class="showcase-section">
      <NeuPanel variant="raised" padding="md">
        <h2 class="section-title">NeuInput & NeuToggle</h2>
        <p class="section-desc">
          Campo <code>inset</code> con búsqueda y limpiar, más interruptores con relieve y estado codificado.
        </p>

        <div class="form-grid">
          <div class="input-demo">
            <label class="field-label" for="search-input">Buscar música</label>
            <NeuInput
              bind:value={searchValue}
              placeholder="Buscar artista, álbum o pista..."
              clearable
              ariaLabel="Buscar música"
            >
              <Icon name="search" size={16} />
            </NeuInput>
          </div>

          <div class="input-demo">
            <label class="field-label" for="disabled-input">Campo inactivo</label>
            <NeuInput value="Texto no editable" disabled ariaLabel="Campo inactivo">
              <Icon name="search" size={16} />
            </NeuInput>
          </div>

          <div class="toggle-demo-row">
            <div class="toggle-unit">
              <NeuToggle bind:checked={toggleStateA} ariaLabel="Normalización de volumen" />
              <span class="toggle-text">Normalización ReplayGain</span>
            </div>

            <div class="toggle-unit">
              <NeuToggle bind:checked={toggleStateB} ariaLabel="Salida bit-perfect exclusiva" />
              <span class="toggle-text">Salida bit-perfect exclusiva</span>
            </div>

            <div class="toggle-unit">
              <NeuToggle checked={false} disabled ariaLabel="Deshabilitado" />
              <span class="toggle-text is-muted">Opción no disponible</span>
            </div>
          </div>
        </div>
      </NeuPanel>
    </section>

    <!-- 5. Paneles y Elevaciones (NeuPanel) -->
    <section class="showcase-section">
      <NeuPanel variant="raised" padding="md">
        <h2 class="section-title">NeuPanel — 3 Niveles de Elevación</h2>
        <p class="section-desc">
          Contenedores con radio <code>--radius-panel</code> (20px) en variantes
          <code>raised</code>, <code>inset</code> y <code>flat</code>.
        </p>

        <div class="panels-grid">
          <NeuPanel variant="raised" padding="sm" class="sample-panel">
            <div class="panel-content">
              <span class="panel-tag">raised</span>
              <p>Elevación flotante estándar sobre la superficie.</p>
            </div>
          </NeuPanel>

          <NeuPanel variant="inset" padding="sm" class="sample-panel">
            <div class="panel-content">
              <span class="panel-tag">inset</span>
              <p>Cavidad excavada en la superficie para zonas receptoras.</p>
            </div>
          </NeuPanel>

          <NeuPanel variant="flat" padding="sm" class="sample-panel is-bordered">
            <div class="panel-content">
              <span class="panel-tag">flat</span>
              <p>Superficie plana sin sombras para filas y elementos densos.</p>
            </div>
          </NeuPanel>
        </div>
      </NeuPanel>
    </section>

    <!-- 6. Tipografía Tabular y Filas de Lista (Regla inquebrantable #2 y #5) -->
    <section class="showcase-section">
      <NeuPanel variant="raised" padding="md">
        <div class="section-header-flex">
          <div>
            <h2 class="section-title">Filas Planas y Números Tabulares</h2>
            <p class="section-desc">
              Filas sin sombras (<code>--neu-flat</code>) con hover plano, pista activa con
              <code>StarIndicator</code> y números tabulares monoespaciados.
            </p>
          </div>
          <button
            type="button"
            class="star-toggle-btn"
            onclick={() => (favoriteActive = !favoriteActive)}
            aria-label="Alternar estrella de pista"
          >
            <StarIndicator active={favoriteActive} size={24} />
          </button>
        </div>

        <div class="tracklist-container">
          <div class="tracklist-row is-active">
            <span class="track-col-star">
              <StarIndicator active={true} size={16} />
            </span>
            <span class="track-col-num tabular-number">01</span>
            <div class="track-col-info">
              <span class="track-title">Cosmic Journey</span>
              <span class="track-artist">MauCX</span>
            </div>
            <span class="track-col-badge">FLAC 24/96</span>
            <span class="track-col-duration tabular-number">03:42</span>
          </div>

          <div class="tracklist-row">
            <span class="track-col-star">
              <StarIndicator active={false} size={16} />
            </span>
            <span class="track-col-num tabular-number">02</span>
            <div class="track-col-info">
              <span class="track-title">Neumorphic Dreams</span>
              <span class="track-artist">MauCX</span>
            </div>
            <span class="track-col-badge">WAV 16/44.1</span>
            <span class="track-col-duration tabular-number">04:15</span>
          </div>

          <div class="tracklist-row">
            <span class="track-col-star">
              <StarIndicator active={false} size={16} />
            </span>
            <span class="track-col-num tabular-number">03</span>
            <div class="track-col-info">
              <span class="track-title">Midnight Resonance</span>
              <span class="track-artist">MauCX</span>
            </div>
            <span class="track-col-badge">MP3 320k</span>
            <span class="track-col-duration tabular-number">02:58</span>
          </div>
        </div>
      </NeuPanel>
    </section>
  </main>
</div>

<style>
  .showcase-layout {
    min-height: 100vh;
    padding: var(--space-5) var(--space-6);
    background-color: var(--surface);
    color: var(--text-primary);
    box-sizing: border-box;
    font-family: var(--font-sans);
  }

  /* Header */
  .showcase-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding-bottom: var(--space-5);
    border-bottom: 1px solid var(--divider);
    margin-bottom: var(--space-6);
    flex-wrap: wrap;
    gap: var(--space-4);
  }

  .brand-block {
    display: flex;
    align-items: center;
    gap: var(--space-4);
  }

  .showcase-logo {
    display: block;
    flex-shrink: 0;
  }

  .brand-title {
    margin: 0;
    font-size: var(--fs-2xl);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
    line-height: 1.1;
  }

  .brand-subtitle {
    margin: var(--space-1) 0 0 0;
    font-size: var(--fs-sm);
    color: var(--text-secondary);
  }

  .header-controls {
    display: flex;
    align-items: center;
    gap: var(--space-3);
  }

  /* Grid principal */
  .showcase-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(420px, 1fr));
    gap: var(--space-5);
  }

  .showcase-section {
    display: flex;
    flex-direction: column;
  }

  .section-title {
    margin: 0 0 var(--space-1) 0;
    font-size: var(--fs-lg);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
  }

  .section-desc {
    margin: 0 0 var(--space-4) 0;
    font-size: var(--fs-sm);
    color: var(--text-secondary);
    line-height: 1.4;
  }

  code {
    font-family: var(--font-mono);
    font-size: var(--fs-xs);
    color: var(--text-accent);
  }

  .demo-row {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: var(--space-3);
  }

  .demo-subgroup {
    margin-top: var(--space-4);
    padding-top: var(--space-3);
    border-top: 1px solid var(--divider);
  }

  .subgroup-label {
    display: block;
    font-size: var(--fs-xs);
    color: var(--text-muted);
    margin-bottom: var(--space-2);
  }

  /* Player demo */
  .player-demo-container {
    display: flex;
    flex-direction: column;
    gap: var(--space-5);
  }

  .play-center {
    display: flex;
    align-items: center;
    gap: var(--space-4);
  }

  .play-meta {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }

  .status-badge {
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
    color: var(--text-muted);
  }

  .status-badge.active {
    color: var(--brand-magenta);
  }

  .tabular-time {
    font-family: var(--font-mono);
    font-size: var(--fs-md);
    font-weight: var(--fw-bold);
    font-variant-numeric: tabular-nums;
    color: var(--text-primary);
  }

  .slider-group {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .slider-item {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }

  .slider-header {
    display: flex;
    justify-content: space-between;
    align-items: center;
  }

  .slider-label {
    font-size: var(--fs-xs);
    color: var(--text-secondary);
  }

  .tabular-number {
    font-family: var(--font-mono);
    font-size: var(--fs-xs);
    font-variant-numeric: tabular-nums;
    color: var(--text-secondary);
  }

  /* Form controls demo */
  .form-grid {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
  }

  .input-demo {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }

  .field-label {
    font-size: var(--fs-xs);
    color: var(--text-secondary);
  }

  .toggle-demo-row {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    margin-top: var(--space-2);
  }

  .toggle-unit {
    display: flex;
    align-items: center;
    gap: var(--space-3);
  }

  .toggle-text {
    font-size: var(--fs-sm);
    color: var(--text-primary);
  }

  .toggle-text.is-muted {
    color: var(--text-muted);
  }

  /* Panels grid */
  .panels-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(110px, 1fr));
    gap: var(--space-3);
  }

  .panel-content {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .panel-tag {
    display: inline-block;
    font-family: var(--font-mono);
    font-size: var(--fs-xs);
    color: var(--text-accent);
    font-weight: var(--fw-bold);
  }

  .panel-content p {
    margin: 0;
    font-size: var(--fs-xs);
    color: var(--text-secondary);
    line-height: 1.3;
  }

  :global(.sample-panel.is-bordered) {
    border: 1px dashed var(--divider);
  }

  /* Tracklist */
  .section-header-flex {
    display: flex;
    justify-content: space-between;
    align-items: flex-start;
  }

  .star-toggle-btn {
    border: none;
    outline: none;
    background: transparent;
    cursor: pointer;
    padding: var(--space-1);
    border-radius: var(--radius-round);
  }

  .star-toggle-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  .tracklist-container {
    display: flex;
    flex-direction: column;
    gap: 2px;
    margin-top: var(--space-2);
  }

  .tracklist-row {
    display: flex;
    align-items: center;
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-sm);
    background-color: var(--surface);
    box-shadow: var(--neu-flat);
    transition: background-color var(--dur-fast) var(--ease-out);
    user-select: none;
  }

  .tracklist-row:hover:not(.is-active) {
    background-color: var(--surface-row-hover);
  }

  .tracklist-row.is-active {
    background-color: var(--surface-row-active);
  }

  .track-col-star {
    width: 24px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }

  .track-col-num {
    width: 32px;
    font-size: var(--fs-xs);
    color: var(--text-muted);
  }

  .track-col-info {
    flex: 1;
    display: flex;
    flex-direction: column;
  }

  .track-title {
    font-size: var(--fs-sm);
    font-weight: var(--fw-medium);
    color: var(--text-primary);
  }

  .track-artist {
    font-size: var(--fs-xs);
    color: var(--text-secondary);
  }

  .track-col-badge {
    font-family: var(--font-mono);
    font-size: var(--fs-xs);
    color: var(--text-muted);
    margin-right: var(--space-4);
  }

  .track-col-duration {
    font-size: var(--fs-xs);
    color: var(--text-secondary);
  }
  .style-picker {
    display: inline-flex;
    gap: var(--space-2);
  }

  .style-matrix {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(300px, 1fr));
    gap: var(--space-4);
  }

  .style-cell {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    padding: var(--space-4);
    border-radius: var(--radius-panel);
    background-color: var(--surface);
    color: var(--text-primary);
  }

  .cell-title {
    margin: 0;
    font-size: var(--fs-sm);
    font-weight: var(--fw-bold);
    color: var(--text-accent);
  }

  .retro-blocks {
    display: flex;
    gap: var(--space-2);
    flex-wrap: wrap;
    font-size: var(--fs-xs);
    font-weight: var(--fw-bold);
  }

  .retro-blocks span {
    padding: var(--space-2) var(--space-4);
    border: var(--control-border);
  }

  .block-obsidian {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border-radius: var(--radius-sm);
  }

  .block-cream {
    background-color: var(--surface-elevated);
    color: var(--text-primary);
    border-radius: var(--radius-sm);
  }

  .block-capsule {
    background-color: var(--brand-magenta);
    color: var(--surface);
    border-radius: 999px;
  }

  /* Retro JP: identidad arquitectónica del showcase */
  :global([data-style='retro-jp']) .showcase-header {
    border-bottom: var(--border-retro);
  }

  :global([data-style='retro-jp']) .brand-title {
    letter-spacing: 0.04em;
    text-transform: uppercase;
  }

  :global([data-style='retro-jp']) .tracklist-row {
    box-shadow: var(--neu-flat);
    border: 1px solid transparent;
  }

  :global([data-style='retro-jp']) .tracklist-row.is-active {
    border-color: var(--brand-magenta);
  }

  :global([data-style='retro-jp']) .track-col-badge {
    border: 1px solid var(--divider);
    padding: 2px var(--space-2);
    border-radius: var(--radius-control);
    color: var(--text-secondary);
  }

  /* B&W: muestra editorial brutalista */
  .bw-glyphs {
    display: flex;
    gap: var(--space-2);
    flex-wrap: wrap;
    font-family: var(--font-mono);
    font-size: var(--fs-xs);
    font-weight: var(--fw-bold);
    text-transform: uppercase;
    letter-spacing: 0.08em;
  }

  .bw-glyphs span {
    padding: var(--space-1) var(--space-3);
    border: 1px solid var(--divider);
    border-radius: 0;
  }

  .bw-glyph-invert {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border-color: var(--surface-contrast);
  }

  .bw-glyph-frame {
    color: var(--text-primary);
  }

  :global([data-style='bw']) .showcase-header {
    border-bottom: 1px solid var(--text-primary);
  }

  :global([data-style='bw']) .brand-title,
  .style-cell[data-style='bw'] .cell-title {
    font-family: var(--font-display);
    font-size: 28px;
    font-weight: 800;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    line-height: 1.1;
    -webkit-text-stroke: var(--outline-stroke-width, 1.15px) var(--text-primary);
    -webkit-text-fill-color: transparent;
    color: transparent;
  }

  :global([data-style='bw'][data-contrast='high']) .brand-title,
  :global([data-contrast='high']) .style-cell[data-style='bw'] .cell-title {
    -webkit-text-stroke: 0px transparent;
    -webkit-text-fill-color: var(--text-primary);
    color: var(--text-primary);
  }

  :global([data-style='bw']) .tracklist-row {
    box-shadow: var(--neu-flat);
    border: 1px solid transparent;
  }

  :global([data-style='bw']) .tracklist-row.is-active {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
  }

  :global([data-style='bw']) .track-col-badge {
    border: 1px solid var(--divider);
    padding: 2px var(--space-2);
    border-radius: var(--radius-control);
  }

  :global([data-style='bw']) .style-cell {
    border: 1px solid var(--divider);
  }
</style>
