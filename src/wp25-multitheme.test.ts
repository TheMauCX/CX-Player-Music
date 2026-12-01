import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { DEFAULT_SETTINGS, settingsGet, settingsSet, type Settings } from './lib/ipc';
import { SettingsStore, settingsStore } from './lib/stores/settings.svelte';

interface MockDocumentElement {
  attributes: Map<string, string>;
  styles: Map<string, string>;
  setAttribute: (name: string, value: string) => void;
  getAttribute: (name: string) => string | null;
  removeAttribute: (name: string) => void;
  style: {
    setProperty: (prop: string, val: string) => void;
    getPropertyValue: (prop: string) => string;
  };
}

function createMockDocument(): { documentElement: MockDocumentElement } {
  const attributes = new Map<string, string>();
  const styles = new Map<string, string>();
  return {
    documentElement: {
      attributes,
      styles,
      setAttribute(name: string, value: string) {
        attributes.set(name, value);
      },
      getAttribute(name: string) {
        return attributes.get(name) ?? null;
      },
      removeAttribute(name: string) {
        attributes.delete(name);
      },
      style: {
        setProperty(prop: string, val: string) {
          styles.set(prop, val);
        },
        getPropertyValue(prop: string) {
          return styles.get(prop) ?? '';
        },
      },
    },
  };
}

describe('WP25 — Arquitectura Multi-Estilo (UiStyle + ThemeMode)', () => {
  beforeEach(async () => {
    await settingsSet({ ...DEFAULT_SETTINGS });
    await settingsStore.load();
  });

  afterEach(async () => {
    vi.unstubAllGlobals();
    await settingsSet({ ...DEFAULT_SETTINGS });
  });

  it('usa neumorphic como uiStyle por defecto y respalda ajustes legados sin uiStyle', async () => {
    expect(DEFAULT_SETTINGS.uiStyle).toBe('neumorphic');
    expect(settingsStore.uiStyle).toBe('neumorphic');

    // Simula un objeto de ajustes legado sin el campo `uiStyle`
    const legacySettings: Settings = {
      theme: 'light',
      highContrast: false,
      closeToTray: true,
      maucxHalo: true,
      visualizerMode: 'bars',
      rescanIntervalMinutes: 30,
    };
    const saved = await settingsSet(legacySettings);
    expect(saved.uiStyle).toBe('neumorphic');

    const freshStore = new SettingsStore();
    await freshStore.load();
    expect(freshStore.uiStyle).toBe('neumorphic');
    expect(freshStore.theme).toBe('light');
  });

  it('cicla y persiste entre neumorphic, retro-jp y bw', async () => {
    expect(settingsStore.uiStyle).toBe('neumorphic');

    await settingsStore.toggleUiStyle();
    expect(settingsStore.uiStyle).toBe('retro-jp');
    expect((await settingsGet()).uiStyle).toBe('retro-jp');

    await settingsStore.toggleUiStyle();
    expect(settingsStore.uiStyle).toBe('bw');
    expect((await settingsGet()).uiStyle).toBe('bw');

    await settingsStore.toggleUiStyle();
    expect(settingsStore.uiStyle).toBe('neumorphic');
    expect((await settingsGet()).uiStyle).toBe('neumorphic');

    await settingsStore.setUiStyle('bw');
    expect(settingsStore.uiStyle).toBe('bw');
    expect((await settingsGet()).uiStyle).toBe('bw');
  });

  it('mantiene dark/light como eje independiente dentro de cada estilo (neumorphic, retro-jp y bw)', async () => {
    // 1. Neumorphic: dark -> light
    await settingsStore.setUiStyle('neumorphic');
    await settingsStore.setTheme('dark');
    expect(settingsStore.uiStyle).toBe('neumorphic');
    expect(settingsStore.theme).toBe('dark');

    await settingsStore.toggleTheme();
    expect(settingsStore.uiStyle).toBe('neumorphic');
    expect(settingsStore.theme).toBe('light');

    // 2. Cambiar a Retro JP conserva polaridad light
    await settingsStore.setUiStyle('retro-jp');
    expect(settingsStore.uiStyle).toBe('retro-jp');
    expect(settingsStore.theme).toBe('light');

    // 3. Retro JP: light -> dark -> light
    await settingsStore.setTheme('dark');
    expect(settingsStore.uiStyle).toBe('retro-jp');
    expect(settingsStore.theme).toBe('dark');

    await settingsStore.toggleTheme();
    expect(settingsStore.uiStyle).toBe('retro-jp');
    expect(settingsStore.theme).toBe('light');

    // 4. Cambiar a B&W conserva polaridad light y permite alternar dark/light
    await settingsStore.setUiStyle('bw');
    expect(settingsStore.uiStyle).toBe('bw');
    expect(settingsStore.theme).toBe('light');

    await settingsStore.setTheme('dark');
    expect(settingsStore.uiStyle).toBe('bw');
    expect(settingsStore.theme).toBe('dark');
    expect((await settingsGet()).uiStyle).toBe('bw');
    expect((await settingsGet()).theme).toBe('dark');

    await settingsStore.toggleTheme();
    expect(settingsStore.uiStyle).toBe('bw');
    expect(settingsStore.theme).toBe('light');
    expect((await settingsGet()).uiStyle).toBe('bw');
    expect((await settingsGet()).theme).toBe('light');

    // 5. Volver a Neumorphic conserva polaridad light y persiste ambos ejes
    await settingsStore.setUiStyle('neumorphic');
    const persisted = await settingsGet();
    expect(persisted.uiStyle).toBe('neumorphic');
    expect(persisted.theme).toBe('light');
  });

  it('actualiza data-style y data-theme en document.documentElement cuando document está disponible', async () => {
    const mockDoc = createMockDocument();
    vi.stubGlobal('document', mockDoc);

    const store = new SettingsStore();
    await store.init();
    expect(mockDoc.documentElement.getAttribute('data-style')).toBe('neumorphic');
    expect(mockDoc.documentElement.getAttribute('data-theme')).toBe('dark');

    // Cambiar a Retro JP Dark
    await store.setUiStyle('retro-jp');
    expect(mockDoc.documentElement.getAttribute('data-style')).toBe('retro-jp');
    expect(mockDoc.documentElement.getAttribute('data-theme')).toBe('dark');

    // Cambiar a Retro JP Light
    await store.setTheme('light');
    expect(mockDoc.documentElement.getAttribute('data-style')).toBe('retro-jp');
    expect(mockDoc.documentElement.getAttribute('data-theme')).toBe('light');

    // Alternar estilo -> B&W Light
    await store.toggleUiStyle();
    expect(mockDoc.documentElement.getAttribute('data-style')).toBe('bw');
    expect(mockDoc.documentElement.getAttribute('data-theme')).toBe('light');

    // Alternar tema -> B&W Dark
    await store.toggleTheme();
    expect(mockDoc.documentElement.getAttribute('data-style')).toBe('bw');
    expect(mockDoc.documentElement.getAttribute('data-theme')).toBe('dark');

    // Alternar estilo -> Neumorphic Dark
    await store.toggleUiStyle();
    expect(mockDoc.documentElement.getAttribute('data-style')).toBe('neumorphic');
    expect(mockDoc.documentElement.getAttribute('data-theme')).toBe('dark');

    // Alternar tema -> Neumorphic Light
    await store.toggleTheme();
    expect(mockDoc.documentElement.getAttribute('data-style')).toBe('neumorphic');
    expect(mockDoc.documentElement.getAttribute('data-theme')).toBe('light');
  });
});
