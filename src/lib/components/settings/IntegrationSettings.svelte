<script lang="ts">
  import {
    DEFAULT_SHORTCUTS,
    SHORTCUT_ACTIONS,
    SHORTCUT_ACTION_LABELS,
    acceleratorFromKeyEvent,
    findAcceleratorConflict,
    formatAccelerator,
    isScrobbleUnavailable,
    listenScrobbleStatus,
    listenSubsonicStatus,
    normalizeSubsonicConfig,
    openExternalUrl,
    scrobbleBeginAuth,
    scrobbleConnect,
    scrobbleDisconnect,
    scrobbleStatus,
    shortcutsStatus,
    subsonicServerSet,
    subsonicServerStatus,
    subsonicStatusText,
    validateSubsonicConfig,
    withShortcutBinding,
  } from '../../ipc';
  import type {
    ScrobbleService,
    ScrobbleStatus,
    Settings,
    ShortcutAction,
    ShortcutStatus,
    SubsonicServerConfig,
    SubsonicServerStatus,
  } from '../../ipc/types';
  import { settingsStore } from '../../stores';
  import NeuPanel from '../NeuPanel.svelte';
  import NeuButton from '../NeuButton.svelte';
  import NeuInput from '../NeuInput.svelte';
  import NeuToggle from '../NeuToggle.svelte';
  import Icon from '../Icon.svelte';

  const settings = $derived(settingsStore.settings);

  function errorText(err: unknown, fallback: string): string {
    if (err && typeof err === 'object' && 'message' in err) {
      const m = (err as { message?: unknown }).message;
      if (typeof m === 'string' && m.length > 0) return m;
    }
    return fallback;
  }

  let settingsError = $state<string | null>(null);

  async function updateSettings(partial: Partial<Settings>): Promise<void> {
    try {
      await settingsStore.update(partial);
      settingsError = null;
    } catch (err) {
      settingsError = errorText(err, 'No se pudo guardar el ajuste.');
    }
  }

  // --- Atajos globales ---------------------------------------------------
  const shortcutsEnabled = $derived(settings.globalShortcutsEnabled ?? false);
  const bindings = $derived(settings.globalShortcuts ?? [...DEFAULT_SHORTCUTS]);

  let shortcutStatuses = $state<ShortcutStatus[]>([]);
  let capturing = $state<ShortcutAction | null>(null);
  let captureHint = $state<string | null>(null);
  let captureEl = $state<HTMLButtonElement | null>(null);

  async function refreshShortcuts(): Promise<void> {
    try {
      shortcutStatuses = await shortcutsStatus();
    } catch (err) {
      settingsError = errorText(err, 'No se pudo consultar el estado de los atajos.');
    }
  }

  async function toggleShortcuts(enabled: boolean): Promise<void> {
    await updateSettings({ globalShortcutsEnabled: enabled });
    await refreshShortcuts();
  }

  async function saveBindings(action: ShortcutAction, accelerator: string | null): Promise<void> {
    await updateSettings({ globalShortcuts: withShortcutBinding(bindings, action, accelerator) });
    await refreshShortcuts();
  }

  function bindingFor(action: ShortcutAction): string | null {
    return bindings.find((b) => b.action === action)?.accelerator ?? null;
  }

  function statusFor(action: ShortcutAction): ShortcutStatus | undefined {
    return shortcutStatuses.find((s) => s.action === action);
  }

  function shortcutStateText(action: ShortcutAction): string {
    if (bindingFor(action) === null) return 'Sin asignar';
    if (!shortcutsEnabled) return 'Inactivo';
    const status = statusFor(action);
    if (!status) return 'Comprobando…';
    if (status.registered) return 'Registrado';
    return status.error ?? 'No registrado';
  }

  function shortcutIsError(action: ShortcutAction): boolean {
    if (!shortcutsEnabled || bindingFor(action) === null) return false;
    const status = statusFor(action);
    return status !== undefined && !status.registered;
  }

  function startCapture(action: ShortcutAction): void {
    capturing = action;
    captureHint = null;
  }

  function cancelCapture(): void {
    capturing = null;
    captureHint = null;
  }

  $effect(() => {
    if (capturing !== null) captureEl?.focus();
  });

  function onCaptureKeydown(e: KeyboardEvent): void {
    if (capturing === null) return;
    e.preventDefault();
    e.stopPropagation();
    const noModifier = !e.ctrlKey && !e.altKey && !e.shiftKey && !e.metaKey;
    if (e.key === 'Escape') {
      cancelCapture();
      return;
    }
    if (noModifier && (e.key === 'Backspace' || e.key === 'Delete')) {
      const action = capturing;
      cancelCapture();
      void saveBindings(action, null);
      return;
    }
    if (['Control', 'Alt', 'Shift', 'Meta'].includes(e.key)) return;
    const accelerator = acceleratorFromKeyEvent(e);
    if (accelerator === null) {
      captureHint = 'Usa al menos un modificador (Ctrl, Alt, Shift) y una tecla válida.';
      return;
    }
    const conflict = findAcceleratorConflict(bindings, capturing, accelerator);
    if (conflict !== null) {
      captureHint = `Ya la usa «${SHORTCUT_ACTION_LABELS[conflict]}».`;
      return;
    }
    const action = capturing;
    cancelCapture();
    void saveBindings(action, accelerator);
  }

  async function resetShortcuts(): Promise<void> {
    await updateSettings({ globalShortcuts: DEFAULT_SHORTCUTS.map((b) => ({ ...b })) });
    await refreshShortcuts();
  }

  // --- Scrobbling ----------------------------------------------------------
  let scrobbleStatuses = $state<ScrobbleStatus[]>([]);
  let lbToken = $state('');
  let busy = $state<ScrobbleService | null>(null);
  let lastfmAuthStarted = $state(false);
  let scrobbleErrors = $state<Partial<Record<ScrobbleService, string>>>({});

  const lb = $derived(scrobbleStatuses.find((s) => s.service === 'listenbrainz'));
  const lf = $derived(scrobbleStatuses.find((s) => s.service === 'lastfm'));
  const lastfmUnavailable = $derived(isScrobbleUnavailable(lf));

  function upsertStatus(status: ScrobbleStatus): void {
    const rest = scrobbleStatuses.filter((s) => s.service !== status.service);
    scrobbleStatuses = [...rest, status];
  }

  async function refreshScrobble(): Promise<void> {
    try {
      scrobbleStatuses = await scrobbleStatus();
    } catch (err) {
      settingsError = errorText(err, 'No se pudo consultar el estado del scrobbling.');
    }
  }

  function setScrobbleError(service: ScrobbleService, message: string | null): void {
    const next = { ...scrobbleErrors };
    if (message === null) delete next[service];
    else next[service] = message;
    scrobbleErrors = next;
  }

  function enabledFlag(service: ScrobbleService): Partial<Settings> {
    return service === 'listenbrainz' ? { scrobbleListenbrainz: true } : { scrobbleLastfm: true };
  }

  function disabledFlag(service: ScrobbleService): Partial<Settings> {
    return service === 'listenbrainz' ? { scrobbleListenbrainz: false } : { scrobbleLastfm: false };
  }

  async function connectListenbrainz(): Promise<void> {
    busy = 'listenbrainz';
    setScrobbleError('listenbrainz', null);
    try {
      const status = await scrobbleConnect('listenbrainz', lbToken);
      lbToken = '';
      upsertStatus(status);
      await updateSettings(enabledFlag('listenbrainz'));
      await refreshScrobble();
    } catch (err) {
      setScrobbleError('listenbrainz', errorText(err, 'No se pudo conectar con ListenBrainz.'));
    } finally {
      busy = null;
    }
  }

  async function startLastfm(): Promise<void> {
    busy = 'lastfm';
    setScrobbleError('lastfm', null);
    try {
      const start = await scrobbleBeginAuth('lastfm');
      if (start.authUrl) await openExternalUrl(start.authUrl);
      lastfmAuthStarted = true;
    } catch (err) {
      setScrobbleError('lastfm', errorText(err, 'No se pudo iniciar la autorización de Last.fm.'));
    } finally {
      busy = null;
    }
  }

  async function finishLastfm(): Promise<void> {
    busy = 'lastfm';
    setScrobbleError('lastfm', null);
    try {
      const status = await scrobbleConnect('lastfm');
      lastfmAuthStarted = false;
      upsertStatus(status);
      await updateSettings(enabledFlag('lastfm'));
      await refreshScrobble();
    } catch (err) {
      setScrobbleError('lastfm', errorText(err, 'No se pudo completar la conexión con Last.fm.'));
    } finally {
      busy = null;
    }
  }

  async function disconnect(service: ScrobbleService): Promise<void> {
    busy = service;
    setScrobbleError(service, null);
    try {
      const status = await scrobbleDisconnect(service);
      upsertStatus(status);
      await updateSettings(disabledFlag(service));
      await refreshScrobble();
    } catch (err) {
      setScrobbleError(service, errorText(err, 'No se pudo desconectar la cuenta.'));
    } finally {
      busy = null;
    }
  }

  async function toggleScrobble(service: ScrobbleService, enabled: boolean): Promise<void> {
    await updateSettings(enabled ? enabledFlag(service) : disabledFlag(service));
    await refreshScrobble();
  }

  function pendingText(status: ScrobbleStatus | undefined): string {
    const n = status?.pending ?? 0;
    return n === 1 ? '1 envío pendiente' : `${n} envíos pendientes`;
  }

  // --- Servidor Subsonic -----------------------------------------------------
  const savedSubsonic = $derived(normalizeSubsonicConfig(settings.subsonicServer));

  let subsonicStatus = $state<SubsonicServerStatus | null>(null);
  let subsonicPort = $state('');
  let subsonicUser = $state('');
  let subsonicLan = $state(false);
  let subsonicPassword = $state('');
  let subsonicDirty = $state(false);
  let subsonicBusy = $state(false);
  let subsonicError = $state<string | null>(null);
  let subsonicSaved = $state(false);

  // Copia los valores guardados al formulario mientras no haya cambios sin guardar.
  $effect(() => {
    const saved = savedSubsonic;
    if (subsonicDirty) return;
    subsonicPort = String(saved.port);
    subsonicUser = saved.username;
    subsonicLan = saved.bindLan;
  });

  function markSubsonicDirty(): void {
    subsonicDirty = true;
    subsonicSaved = false;
  }

  function draftSubsonic(enabled: boolean): SubsonicServerConfig {
    return {
      enabled,
      port: Number(subsonicPort.trim()),
      bindLan: subsonicLan,
      username: subsonicUser.trim(),
    };
  }

  async function refreshSubsonic(): Promise<void> {
    try {
      subsonicStatus = await subsonicServerStatus();
    } catch (err) {
      subsonicError = errorText(err, 'No se pudo consultar el servidor Subsonic.');
    }
  }

  async function saveSubsonic(enabled: boolean): Promise<void> {
    const config = draftSubsonic(enabled);
    const invalid = validateSubsonicConfig(config);
    if (invalid !== null) {
      subsonicError = invalid;
      return;
    }
    subsonicBusy = true;
    subsonicError = null;
    subsonicSaved = false;
    try {
      const password = subsonicPassword.length > 0 ? subsonicPassword : null;
      subsonicStatus = await subsonicServerSet(config, password);
      // La contraseña nunca vuelve a mostrarse.
      subsonicPassword = '';
      subsonicDirty = false;
      subsonicSaved = true;
      // El backend actualizó `Settings.subsonicServer`: resincroniza el store.
      await settingsStore.load();
    } catch (err) {
      subsonicError = errorText(err, 'No se pudo aplicar la configuración del servidor.');
    } finally {
      subsonicBusy = false;
    }
  }

  // --- Carga inicial y eventos ------------------------------------------------
  $effect(() => {
    let disposed = false;
    let unlisten: (() => void) | null = null;
    let unlistenSubsonic: (() => void) | null = null;
    void refreshShortcuts();
    void refreshScrobble();
    void refreshSubsonic();
    void listenScrobbleStatus((status) => upsertStatus(status)).then((fn) => {
      if (disposed) fn();
      else unlisten = fn;
    });
    void listenSubsonicStatus((status) => (subsonicStatus = status)).then((fn) => {
      if (disposed) fn();
      else unlistenSubsonic = fn;
    });
    return () => {
      disposed = true;
      unlisten?.();
      unlistenSubsonic?.();
    };
  });
