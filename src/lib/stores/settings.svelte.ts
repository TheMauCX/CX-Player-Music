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

  get autoCheckUpdates(): boolean {
    return this.settings.autoCheckUpdates ?? true;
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
    this.settings = { ...s, uiStyle: s.uiStyle ?? 'neumorphic' };
    this.applyThemeToDOM();
  }

  async update(partial: Partial<Settings>): Promise<void> {
    const next: Settings = {
      ...this.settings,
      ...partial,
    };
    const saved = await settingsSet(next);
    this.settings = { ...saved, uiStyle: saved.uiStyle ?? 'neumorphic' };
    this.applyThemeToDOM();
  }

  async setUiStyle(uiStyle: UiStyle): Promise<void> {
    await this.update({ uiStyle });
  }

  async toggleUiStyle(): Promise<void> {
    const nextStyle: UiStyle = this.uiStyle === 'neumorphic' ? 'retro-jp' : 'neumorphic';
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
