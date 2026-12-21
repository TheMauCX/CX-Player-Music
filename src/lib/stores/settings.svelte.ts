/**
 * Store reactivo de configuración de la app (Svelte 5 runes).
 */

import {
  applyUiScale,
  backupExportJson,
  backupImportJson,
  DEFAULT_DOWNLOAD_SETTINGS,
  DEFAULT_DSP_CONFIG,
  DEFAULT_EQ_STATE,
  DEFAULT_SETTINGS,
  DEFAULT_SUBSONIC_SERVER,
  normalizeDownloadSettings,
  pickOpenFile,
  pickSaveFile,
  settingsGet,
  settingsSet,
} from '../ipc';
import type {
  BackupRestoreResult,
  DownloadSettings,
  DspConfig,
  EqState,
  OnlineStreamEngine,
  Settings,
  ThemeMode,
  UiStyle,
  VisualizerMode,
} from '../ipc';

const UI_STYLE_CYCLE: readonly UiStyle[] = ['neumorphic', 'retro-jp', 'bw'];

/**
 * Fusiona los ajustes recibidos con `DEFAULT_SETTINGS` (v3: todos los campos nuevos son
 * opcionales y los objetos anidados `eq`, `dsp` y `subsonicServer` se completan campo a campo).
 */
export function mergeSettings(incoming: Partial<Settings>): Settings {
  return {
    ...DEFAULT_SETTINGS,
    ...incoming,
    uiStyle: incoming.uiStyle ?? 'neumorphic',
    catalogUrl: incoming.catalogUrl ?? null,
    catalogAutoSync: incoming.catalogAutoSync ?? true,
    catalogDestDir: incoming.catalogDestDir ?? null,
    eq: { ...DEFAULT_EQ_STATE, ...incoming.eq, bands: [...(incoming.eq?.bands ?? [])] },
    dsp: { ...DEFAULT_DSP_CONFIG, ...incoming.dsp },
    subsonicServer: { ...DEFAULT_SUBSONIC_SERVER, ...incoming.subsonicServer },
    downloads: normalizeDownloadSettings(incoming.downloads),
  } as Settings;
}

export class SettingsStore {
  settings = $state<Settings>({ ...DEFAULT_SETTINGS });

  /** Última escala enviada al WebView (evita llamadas nativas redundantes). */
  private appliedScale = 1.0;

  get uiStyle(): UiStyle {
    return this.settings.uiStyle ?? 'neumorphic';
  }

  get theme(): ThemeMode {
    return this.settings.theme;
  }

  get highContrast(): boolean {
    return this.settings.highContrast;
  }

  get visualizerMode(): VisualizerMode {
    return this.settings.visualizerMode;
  }

  get maucxHalo(): boolean {
    return this.settings.maucxHalo;
  }

  get closeToTray(): boolean {
    return this.settings.closeToTray;
  }

  get rescanIntervalMinutes(): number {
    return this.settings.rescanIntervalMinutes;
  }

  get uiScale(): number {
    return this.settings.uiScale ?? 1.0;
  }

  get miniPlayerAlwaysOnTop(): boolean {
    return this.settings.miniPlayerAlwaysOnTop ?? true;
  }

  get minimizeToMiniPlayer(): boolean {
    return this.settings.minimizeToMiniPlayer ?? true;
  }

  get openFileFocusNowPlaying(): boolean {
    return this.settings.openFileFocusNowPlaying ?? true;
  }

  get current(): Settings {
    return this.settings;
  }

  get autoCheckUpdates(): boolean {
    return this.settings.autoCheckUpdates ?? true;
  }

  get catalogUrl(): string | null {
    return this.settings.catalogUrl ?? null;
  }

  get catalogAutoSync(): boolean {
    return this.settings.catalogAutoSync ?? true;
  }

  get catalogDestDir(): string | null {
    return this.settings.catalogDestDir ?? null;
  }

  get watchFolders(): boolean {
    return this.settings.watchFolders ?? true;
  }

  get naturalSort(): boolean {
    return this.settings.naturalSort ?? true;
  }

  get perTrackEq(): boolean {
    return this.settings.perTrackEq ?? true;
  }

  get eq(): EqState {
    return this.settings.eq ?? { ...DEFAULT_EQ_STATE };
  }

  get dsp(): DspConfig {
    return this.settings.dsp ?? { ...DEFAULT_DSP_CONFIG };
  }

  get downloads(): DownloadSettings {
    return normalizeDownloadSettings(this.settings.downloads ?? DEFAULT_DOWNLOAD_SETTINGS);
  }

  get animatedCovers(): boolean {
    return this.settings.animatedCovers ?? true;
  }

  get onlineEnabled(): boolean {
    return this.settings.onlineEnabled ?? true;
  }

  get onlineStreamEngine(): OnlineStreamEngine {
    return this.settings.onlineStreamEngine ?? 'innertube';
  }

  async init(): Promise<void> {
    try {
      await this.load();
    } catch {
      this.applyThemeToDOM();
    }
  }

  async load(): Promise<void> {
    const s = await settingsGet();
    this.settings = mergeSettings(s);
    this.applyThemeToDOM();
  }

