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

describe('WP34 QA Integral Multi-Tema B&W (6 Modos: Neumorphic + Retro JP + B&W)', () => {
  const rootDir = process.cwd();
  const srcDir = path.resolve(rootDir, 'src');
  const tokensPath = path.resolve(srcDir, 'lib/styles/tokens.css');
  const tokensCss = fs.readFileSync(tokensPath, 'utf-8');

  describe('1. Selectores y tokens B&W (§5) en src/lib/styles/tokens.css', () => {
    it('Define todos los selectores obligatorios de B&W, alto contraste y movimiento reducido', () => {
      const requiredSelectors = [
        "[data-theme='light']",
        "[data-style='retro-jp']",
        "[data-style='retro-jp'][data-theme='light']",
        "[data-style='bw']",
        "[data-style='bw'][data-theme='dark']",
        "[data-style='bw'][data-theme='light']",
        "[data-contrast='high']",
        "[data-style='bw'][data-contrast='high']",
        '@media (prefers-reduced-motion: reduce)',
      ];

      for (const selector of requiredSelectors) {
        expect(
          tokensCss.includes(selector),
          `tokens.css debe contener el selector obligatorio "${selector}"`,
        ).toBe(true);
      }
    });

    it('Declara los tokens semánticos y geometría wireframe (§5) en [data-style="bw"]', () => {
      const bwStart = tokensCss.indexOf("[data-style='bw']");
      const bwEnd = tokensCss.indexOf('}', bwStart);
      const bwBlock = tokensCss.slice(bwStart, bwEnd);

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
        '--divider:',
        '--border-contrast:',
        '--shadow-hard:',
        '--status-danger:',
        '--status-warning:',
        '--control-border:',
        '--neu-raised: 0 0 0 1px var(--divider)',
        '--neu-raised-sm: 0 0 0 1px var(--divider)',
        '--neu-inset: inset 0 0 0 1px var(--text-secondary)',
        '--glow-active: 0 0 0 2px var(--brand-magenta)',
        '--radius-sm: 0px',
        '--radius-control: 2px',
        '--radius-panel: 0px',
        "--font-sans: 'Space Grotesk', system-ui, -apple-system, 'Segoe UI', sans-serif",
        "--font-display: 'Space Grotesk', var(--font-sans)",
      ];

      for (const token of requiredTokens) {
        expect(bwBlock.includes(token), `Bloque [data-style='bw'] debe declarar ${token}`).toBe(
          true,
        );
      }
    });

    it('Declara paleta monocroma clara completa en [data-style="bw"][data-theme="light"]', () => {
      const bwLightStart = tokensCss.indexOf("[data-style='bw'][data-theme='light']");
      const bwLightEnd = tokensCss.indexOf('}', bwLightStart);
      const bwLightBlock = tokensCss.slice(bwLightStart, bwLightEnd);

      const requiredLightTokens = [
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
        '--divider:',
        '--border-contrast:',
        '--shadow-hard:',
        '--status-danger:',
        '--status-warning:',
      ];

      for (const token of requiredLightTokens) {
        expect(
          bwLightBlock.includes(token),
          `Bloque [data-style='bw'][data-theme='light'] debe declarar ${token}`,
        ).toBe(true);
      }
    });

    it('Refuerza bordes en [data-style="bw"][data-contrast="high"]', () => {
      const bwContrastStart = tokensCss.indexOf("[data-style='bw'][data-contrast='high']");
      const bwContrastEnd = tokensCss.indexOf('}', bwContrastStart);
      const bwContrastBlock = tokensCss.slice(bwContrastStart, bwContrastEnd);

      expect(bwContrastBlock).toContain('--divider: var(--border-contrast)');
      expect(bwContrastBlock).toContain('--control-border: 2px solid var(--border-contrast)');
    });

    it('Soporta [data-style="bw"] en @media (prefers-reduced-motion: reduce)', () => {
      const reducedStart = tokensCss.indexOf('@media (prefers-reduced-motion: reduce)');
      const reducedBlock = tokensCss.slice(reducedStart);

      expect(reducedBlock).toContain("[data-style='bw']");
      expect(reducedBlock).toContain('--dur-press: 0ms');
      expect(reducedBlock).toContain('--dur-fast: 0ms');
      expect(reducedBlock).toContain('--dur-normal: 0ms');
      expect(reducedBlock).toContain('transition-duration: 0ms !important');
    });
  });

  describe('2. Persistencia y alternancia de las 6 combinaciones en settingsStore', () => {
    beforeEach(async () => {
      await settingsSet({ ...DEFAULT_SETTINGS });
      await settingsStore.load();
    });

    afterEach(async () => {
      vi.unstubAllGlobals();
      await settingsSet({ ...DEFAULT_SETTINGS });
      await settingsStore.load();
    });

    const sixCombinations: ReadonlyArray<{ uiStyle: UiStyle; theme: ThemeMode; label: string }> = [
      { uiStyle: 'neumorphic', theme: 'dark', label: 'Neumorphic Dark' },
      { uiStyle: 'neumorphic', theme: 'light', label: 'Neumorphic Light' },
      { uiStyle: 'retro-jp', theme: 'dark', label: 'Retro JP Dark' },
      { uiStyle: 'retro-jp', theme: 'light', label: 'Retro JP Light' },
      { uiStyle: 'bw', theme: 'dark', label: 'B&W Dark' },
      { uiStyle: 'bw', theme: 'light', label: 'B&W Light' },
    ];

    it('Transiciona, refleja en DOM y persiste las 6 combinaciones (3 estilos × 2 temas)', async () => {
      const mockDoc = createMockDocument();
      vi.stubGlobal('document', mockDoc);

      for (const combo of sixCombinations) {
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

        const persisted = await settingsGet();
        expect(persisted.uiStyle).toBe(combo.uiStyle);
        expect(persisted.theme).toBe(combo.theme);

        const reloaded = new SettingsStore();
        await reloaded.load();
        expect(reloaded.uiStyle).toBe(combo.uiStyle);
        expect(reloaded.theme).toBe(combo.theme);
      }
    });

    it('Cicla entre los 3 estilos y alterna polaridad conservando alto contraste', async () => {
      const mockDoc = createMockDocument();
      vi.stubGlobal('document', mockDoc);

      await settingsStore.setUiStyle('neumorphic');
      await settingsStore.setTheme('dark');
      await settingsStore.setHighContrast(true);

      expect(mockDoc.documentElement.getAttribute('data-style')).toBe('neumorphic');
      expect(mockDoc.documentElement.getAttribute('data-theme')).toBe('dark');
      expect(mockDoc.documentElement.getAttribute('data-contrast')).toBe('high');

      await settingsStore.toggleUiStyle();
      expect(settingsStore.uiStyle).toBe('retro-jp');
      expect(mockDoc.documentElement.getAttribute('data-style')).toBe('retro-jp');
      expect(mockDoc.documentElement.getAttribute('data-contrast')).toBe('high');

      await settingsStore.toggleUiStyle();
      expect(settingsStore.uiStyle).toBe('bw');
      expect(mockDoc.documentElement.getAttribute('data-style')).toBe('bw');
      expect(mockDoc.documentElement.getAttribute('data-contrast')).toBe('high');

      await settingsStore.toggleTheme();
      expect(settingsStore.theme).toBe('light');
      expect(mockDoc.documentElement.getAttribute('data-style')).toBe('bw');
      expect(mockDoc.documentElement.getAttribute('data-theme')).toBe('light');
      expect(mockDoc.documentElement.getAttribute('data-contrast')).toBe('high');

      await settingsStore.toggleUiStyle();
      expect(settingsStore.uiStyle).toBe('neumorphic');
      expect(mockDoc.documentElement.getAttribute('data-style')).toBe('neumorphic');
      expect(mockDoc.documentElement.getAttribute('data-theme')).toBe('light');
      expect(mockDoc.documentElement.getAttribute('data-contrast')).toBe('high');

      await settingsStore.setHighContrast(false);
      expect(mockDoc.documentElement.getAttribute('data-contrast')).toBeNull();
    });
  });

  describe("3. Cobertura de :global([data-style='bw']) en componentes base y vistas", () => {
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
      'src/lib/components/UpdateBanner.svelte',
    ];

    const requiredMainViewsAndShell = [
      'src/lib/components/TopBar.svelte',
      'src/lib/components/ThemeSwitch.svelte',
      'src/lib/components/Sidebar.svelte',
      'src/lib/components/PlayerBar.svelte',
      'src/lib/components/VisualizerCanvas.svelte',
      'src/views/NowPlayingView.svelte',
      'src/views/MiniPlayerView.svelte',
      'src/views/LibraryView.svelte',
      'src/views/SettingsView.svelte',
      'src/views/Showcase.svelte',
    ];

    const requiredSecondaryViewsAndDrawers = [
      'src/App.svelte',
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

    const bwGlobalRegex = /:global\(\[data-style=['"]bw['"]\]\)/;

    it('Todos los componentes base (incluyendo UpdateBanner) incluyen :global([data-style="bw"])', () => {
      const missing: string[] = [];

      for (const relPath of requiredBaseComponents) {
        const fullPath = path.resolve(rootDir, relPath);
        const content = fs.readFileSync(fullPath, 'utf-8');
        if (!bwGlobalRegex.test(content)) {
          missing.push(relPath);
        }
      }

      expect(missing, 'Componentes base sin variante :global([data-style="bw"])').toEqual([]);
    });

    it('Todos los componentes de shell y vistas principales incluyen :global([data-style="bw"])', () => {
      const missing: string[] = [];

      for (const relPath of requiredMainViewsAndShell) {
        const fullPath = path.resolve(rootDir, relPath);
        const content = fs.readFileSync(fullPath, 'utf-8');
        if (!bwGlobalRegex.test(content)) {
          missing.push(relPath);
        }
      }

      expect(missing, 'Vistas/shell sin variante :global([data-style="bw"])').toEqual([]);
    });

    it('Todas las vistas secundarias, drawers y modales incluyen :global([data-style="bw"])', () => {
      const missing: string[] = [];

      for (const relPath of requiredSecondaryViewsAndDrawers) {
        const fullPath = path.resolve(rootDir, relPath);
        const content = fs.readFileSync(fullPath, 'utf-8');
        if (!bwGlobalRegex.test(content)) {
          missing.push(relPath);
        }
      }

      expect(
        missing,
        'Vistas secundarias/drawers/modales sin variante :global([data-style="bw"])',
      ).toEqual([]);
    });

    it('VisualizerCanvas implementa detección B&W y modo ridgeline monocromo', () => {
      const vizPath = path.resolve(rootDir, 'src/lib/components/VisualizerCanvas.svelte');
      const vizContent = fs.readFileSync(vizPath, 'utf-8');

      expect(vizContent).toContain("activeStyle === 'bw'");
      expect(vizContent).toContain('renderBwRidgeline');
      expect(vizContent).toContain('renderBwBars');
    });
  });

  describe('4. Auditoría estricta de tokens CSS y rendimiento visual en todo src/', () => {
    const nonTokenSourceFiles = getAllSourceFiles(srcDir).filter((p) => {
      const norm = p.split(path.sep).join('/');
      return !norm.endsWith('tokens.css') && !norm.endsWith('.test.ts');
    });

    it('Ausencia absoluta de literales hex, rgb()/rgba() o hsl()/hsla() fuera de tokens.css', () => {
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

    it('Cero animaciones de box-shadow en transition o @keyframes en todo src/', () => {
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
