/**
 * Store reactivo de configuración de la app (Svelte 5 runes).
 */

import {
  applyUiScale,
  backupExportJson,
  backupImportJson,
  DEFAULT_SETTINGS,
  pickOpenFile,
  pickSaveFile,
  settingsGet,
  settingsSet,
} from '../ipc';
import type { BackupRestoreResult, Settings, ThemeMode, UiStyle, VisualizerMode } from '../ipc';

const UI_STYLE_CYCLE: readonly UiStyle[] = ['neumorphic', 'retro-jp', 'bw'];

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

  async init(): Promise<void> {
    try {
      await this.load();
    } catch {
      this.applyThemeToDOM();
    }
  }

  async load(): Promise<void> {
    const s = await settingsGet();
    this.settings = {
      ...DEFAULT_SETTINGS,
      ...s,
      uiStyle: s.uiStyle ?? 'neumorphic',
      catalogUrl: s.catalogUrl ?? null,
      catalogAutoSync: s.catalogAutoSync ?? true,
      catalogDestDir: s.catalogDestDir ?? null,
    };
    this.applyThemeToDOM();
  }

  async update(partial: Partial<Settings>): Promise<void> {
    const next: Settings = {
      ...this.settings,
      ...partial,
    };
    const saved = await settingsSet(next);
    this.settings = {
      ...DEFAULT_SETTINGS,
      ...saved,
      uiStyle: saved.uiStyle ?? 'neumorphic',
      catalogUrl: saved.catalogUrl ?? null,
      catalogAutoSync: saved.catalogAutoSync ?? true,
      catalogDestDir: saved.catalogDestDir ?? null,
    };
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
    }
  }
}

export const settingsStore = new SettingsStore();
