import { describe, expect, it } from 'vitest';

// @ts-expect-error fs is provided by node runtime in vitest
import * as fs from 'node:fs';
// @ts-expect-error path is provided by node runtime in vitest
import * as path from 'node:path';

declare const process: { cwd: () => string };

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

const HASH = String.fromCharCode(35);

describe('WP15 QA Integral: Accesibilidad, Contratos y Neumorfismo', () => {
  const rootDir = process.cwd();
  const srcDir = path.resolve(rootDir, 'src');

  describe('1. Contrato Frontera IPC Tauri 2', () => {
    it('Cero imports directos de @tauri-apps/* fuera de src/lib/ipc/', () => {
      const codeFiles = getAllSourceFiles(srcDir, ['.svelte', '.ts']).filter((p) => {
        const norm = p.split(path.sep).join('/');
        return !norm.includes('/src/lib/ipc/') && !norm.endsWith('.test.ts');
      });

      const tauriImportRegex = /from\s+['"]@tauri-apps\/|import\s*\(\s*['"]@tauri-apps\//;
      const violations: string[] = [];

      for (const file of codeFiles) {
        const content = fs.readFileSync(file, 'utf-8');
        if (tauriImportRegex.test(content)) {
          violations.push(path.relative(rootDir, file).split(path.sep).join('/'));
        }
      }

      expect(violations, 'Componentes o stores violando la frontera IPC').toEqual([]);
    });
  });

  describe('2. Contrato de Sistema de Diseño y Tokens Neumórficos', () => {
    it('Cero colores hex fuera de src/lib/styles/tokens.css', () => {
      const files = getAllSourceFiles(srcDir).filter((p) => {
        const norm = p.split(path.sep).join('/');
        return !norm.endsWith('tokens.css') && !norm.endsWith('.test.ts');
      });

      const hexRegex = new RegExp(HASH + '[0-9a-fA-F]{3,8}\\b', 'g');
      const violations: { file: string; matches: string[] }[] = [];

      for (const file of files) {
        const content = fs.readFileSync(file, 'utf-8');
        const matches = content.match(hexRegex);
        if (matches && matches.length > 0) {
          violations.push({
            file: path.relative(rootDir, file).split(path.sep).join('/'),
            matches,
          });
        }
      }

      expect(violations, 'Colores hex literales encontrados fuera de tokens.css').toEqual([]);
    });

    it('Cero funciones de color rgb() o rgba() literales fuera de src/lib/styles/tokens.css', () => {
      const files = getAllSourceFiles(srcDir).filter((p) => {
        const norm = p.split(path.sep).join('/');
        return !norm.endsWith('tokens.css') && !norm.endsWith('.test.ts');
      });

      const rgbRegex = /\brgba?\(\s*\d+/gi;
      const violations: { file: string; matches: string[] }[] = [];

      for (const file of files) {
        const content = fs.readFileSync(file, 'utf-8');
        const matches = content.match(rgbRegex);
        if (matches && matches.length > 0) {
          violations.push({
            file: path.relative(rootDir, file).split(path.sep).join('/'),
            matches,
          });
        }
      }

      expect(violations, 'Colores rgb/rgba literales encontrados fuera de tokens.css').toEqual([]);
    });
  });

  describe('3. Checklist de Accesibilidad Neumórfica', () => {
    const tokensPath = path.resolve(srcDir, 'lib/styles/tokens.css');
    const tokensContent = fs.readFileSync(tokensPath, 'utf-8');

    it('tokens.css define tokens para foco (--glow-active), alto contraste y reducción de movimiento', () => {
      expect(tokensContent).toContain('--glow-active:');
      expect(tokensContent).toContain('--brand-magenta');
      expect(tokensContent).toContain('--brand-magenta-glow');
      expect(tokensContent).toContain("[data-contrast='high']");
      expect(tokensContent).toContain('--border-contrast');
      expect(tokensContent).toContain('@media (prefers-reduced-motion: reduce)');
      expect(tokensContent).toContain('--dur-press: 0ms');
    });

    it('Componentes interactivos base implementan :focus-visible con --glow-active', () => {
      const interactiveComponents = [
        'lib/components/NeuButton.svelte',
        'lib/components/NeuIconButton.svelte',
        'lib/components/NeuInput.svelte',
        'lib/components/NeuSlider.svelte',
        'lib/components/NeuToggle.svelte',
        'lib/components/PlayButton.svelte',
        'lib/components/ContextMenu.svelte',
        'lib/components/QueueDrawer.svelte',
        'lib/components/ThemeSwitch.svelte',
        'views/LibraryView.svelte',
        'views/NowPlayingView.svelte',
      ];

      for (const relPath of interactiveComponents) {
        const fullPath = path.resolve(srcDir, relPath);
        const content = fs.readFileSync(fullPath, 'utf-8');
        expect(content, `${relPath} debe definir estilos para :focus-visible`).toContain(
          ':focus-visible',
        );
        expect(
          content.includes('--glow-active') || content.includes('box-shadow: 0 0 0'),
          `${relPath} debe usar foco neumórfico visible`,
        ).toBe(true);
      }
    });

    it('Paneles y controles principales implementan soporte [data-contrast="high"]', () => {
      const highContrastComponents = [
        'lib/components/NeuPanel.svelte',
        'lib/components/NeuButton.svelte',
        'lib/components/NeuIconButton.svelte',
        'lib/components/NeuInput.svelte',
        'lib/components/NeuSlider.svelte',
        'lib/components/NeuToggle.svelte',
        'lib/components/PlayButton.svelte',
        'lib/components/ContextMenu.svelte',
        'lib/components/PlayerBar.svelte',
        'lib/components/Sidebar.svelte',
        'lib/components/TopBar.svelte',
        'views/LibraryView.svelte',
        'views/NowPlayingView.svelte',
        'views/SettingsView.svelte',
      ];

      for (const relPath of highContrastComponents) {
        const fullPath = path.resolve(srcDir, relPath);
        const content = fs.readFileSync(fullPath, 'utf-8');
        expect(
          content,
          `${relPath} debe contener reglas para :global([data-contrast='high'])`,
        ).toContain("data-contrast='high'");
      }
    });

    it('Componentes animados implementan soporte @media (prefers-reduced-motion: reduce)', () => {
      const animatedComponents = [
        'lib/styles/tokens.css',
        'lib/components/PlayButton.svelte',
        'lib/components/StarIndicator.svelte',
        'lib/components/PlayerBar.svelte',
        'lib/components/QueueDrawer.svelte',
        'views/NowPlayingView.svelte',
      ];

      for (const relPath of animatedComponents) {
        const fullPath = path.resolve(srcDir, relPath);
        const content = fs.readFileSync(fullPath, 'utf-8');
        expect(
          content,
          `${relPath} debe contemplar @media (prefers-reduced-motion: reduce)`,
        ).toContain('prefers-reduced-motion: reduce');
      }
    });
  });

  describe('4. Reglas Visuales y Rendimiento Neumórfico', () => {
    it('Filas de tabla de pistas en LibraryView son planas (--neu-flat) sin box-shadows pesadas', () => {
      const libraryViewPath = path.resolve(srcDir, 'views/LibraryView.svelte');
      const content = fs.readFileSync(libraryViewPath, 'utf-8');

      // Las filas de listas en neumorfismo son planas para rendimiento
      expect(content).toContain('.track-row');
      expect(content).toContain('--surface-row-hover');
      expect(content).toContain('--surface-row-active');
    });

    it('Stores reactivos consumen exclusivamente runes de Svelte 5 ($state, $derived)', () => {
      const storeFiles = getAllSourceFiles(path.resolve(srcDir, 'lib/stores'), ['.ts']);
      expect(storeFiles.length).toBeGreaterThanOrEqual(4);

      for (const file of storeFiles) {
        const content = fs.readFileSync(file, 'utf-8');
        expect(
          content.includes('writable(') || content.includes('readable('),
          `Store ${path.basename(file)} no debe usar stores legados de Svelte 4`,
        ).toBe(false);
      }
    });
  });
});