  /**
   * Refleja en memoria un cambio que el backend ya persistió por otra vía (p. ej. `player_set_eq`
   * y `player_set_dsp` guardan `Settings.eq` / `Settings.dsp`), sin volver a llamar a `settings_set`.
   */
  patchLocal(partial: Partial<Settings>): void {
    this.settings = mergeSettings({ ...this.settings, ...partial });
  }

  async update(partial: Partial<Settings>): Promise<void> {
    const next: Settings = {
      ...this.settings,
      ...partial,
    };
    const saved = await settingsSet(next);
    this.settings = mergeSettings(saved);
    this.applyThemeToDOM();
  }

  async setUiStyle(uiStyle: UiStyle): Promise<void> {
    await this.update({ uiStyle });
  }

  async toggleUiStyle(): Promise<void> {
    const idx = UI_STYLE_CYCLE.indexOf(this.uiStyle);
    const nextStyle: UiStyle = UI_STYLE_CYCLE[(idx + 1) % UI_STYLE_CYCLE.length];
    await this.setUiStyle(nextStyle);
  }

  async setTheme(theme: ThemeMode): Promise<void> {
    await this.update({ theme });
  }

  async toggleTheme(): Promise<void> {
    const nextTheme: ThemeMode = this.theme === 'dark' ? 'light' : 'dark';
    await this.setTheme(nextTheme);
  }

  async setHighContrast(highContrast: boolean): Promise<void> {
    await this.update({ highContrast });
  }

  async setVisualizerMode(visualizerMode: VisualizerMode): Promise<void> {
    await this.update({ visualizerMode });
  }

  async setUiScale(uiScale: number): Promise<void> {
    await this.update({ uiScale });
  }

  async setMiniPlayerAlwaysOnTop(miniPlayerAlwaysOnTop: boolean): Promise<void> {
    await this.update({ miniPlayerAlwaysOnTop });
  }

  async setMinimizeToMiniPlayer(minimizeToMiniPlayer: boolean): Promise<void> {
    await this.update({ minimizeToMiniPlayer });
  }

  async setOpenFileFocusNowPlaying(openFileFocusNowPlaying: boolean): Promise<void> {
    await this.update({ openFileFocusNowPlaying });
  }

  async setAutoCheckUpdates(enabled: boolean): Promise<void> {
    await this.update({ autoCheckUpdates: enabled });
  }

  async setCatalogUrl(catalogUrl: string | null): Promise<void> {
    const trimmed = catalogUrl?.trim() ?? '';
    await this.update({ catalogUrl: trimmed.length > 0 ? trimmed : null });
  }

  async setCatalogAutoSync(catalogAutoSync: boolean): Promise<void> {
    await this.update({ catalogAutoSync });
  }

  async setCatalogDestDir(catalogDestDir: string | null): Promise<void> {
    const trimmed = catalogDestDir?.trim() ?? '';
    await this.update({ catalogDestDir: trimmed.length > 0 ? trimmed : null });
  }

  async setAutoBackupDrive(autoBackupDrive: boolean, backupPath?: string | null): Promise<void> {
    await this.update({
      autoBackupDrive,
      ...(backupPath !== undefined ? { backupPath } : {}),
    });
  }

  async setReplayGain(replaygainEnabled: boolean, replaygainPreampDb?: number): Promise<void> {
    await this.update({
      replaygainEnabled,
      ...(replaygainPreampDb !== undefined ? { replaygainPreampDb } : {}),
    });
  }

  async setAudioDevice(audioDevice: string | null): Promise<void> {
    await this.update({ audioDevice });
  }

  async updateDownloads(partial: Partial<DownloadSettings>): Promise<void> {
    const next = normalizeDownloadSettings({ ...this.downloads, ...partial });
    await this.update({ downloads: next });
  }

  async exportBackup(targetPath?: string): Promise<string | null> {
    const dest =
      targetPath ??
      (await pickSaveFile(undefined, [{ name: 'JSON Backup', extensions: ['json'] }]));
    if (!dest) return null;
    return backupExportJson(dest);
  }

  async importBackup(sourcePath?: string): Promise<BackupRestoreResult | null> {
    const src = sourcePath ?? (await pickOpenFile([{ name: 'JSON Backup', extensions: ['json'] }]));
    if (!src) return null;
    return backupImportJson(src);
  }

  private applyThemeToDOM(): void {
    if (typeof document !== 'undefined') {
      document.documentElement.setAttribute('data-style', this.uiStyle);
      document.documentElement.setAttribute('data-theme', this.settings.theme);
      if (this.settings.highContrast) {
        document.documentElement.setAttribute('data-contrast', 'high');
      } else {
        document.documentElement.removeAttribute('data-contrast');
      }
      const scale = this.settings.uiScale ?? 1.0;
      document.documentElement.style.setProperty('--ui-scale', String(scale));
      if (scale !== this.appliedScale) {
        this.appliedScale = scale;
        void applyUiScale(scale);
      }
      try {
        const surface = getComputedStyle(document.documentElement)
          .getPropertyValue('--surface')
          .trim();
        if (surface) {
          localStorage.setItem('cx-boot-surface', surface);
          document.documentElement.style.backgroundColor = surface;
        }
      } catch {
        // Sin localStorage o sin estilos computados en entorno de pruebas.
      }
    }
  }
}

export const settingsStore = new SettingsStore();
