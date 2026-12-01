import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

// @ts-expect-error fs is provided by node runtime in vitest
import * as fs from 'node:fs';
// @ts-expect-error path is provided by node runtime in vitest
import * as path from 'node:path';

import {
  DEFAULT_SETTINGS,
  settingsGet,
  settingsSet,
  type ThemeMode,
  type UiStyle,
} from './lib/ipc';
import { SettingsStore, settingsStore } from './lib/stores/settings.svelte';

declare const process: { cwd: () => string };

const HASH = String.fromCharCode(35);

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

function getAllSourceFiles(
  dir: string,
  extensions: string[] = ['.svelte', '.ts', '.css'],
): string[] {
  const results: string[] = [];
  const entries = fs.readdirSync(dir, { withFileTypes: true });

  for (const entry of entries) {
    const fullPath = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      results.push(...getAllSourceFiles(fullPath, extensions));
    } else if (entry.isFile() && extensions.some((ext) => entry.name.endsWith(ext))) {
      results.push(fullPath);
    }
  }
  return results;
}

describe('WP28 QA Integral Multi-Tema (Neumorphic + Retro JP)', () => {
  const rootDir = process.cwd();
  const srcDir = path.resolve(rootDir, 'src');
  const tokensPath = path.resolve(srcDir, 'lib/styles/tokens.css');
  const tokensCss = fs.readFileSync(tokensPath, 'utf-8');

  describe('1. Selectores y tokens requeridos en src/lib/styles/tokens.css', () => {
    it('Define todos los selectores de tema, estilo, alto contraste y movimiento reducido', () => {
      const requiredSelectors = [
        "[data-theme='light']",
        "[data-style='retro-jp']",
        "[data-style='retro-jp'][data-theme='light']",
        "[data-contrast='high']",
        "[data-style='retro-jp'][data-contrast='high']",
        '@media (prefers-reduced-motion: reduce)',
      ];

      for (const selector of requiredSelectors) {
        expect(
          tokensCss.includes(selector),
          `tokens.css debe contener el selector obligatorio "${selector}"`,
        ).toBe(true);
      }
    });

    it('Declara los tokens semánticos de Retro JP (§4) en [data-style="retro-jp"]', () => {
      const retroStart = tokensCss.indexOf("[data-style='retro-jp']");
      const retroEnd = tokensCss.indexOf('}', retroStart);
      const retroBlock = tokensCss.slice(retroStart, retroEnd);

      const requiredTokens = [
        '--surface:',
        '--surface-elevated:',
        '--surface-contrast:',
        '--text-on-contrast:',
        '--surface-row-hover:',
        '--surface-row-active:',
        '--surface-overlay:',
        '--text-primary:',
        '--text-secondary:',
        '--text-muted:',
        '--brand-magenta:',
        '--brand-magenta-glow:',
        '--brand-magenta-subtle:',
        '--brand-magenta-ink:',
        '--brand-magenta-soft:',
        '--text-accent:',
        '--retro-cream:',
        '--retro-champagne:',
        '--retro-amber:',
        '--retro-coral:',
        '--retro-taupe:',
        '--divider:',
        '--border-contrast:',
        '--status-danger:',
        '--status-warning:',
        '--shadow-hard:',
        '--control-border:',
        '--neu-raised:',
        '--neu-raised-sm:',
        '--neu-inset:',
        '--glow-active:',
      ];

      for (const token of requiredTokens) {
        expect(
          retroBlock.includes(token),
          `Bloque [data-style='retro-jp'] debe declarar ${token}`,
        ).toBe(true);
      }
    });

    it('Desactiva transiciones y duraciones en @media (prefers-reduced-motion: reduce) incluyendo retro-jp', () => {
      const reducedStart = tokensCss.indexOf('@media (prefers-reduced-motion: reduce)');
      const reducedBlock = tokensCss.slice(reducedStart);

      expect(reducedBlock).toContain("[data-style='retro-jp']");
      expect(reducedBlock).toContain('--dur-press: 0ms');
      expect(reducedBlock).toContain('--dur-fast: 0ms');
      expect(reducedBlock).toContain('--dur-normal: 0ms');
      expect(reducedBlock).toContain('transition-duration: 0ms !important');
    });
  });

  describe('2. Transiciones y persistencia mock de settingsStore (4 combinaciones estilo × tema)', () => {
    beforeEach(async () => {
      await settingsSet({ ...DEFAULT_SETTINGS });
      await settingsStore.load();
    });

    afterEach(async () => {
      vi.unstubAllGlobals();
      await settingsSet({ ...DEFAULT_SETTINGS });
      await settingsStore.load();
    });

    const combinations: ReadonlyArray<{ uiStyle: UiStyle; theme: ThemeMode; label: string }> = [
      { uiStyle: 'neumorphic', theme: 'dark', label: 'Neumorphic Dark' },
      { uiStyle: 'neumorphic', theme: 'light', label: 'Neumorphic Light' },
      { uiStyle: 'retro-jp', theme: 'dark', label: 'Retro JP Dark' },
      { uiStyle: 'retro-jp', theme: 'light', label: 'Retro JP Light' },
    ];

    it('Transiciona, refleja en DOM y persiste las 4 combinaciones posibles de uiStyle y theme', async () => {
      const mockDoc = createMockDocument();
      vi.stubGlobal('document', mockDoc);

      for (const combo of combinations) {
        await settingsStore.setUiStyle(combo.uiStyle);
        await settingsStore.setTheme(combo.theme);

        expect(settingsStore.uiStyle, `${combo.label}: uiStyle en store`).toBe(combo.uiStyle);
        expect(settingsStore.theme, `${combo.label}: theme en store`).toBe(combo.theme);
        expect(
          mockDoc.documentElement.getAttribute('data-style'),
          `${combo.label}: atributo data-style en <html>`,
        ).toBe(combo.uiStyle);
        expect(
          mockDoc.documentElement.getAttribute('data-theme'),
          `${combo.label}: atributo data-theme en <html>`,
        ).toBe(combo.theme);

        // Persistencia mock y recarga en una instancia fresca de SettingsStore
        const persisted = await settingsGet();
        expect(persisted.uiStyle).toBe(combo.uiStyle);
        expect(persisted.theme).toBe(combo.theme);

        const reloaded = new SettingsStore();
        await reloaded.load();
        expect(reloaded.uiStyle).toBe(combo.uiStyle);
        expect(reloaded.theme).toBe(combo.theme);
      }
    });

    it('Coexiste limpiamente con alto contraste (data-contrast="high") en ambos estilos', async () => {
      const mockDoc = createMockDocument();
      vi.stubGlobal('document', mockDoc);

      await settingsStore.setUiStyle('retro-jp');
      await settingsStore.setTheme('light');
      await settingsStore.setHighContrast(true);

      expect(mockDoc.documentElement.getAttribute('data-style')).toBe('retro-jp');
      expect(mockDoc.documentElement.getAttribute('data-theme')).toBe('light');
      expect(mockDoc.documentElement.getAttribute('data-contrast')).toBe('high');

      await settingsStore.toggleUiStyle();
      expect(mockDoc.documentElement.getAttribute('data-style')).toBe('bw');
      expect(mockDoc.documentElement.getAttribute('data-contrast')).toBe('high');

      await settingsStore.toggleUiStyle();
      expect(mockDoc.documentElement.getAttribute('data-style')).toBe('neumorphic');
      expect(mockDoc.documentElement.getAttribute('data-contrast')).toBe('high');

      await settingsStore.setHighContrast(false);
      expect(mockDoc.documentElement.getAttribute('data-contrast')).toBeNull();
    });
  });

  describe("3. Cobertura de :global([data-style='retro-jp']) en componentes base y vistas", () => {
    const requiredShellAndViews = [
      'src/lib/components/TopBar.svelte',
      'src/lib/components/ThemeSwitch.svelte',
      'src/lib/components/Sidebar.svelte',
      'src/lib/components/PlayerBar.svelte',
      'src/views/NowPlayingView.svelte',
      'src/views/MiniPlayerView.svelte',
      'src/views/LibraryView.svelte',
      'src/views/SettingsView.svelte',
      'src/views/Showcase.svelte',
    ];

    const requiredBaseComponents = [
      'src/lib/components/NeuButton.svelte',
      'src/lib/components/NeuIconButton.svelte',
      'src/lib/components/PlayButton.svelte',
      'src/lib/components/NeuSlider.svelte',
      'src/lib/components/NeuToggle.svelte',
      'src/lib/components/NeuInput.svelte',
      'src/lib/components/NeuPanel.svelte',
      'src/lib/components/StarIndicator.svelte',
      'src/lib/components/WaveformSeekbar.svelte',
      'src/lib/components/Toast.svelte',
      'src/lib/components/ContextMenu.svelte',
    ];

    const requiredSecondaryViewsAndDrawers = [
      'src/App.svelte',
      'src/lib/components/VisualizerCanvas.svelte',
      'src/views/AlbumsView.svelte',
      'src/views/ArtistsView.svelte',
      'src/views/FoldersView.svelte',
      'src/lib/components/QueueDrawer.svelte',
      'src/lib/components/TrackInfoDrawer.svelte',
      'src/lib/components/DateFilterBar.svelte',
      'src/lib/components/LyricsPanel.svelte',
      'src/lib/components/ScanProgressBanner.svelte',
      'src/lib/components/OnboardingModal.svelte',
      'src/lib/components/BatchEditModal.svelte',
      'src/lib/components/SmartPlaylistModal.svelte',
    ];

    const retroGlobalRegex = /:global\(\[data-style=['"]retro-jp['"]\]\)/;

    it('Todos los componentes de shell y vistas principales incluyen reglas :global([data-style="retro-jp"])', () => {
      const missing: string[] = [];

      for (const relPath of requiredShellAndViews) {
        const fullPath = path.resolve(rootDir, relPath);
        const content = fs.readFileSync(fullPath, 'utf-8');
        if (!retroGlobalRegex.test(content)) {
          missing.push(relPath);
        }
      }

      expect(missing, 'Vistas/shell sin variante :global([data-style="retro-jp"])').toEqual([]);
    });

    it('Todos los componentes base (WP26) incluyen reglas :global([data-style="retro-jp"])', () => {
      const missing: string[] = [];

      for (const relPath of requiredBaseComponents) {
        const fullPath = path.resolve(rootDir, relPath);
        const content = fs.readFileSync(fullPath, 'utf-8');
        if (!retroGlobalRegex.test(content)) {
          missing.push(relPath);
        }
      }

      expect(missing, 'Componentes base sin variante :global([data-style="retro-jp"])').toEqual([]);
    });

    it('Todas las vistas secundarias, drawers y modales (WP27) incluyen reglas :global([data-style="retro-jp"])', () => {
      const missing: string[] = [];

      for (const relPath of requiredSecondaryViewsAndDrawers) {
        const fullPath = path.resolve(rootDir, relPath);
        const content = fs.readFileSync(fullPath, 'utf-8');
        if (!retroGlobalRegex.test(content)) {
          missing.push(relPath);
        }
      }

      expect(
        missing,
        'Vistas secundarias/drawers sin variante :global([data-style="retro-jp"])',
      ).toEqual([]);
    });
  });

  describe('4. Auditoría estricta de tokens CSS y rendimiento visual', () => {
    const nonTokenSourceFiles = getAllSourceFiles(srcDir).filter((p) => {
      const norm = p.split(path.sep).join('/');
      return !norm.endsWith('tokens.css') && !norm.endsWith('.test.ts');
    });

    it('Cero literales hexadecimales, rgb()/rgba() o hsl()/hsla() fuera de tokens.css', () => {
      const hexRegex = new RegExp(HASH + '[0-9a-fA-F]{3,8}\\b', 'g');
      const rgbRegex = /\brgba?\(\s*\d+/gi;
      const hslRegex = /\bhsla?\(\s*\d+/gi;

      const violations: { file: string; kind: string; matches: string[] }[] = [];

      for (const file of nonTokenSourceFiles) {
        const content = fs.readFileSync(file, 'utf-8');
        const rel = path.relative(rootDir, file).split(path.sep).join('/');

        const hexMatches = content.match(hexRegex);
        if (hexMatches) violations.push({ file: rel, kind: 'hex', matches: hexMatches });

        const rgbMatches = content.match(rgbRegex);
        if (rgbMatches) violations.push({ file: rel, kind: 'rgb/rgba', matches: rgbMatches });

        const hslMatches = content.match(hslRegex);
        if (hslMatches) violations.push({ file: rel, kind: 'hsl/hsla', matches: hslMatches });
      }

      expect(violations, 'Colores literales prohibidos encontrados fuera de tokens.css').toEqual(
        [],
      );
    });

    it('Prohibición absoluta de animar box-shadow en transiciones CSS o @keyframes', () => {
      const cssTargets = getAllSourceFiles(srcDir, ['.svelte', '.css']);
      const transitionBoxShadowRegex = /transition(?:-property)?\s*:[^;{}]*box-shadow[^;{}]*/gi;
      const transitionAllRegex = /transition\s*:\s*all\b/gi;
      const keyframesRegex = /@keyframes\s+[^{]+\{[\s\S]*?\}\s*\}/gi;

      const violations: { file: string; detail: string }[] = [];

      for (const file of cssTargets) {
        const content = fs.readFileSync(file, 'utf-8');
        const rel = path.relative(rootDir, file).split(path.sep).join('/');

        for (const match of content.matchAll(transitionBoxShadowRegex)) {
          violations.push({ file: rel, detail: match[0].replace(/\s+/g, ' ').trim() });
        }

        for (const match of content.matchAll(transitionAllRegex)) {
          violations.push({ file: rel, detail: match[0].trim() });
        }

        for (const match of content.matchAll(keyframesRegex)) {
          if (/box-shadow/i.test(match[0])) {
            violations.push({
              file: rel,
              detail: `@keyframes animando box-shadow: ${match[0].slice(0, 80).replace(/\s+/g, ' ')}`,
            });
          }
        }
      }

      expect(violations, 'Animaciones o transiciones de box-shadow prohibidas').toEqual([]);
    });
  });
});
