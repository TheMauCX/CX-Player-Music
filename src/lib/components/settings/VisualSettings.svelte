<script lang="ts">
  import { settingsStore } from '../../stores';
  import { visualizerPrefs } from '../../visualizer/prefs.svelte';
  import { uiMotionStore } from '../../ui-motion.svelte';
  import NeuPanel from '../NeuPanel.svelte';
  import NeuToggle from '../NeuToggle.svelte';
  import Icon from '../Icon.svelte';

  const settings = $derived(settingsStore.settings);
  const accentIgnored = $derived(settings.uiStyle === 'bw' || settings.highContrast === true);

  let settingsError = $state<string | null>(null);

  function errorText(err: unknown, fallback: string): string {
    if (err && typeof err === 'object' && 'message' in err) {
      const m = (err as { message?: unknown }).message;
      if (typeof m === 'string' && m.length > 0) return m;
    }
    return fallback;
  }

  async function updateSettings(
    partial: Parameters<typeof settingsStore.update>[0],
  ): Promise<void> {
    try {
      await settingsStore.update(partial);
      settingsError = null;
    } catch (err) {
      settingsError = errorText(err, 'No se pudo guardar el ajuste.');
    }
  }
</script>

<section class="settings-section" id="settings-visual" aria-labelledby="settings-visual-title">
  <NeuPanel variant="raised" padding="md">
    <div class="section-title-wrap">
      <Icon name="sparkle" size={20} />
      <h2 class="section-title" id="settings-visual-title">Letras y visual</h2>
    </div>

    <p class="privacy-note">
      Por defecto CX Player no consulta ningún servicio externo. Los dos primeros ajustes envían
      únicamente los datos de la pista o del álbum que buscas (artista, título, álbum, duración);
      nunca datos personales.
    </p>

    <div class="visual-block">
      <h3 class="block-title">Servicios en línea</h3>

      <div class="setting-row">
        <div class="setting-text">
          <span class="setting-name">Descargar letras automáticamente</span>
          <span class="setting-hint">
            Si una pista no tiene letras, las busca en LRCLIB (lrclib.net) con su artista, título,
            álbum y duración. También puedes pedirlas a mano desde el panel de letras.
          </span>
        </div>
        <NeuToggle
          checked={settings.lyricsAutoFetch ?? false}
          ariaLabel="Descargar letras automáticamente desde LRCLIB"
          onchange={(v) => void updateSettings({ lyricsAutoFetch: v })}
        />
      </div>

      <div class="setting-row">
        <div class="setting-text">
          <span class="setting-name">Descargar portadas automáticamente</span>
          <span class="setting-hint">
            Si el álbum no tiene portada, la busca en MusicBrainz (musicbrainz.org) con su nombre y
            artista y descarga la imagen de Cover Art Archive (coverartarchive.org). Máximo una
            consulta por segundo a MusicBrainz.
          </span>
        </div>
        <NeuToggle
          checked={settings.coverAutoFetch ?? false}
          ariaLabel="Descargar portadas automáticamente desde MusicBrainz y Cover Art Archive"
          onchange={(v) => void updateSettings({ coverAutoFetch: v })}
        />
      </div>
    </div>

    <div class="visual-block">
      <h3 class="block-title">Apariencia (sin red)</h3>

      <div class="setting-row">
        <div class="setting-text">
          <span class="setting-name">Colores dinámicos</span>
          <span class="setting-hint">
            Tiñe el acento de la interfaz con el color dominante de la portada. No se aplica en el
            estilo B/N ni con alto contraste{accentIgnored
              ? ' (ahora mismo está activo uno de ellos)'
              : ''}.
          </span>
        </div>
        <NeuToggle
          checked={settings.dynamicColors ?? false}
          ariaLabel="Usar colores dinámicos a partir de la portada"
          onchange={(v) => void updateSettings({ dynamicColors: v })}
        />
      </div>

      <div class="setting-row">
        <div class="setting-text">
          <span class="setting-name">Moodbar</span>
          <span class="setting-hint">
            Dibuja en la barra de progreso la energía de graves, medios y agudos de la pista. Se
            calcula una vez en tu equipo la primera vez que suena y se guarda en la biblioteca.
          </span>
        </div>
        <NeuToggle
          checked={settings.showMoodbar ?? false}
          ariaLabel="Mostrar la moodbar en la barra de progreso"
          onchange={(v) => void updateSettings({ showMoodbar: v })}
        />
      </div>

      <div class="setting-row">
        <div class="setting-text">
          <span class="setting-name">Visualizador: reaccionar a la música</span>
          <span class="setting-hint">
            Anima los visualizadores de escenario (Wired, Retro TV, Trip, Dimension Glitch, Halo,
            Ondas y Barras) al ritmo del espectro FFT en tiempo real.
          </span>
        </div>
        <NeuToggle
          checked={visualizerPrefs.reactToMusic}
          ariaLabel="Visualizador reaccionar a la música"
          onchange={(v) => visualizerPrefs.setReactToMusic(v)}
        />
      </div>

      <div class="setting-row">
        <div class="setting-text">
          <span class="setting-name">Animaciones fluidas de interfaz</span>
          <span class="setting-hint">
            Suaviza las transiciones entre vistas, modos y botones. Desactívalo para priorizar el
            máximo rendimiento.
          </span>
        </div>
        <NeuToggle
          checked={uiMotionStore.enabled}
          ariaLabel="Activar animaciones fluidas de interfaz"
          onchange={(v) => uiMotionStore.setEnabled(v)}
        />
      </div>
    </div>

    {#if settingsError}
      <p class="settings-error" role="alert">{settingsError}</p>
    {/if}
  </NeuPanel>
</section>

<style>
  .settings-section {
    width: 100%;
  }

  .section-title-wrap {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    color: var(--brand-magenta);
  }

  .section-title {
    font-size: var(--fs-md);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
    margin: 0;
  }

  .privacy-note {
    margin: var(--space-3) 0 0;
    font-size: var(--fs-xs);
    line-height: 1.5;
    color: var(--text-secondary);
  }

  .visual-block {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    margin-top: var(--space-5);
    padding-top: var(--space-4);
    border-top: 1px solid var(--divider);
  }

  .block-title {
    margin: 0;
    font-size: var(--fs-xs);
    font-weight: var(--fw-bold);
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--text-secondary);
  }

  .setting-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
    padding: var(--space-2) 0;
    border-bottom: 1px solid var(--divider);
  }

  .setting-row:last-child {
    border-bottom: none;
  }

  .setting-text {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .setting-name {
    font-size: var(--fs-sm);
    font-weight: var(--fw-medium);
    color: var(--text-primary);
  }

  .setting-hint {
    font-size: var(--fs-xs);
    color: var(--text-muted);
    line-height: 1.5;
  }

  .settings-error {
    margin: var(--space-3) 0 0;
    font-size: var(--fs-xs);
    color: var(--status-danger);
  }

  :global([data-style='retro-jp']) .section-title {
    font-family: var(--font-mono);
    font-size: var(--fs-sm);
    text-transform: uppercase;
    letter-spacing: 0.07em;
  }

  :global([data-style='bw']) .section-title-wrap {
    color: var(--text-primary);
  }

  :global([data-style='bw']) .section-title {
    font-family: var(--font-mono);
    font-size: var(--fs-sm);
    font-weight: var(--fw-bold);
    text-transform: uppercase;
    letter-spacing: 0.08em;
  }
</style>