</script>

<section
  class="settings-section"
  id="settings-integrations"
  aria-labelledby="settings-integrations-title"
>
  <NeuPanel variant="raised" padding="md">
    <div class="section-title-wrap">
      <Icon name="cloud" size={20} />
      <h2 class="section-title" id="settings-integrations-title">Integraciones</h2>
    </div>

    <p class="setting-hint intro">
      Todo está desactivado por defecto. Nada sale de tu equipo hasta que conectes un servicio y lo
      actives aquí.
    </p>

    <!-- Atajos globales -->
    <div class="int-block">
      <h3 class="block-title">Atajos globales</h3>

      <div class="setting-row">
        <div class="setting-text">
          <span class="setting-name">Activar atajos globales</span>
          <span class="setting-hint">
            Controla la reproducción desde cualquier aplicación. Usa Ctrl, Alt, Shift o Super
            (Windows) junto con una tecla. No envía ningún dato fuera del equipo.
          </span>
        </div>
        <NeuToggle
          checked={shortcutsEnabled}
          ariaLabel="Activar atajos globales de teclado"
          onchange={(v) => void toggleShortcuts(v)}
        />
      </div>

      <ul class="shortcut-list">
        {#each SHORTCUT_ACTIONS as action (action)}
          {@const accelerator = bindingFor(action)}
          <li class="shortcut-row">
            <span class="setting-name">{SHORTCUT_ACTION_LABELS[action]}</span>
            <div class="shortcut-controls">
              {#if capturing === action}
                <button
                  type="button"
                  class="key-capture"
                  bind:this={captureEl}
                  onkeydown={onCaptureKeydown}
                  onblur={cancelCapture}
                  aria-label={`Pulsa la nueva combinación para ${SHORTCUT_ACTION_LABELS[action]}`}
                >
                  Pulsa la combinación… (Esc cancela, Supr quita)
                </button>
              {:else}
                <span class="key-badge" class:is-empty={accelerator === null}>
                  {accelerator === null ? '—' : formatAccelerator(accelerator)}
                </span>
                <button
                  type="button"
                  class="mini-link"
                  onclick={() => startCapture(action)}
                  aria-label={`Cambiar el atajo de ${SHORTCUT_ACTION_LABELS[action]}`}
                >
                  {accelerator === null ? 'Asignar' : 'Cambiar'}
                </button>
              {/if}
              <span class="shortcut-state" class:is-error={shortcutIsError(action)}>
                {shortcutStateText(action)}
              </span>
            </div>
          </li>
        {/each}
      </ul>

      {#if captureHint}
        <div class="status-error" role="alert">
          <Icon name="alert-triangle" size={14} />
          <span>{captureHint}</span>
        </div>
      {/if}

      <div class="actions-row">
        <NeuButton size="sm" onclick={() => void resetShortcuts()} ariaLabel="Restablecer atajos">
          <Icon name="refresh" size={14} />
          <span>Restablecer atajos</span>
        </NeuButton>
      </div>
    </div>

    <!-- Scrobbling -->
    <div class="int-block">
      <h3 class="block-title">Scrobbling</h3>
      <p class="setting-hint">
        Envía a cada servicio el artista, el título, el álbum, la duración y la hora de cada
        escucha. Si no hay conexión, los envíos se guardan en tu equipo y se reintentan después. Tu
        token o sesión se guarda en el almacén de credenciales de Windows, nunca en la base de
        datos.
      </p>

      <!-- ListenBrainz -->
      <div class="service-card">
        <div class="setting-row">
          <div class="setting-text">
            <span class="setting-name">ListenBrainz</span>
            <span class="setting-hint">
              {#if lb?.connected}
                Conectado como {lb.username ?? 'usuario'} · {pendingText(lb)}
              {:else}
                Pega tu token de usuario (listenbrainz.org/settings).
              {/if}
            </span>
          </div>
          <NeuToggle
            checked={lb?.enabled ?? false}
            disabled={!lb?.connected}
            ariaLabel="Enviar escuchas a ListenBrainz"
            onchange={(v) => void toggleScrobble('listenbrainz', v)}
          />
        </div>

        {#if lb?.connected}
          <div class="actions-row">
            <NeuButton
              size="sm"
              disabled={busy === 'listenbrainz'}
              onclick={() => void disconnect('listenbrainz')}
              ariaLabel="Desconectar ListenBrainz"
            >
              <span>Desconectar</span>
            </NeuButton>
          </div>
        {:else}
          <div class="connect-row">
            <div class="connect-input">
              <NeuInput
                type="password"
                bind:value={lbToken}
                placeholder="Token de ListenBrainz"
                ariaLabel="Token de ListenBrainz"
              />
            </div>
            <NeuButton
              size="sm"
              variant="accent"
              disabled={busy === 'listenbrainz' || lbToken.trim().length === 0}
              onclick={() => void connectListenbrainz()}
              ariaLabel="Conectar ListenBrainz"
            >
              <span>Conectar</span>
            </NeuButton>
          </div>
        {/if}

        {#if scrobbleErrors.listenbrainz}
          <div class="status-error" role="alert">
            <Icon name="alert-triangle" size={14} />
            <span>{scrobbleErrors.listenbrainz}</span>
          </div>
        {:else if lb?.lastError}
          <div class="status-error" role="status">
            <Icon name="alert-triangle" size={14} />
            <span>Último error: {lb.lastError}</span>
          </div>
        {/if}
      </div>

      <!-- Last.fm -->
      <div class="service-card">
        <div class="setting-row">
          <div class="setting-text">
            <span class="setting-name">Last.fm</span>
            <span class="setting-hint">
              {#if lastfmUnavailable}
                No disponible en esta compilación: falta la clave de la aplicación de Last.fm.
              {:else if lf?.connected}
                Conectado como {lf.username ?? 'usuario'} · {pendingText(lf)}
              {:else if lastfmAuthStarted}
                Autoriza CX Player en la página de Last.fm que se abrió y vuelve aquí.
              {:else}
                Se abre la página de Last.fm para autorizar la aplicación.
              {/if}
            </span>
          </div>
          <NeuToggle
            checked={lf?.enabled ?? false}
            disabled={lastfmUnavailable || !lf?.connected}
            ariaLabel="Enviar escuchas a Last.fm"
            onchange={(v) => void toggleScrobble('lastfm', v)}
          />
        </div>

        {#if !lastfmUnavailable}
          <div class="actions-row">
            {#if lf?.connected}
              <NeuButton
                size="sm"
                disabled={busy === 'lastfm'}
                onclick={() => void disconnect('lastfm')}
                ariaLabel="Desconectar Last.fm"
              >
                <span>Desconectar</span>
              </NeuButton>
            {:else if lastfmAuthStarted}
              <NeuButton
                size="sm"
                variant="accent"
                disabled={busy === 'lastfm'}
                onclick={() => void finishLastfm()}
                ariaLabel="Ya he autorizado en Last.fm"
              >
                <Icon name="check" size={14} />
                <span>Ya he autorizado</span>
              </NeuButton>
              <NeuButton
                size="sm"
                disabled={busy === 'lastfm'}
                onclick={() => (lastfmAuthStarted = false)}
                ariaLabel="Cancelar la autorización de Last.fm"
              >
                <span>Cancelar</span>
              </NeuButton>
            {:else}
              <NeuButton
                size="sm"
                variant="accent"
                disabled={busy === 'lastfm'}
                onclick={() => void startLastfm()}
                ariaLabel="Conectar Last.fm"
              >
                <span>Conectar</span>
              </NeuButton>
            {/if}
          </div>
        {/if}

        {#if scrobbleErrors.lastfm}
          <div class="status-error" role="alert">
            <Icon name="alert-triangle" size={14} />
            <span>{scrobbleErrors.lastfm}</span>
          </div>
        {:else if lf?.lastError && !lastfmUnavailable}
          <div class="status-error" role="status">
            <Icon name="alert-triangle" size={14} />
            <span>Último error: {lf.lastError}</span>
          </div>
        {/if}
      </div>
    </div>

    <!-- Discord -->
    <div class="int-block">
      <h3 class="block-title">Discord</h3>
      <div class="setting-row">
        <div class="setting-text">
          <span class="setting-name">Mostrar lo que escucho en Discord</span>
          <span class="setting-hint">
            Muestra el título, el artista y el tiempo restante de la pista mientras suena y lo quita
            al pausar o detener. Los datos se envían solo a la aplicación de Discord de este equipo
            (que los muestra según tu privacidad); CX Player no se conecta a Internet para esto.
            Requiere que Discord esté abierto y una compilación con identificador de aplicación de
            Discord; si falta, el ajuste no tiene efecto.
          </span>
        </div>
        <NeuToggle
          checked={settings.discordRpc ?? false}
          ariaLabel="Mostrar la pista actual en Discord"
          onchange={(v) => void updateSettings({ discordRpc: v })}
        />
      </div>
    </div>

    <!-- Servidor Subsonic -->
    <div class="int-block">
      <h3 class="block-title">Servidor Subsonic</h3>
      <p class="setting-hint">
        Comparte tu biblioteca en solo lectura con aplicaciones compatibles con Subsonic (Feishin,
        Symfonium, el futuro CX Player móvil…). Está apagado por defecto y, mientras lo esté, no se
        abre ningún puerto. La contraseña se guarda en el almacén de credenciales de Windows y no
        vuelve a mostrarse.
      </p>

      <div class="setting-row">
        <div class="setting-text">
          <span class="setting-name">Activar servidor</span>
          <span class="setting-hint" role="status">
            {subsonicStatusText(subsonicStatus)}
          </span>
        </div>
        <NeuToggle
          checked={savedSubsonic.enabled}
          disabled={subsonicBusy}
          ariaLabel="Activar el servidor Subsonic"
          onchange={(v) => void saveSubsonic(v)}
        />
      </div>

      {#if subsonicStatus?.running && subsonicStatus.address}
        <div class="service-card">
          <span class="setting-name">Dirección para conectarse</span>
          <span class="address" aria-label="Dirección del servidor Subsonic">
            {subsonicStatus.address}
          </span>
          <span class="setting-hint">
            Usuario «{savedSubsonic.username}» y la contraseña que definiste. La conexión no va
            cifrada (HTTP): úsala solo en redes de confianza.
          </span>
        </div>
      {/if}

      <div class="subsonic-grid">
        <label class="field">
          <span class="setting-name">Puerto</span>
          <NeuInput
            bind:value={subsonicPort}
            type="number"
            placeholder="4533"
            ariaLabel="Puerto del servidor Subsonic"
            disabled={subsonicBusy}
            oninput={markSubsonicDirty}
          />
        </label>
        <label class="field">
          <span class="setting-name">Usuario</span>
          <NeuInput
            bind:value={subsonicUser}
            placeholder="cx"
            ariaLabel="Usuario del servidor Subsonic"
            disabled={subsonicBusy}
            oninput={markSubsonicDirty}
          />
        </label>
        <label class="field">
          <span class="setting-name">Contraseña</span>
          <NeuInput
            bind:value={subsonicPassword}
            type="password"
            placeholder="Nueva contraseña (vacío = mantener)"
            ariaLabel="Contraseña del servidor Subsonic"
            disabled={subsonicBusy}
            oninput={markSubsonicDirty}
          />
        </label>
      </div>

      <div class="setting-row">
        <div class="setting-text">
          <span class="setting-name">Permitir conexiones de la red local</span>
          <span class="setting-hint">
            Desactivado, solo este equipo puede conectarse (127.0.0.1). Activado, cualquier
            dispositivo de tu red puede intentarlo: usa una contraseña robusta. Windows puede pedir
            permiso en el firewall la primera vez.
          </span>
        </div>
        <NeuToggle
          checked={subsonicLan}
          disabled={subsonicBusy}
          ariaLabel="Permitir conexiones de la red local al servidor Subsonic"
          onchange={(v) => {
            subsonicLan = v;
            markSubsonicDirty();
          }}
        />
      </div>

      {#if subsonicLan && !savedSubsonic.bindLan}
        <div class="status-warning" role="note">
          <Icon name="alert-triangle" size={14} />
          <span>
            Al guardar, Windows puede mostrar un aviso del firewall: permite el acceso solo en redes
            privadas.
          </span>
        </div>
      {/if}

      <div class="actions-row">
        <NeuButton
          size="sm"
          variant="accent"
          disabled={subsonicBusy || !subsonicDirty}
          onclick={() => void saveSubsonic(savedSubsonic.enabled)}
          ariaLabel="Guardar la configuración del servidor Subsonic"
        >
          <Icon name="check" size={14} />
          <span>Guardar</span>
        </NeuButton>
        {#if subsonicSaved}
          <span class="setting-hint" role="status">Configuración guardada.</span>
        {/if}
      </div>

      {#if subsonicError}
        <div class="status-error" role="alert">
          <Icon name="alert-triangle" size={14} />
          <span>{subsonicError}</span>
        </div>
      {:else if subsonicStatus?.error}
        <div class="status-error" role="status">
          <Icon name="alert-triangle" size={14} />
          <span>{subsonicStatus.error}</span>
        </div>
      {/if}
    </div>

    {#if settingsError}
      <div class="status-error" role="alert">
        <Icon name="alert-triangle" size={14} />
        <span>{settingsError}</span>
      </div>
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

  .intro {
    margin: var(--space-3) 0 0;
  }

  .int-block {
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
    margin: 0;
  }

  .shortcut-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
  }

  .shortcut-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
    padding: var(--space-2) 0;
    border-bottom: 1px solid var(--divider);
  }

  .shortcut-row:last-child {
    border-bottom: none;
  }

  .shortcut-controls {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    flex-wrap: wrap;
    justify-content: flex-end;
  }

  .key-badge {
    font-family: var(--font-mono);
    font-size: var(--fs-xs);
    padding: var(--space-1) var(--space-2);
    border-radius: var(--radius-sm);
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
    color: var(--text-primary);
    white-space: nowrap;
  }

  .key-badge.is-empty {
    color: var(--text-muted);
  }

  .key-capture {
    font-family: var(--font-mono);
    font-size: var(--fs-xs);
    padding: var(--space-1) var(--space-3);
    border: none;
    outline: none;
    border-radius: var(--radius-sm);
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
    color: var(--text-accent);
    cursor: text;
  }

  .key-capture:focus-visible {
    box-shadow: var(--glow-active);
  }

  .mini-link {
    border: none;
    outline: none;
    background: transparent;
    color: var(--text-accent);
    font-size: var(--fs-xs);
    cursor: pointer;
    padding: var(--space-1);
    border-radius: var(--radius-sm);
  }

  .mini-link:hover {
    color: var(--text-primary);
  }

  .mini-link:focus-visible {
    box-shadow: var(--glow-active);
  }

  .shortcut-state {
    font-size: var(--fs-xs);
    color: var(--text-muted);
    min-width: 72px;
    text-align: right;
  }

  .shortcut-state.is-error {
    color: var(--status-danger);
  }

  .service-card {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    padding: var(--space-3);
    border-radius: var(--radius-control);
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
  }

  .connect-row {
    display: flex;
    align-items: center;
    gap: var(--space-3);
  }

  .connect-input {
    flex: 1;
    min-width: 0;
  }

  .actions-row {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    flex-wrap: wrap;
  }

  .status-error {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    font-size: var(--fs-xs);
    color: var(--status-danger);
  }

  .subsonic-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(160px, 1fr));
    gap: var(--space-3);
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    min-width: 0;
  }

  .address {
    font-family: var(--font-mono);
    font-size: var(--fs-sm);
    color: var(--text-accent);
    user-select: all;
    word-break: break-all;
  }

  .status-warning {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    font-size: var(--fs-xs);
    color: var(--status-warning);
  }

  :global([data-contrast='high']) .service-card {
    border: 1px solid var(--border-contrast);
  }

  :global([data-style='retro-jp']) .section-title {
    font-family: var(--font-mono);
    font-size: var(--fs-sm);
    text-transform: uppercase;
    letter-spacing: 0.07em;
  }

  :global([data-style='retro-jp']) .block-title {
    font-family: var(--font-mono);
    color: var(--retro-champagne);
  }

  :global([data-style='retro-jp']) .service-card,
  :global([data-style='retro-jp']) .key-badge,
  :global([data-style='retro-jp']) .key-capture {
    box-shadow: none;
    border: 1.5px solid var(--text-secondary);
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

  :global([data-style='bw']) .block-title {
    font-family: var(--font-mono);
    color: var(--text-primary);
  }

  :global([data-style='bw']) .service-card,
  :global([data-style='bw']) .key-badge,
  :global([data-style='bw']) .key-capture {
    box-shadow: none;
    border: 1px solid var(--divider);
    border-radius: 0;
  }

  @media (max-width: 720px) {
    .setting-row,
    .shortcut-row {
      flex-direction: column;
      align-items: flex-start;
    }

    .shortcut-controls {
      justify-content: flex-start;
    }

    .connect-row {
      flex-direction: column;
      align-items: stretch;
    }
  }
</style>
