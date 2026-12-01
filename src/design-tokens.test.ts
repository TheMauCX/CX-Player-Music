import { describe, expect, it } from 'vitest';

// @ts-expect-error fs is provided by node runtime in vitest
import * as fs from 'node:fs';
// @ts-expect-error path is provided by node runtime in vitest
import * as path from 'node:path';

declare const process: { cwd: () => string };

// Utilidades para cálculo de luminancia y contraste WCAG 2.1
const HASH = String.fromCharCode(35);

function hexToRgb(hex: string): [number, number, number] {
  const clean = hex.replace(HASH, '').trim();
  const num = parseInt(clean, 16);
  return [(num >> 16) & 255, (num >> 8) & 255, num & 255];
}

function sRGBtoLin(channel: number): number {
  const c = channel / 255;
  return c <= 0.04045 ? c / 12.92 : Math.pow((c + 0.055) / 1.055, 2.4);
}

function getRelativeLuminance(hex: string): number {
  const [r, g, b] = hexToRgb(hex);
  return 0.2126 * sRGBtoLin(r) + 0.7152 * sRGBtoLin(g) + 0.0722 * sRGBtoLin(b);
}

function getContrastRatio(hex1: string, hex2: string): number {
  const l1 = getRelativeLuminance(hex1);
  const l2 = getRelativeLuminance(hex2);
  const lighter = Math.max(l1, l2);
  const darker = Math.min(l1, l2);
  return (lighter + 0.05) / (darker + 0.05);
}

// Extractor de tokens desde tokens.css
function extractToken(cssContent: string, sectionSelector: string, varName: string): string {
  const sectionStart = cssContent.indexOf(sectionSelector);
  if (sectionStart === -1) {
    throw new Error(`Sección no encontrada: ${sectionSelector}`);
  }
  const sectionEnd = cssContent.indexOf('}', sectionStart);
  const section = cssContent.slice(sectionStart, sectionEnd);

  const regex = new RegExp(`${varName}:\\s*([^;]+);`);
  const match = section.match(regex);
  if (!match) {
    throw new Error(`Token ${varName} no encontrado en sección ${sectionSelector}`);
  }
  return match[1].trim();
}

describe('Contrato de Sistema de Diseño y Tokens WCAG 2.1', () => {
  const tokensPath = path.resolve(process.cwd(), 'src/lib/styles/tokens.css');
  const tokensCss = fs.readFileSync(tokensPath, 'utf-8');

  // Tokens de marca y tema oscuro
  const brandMagenta = extractToken(tokensCss, ':root', '--brand-magenta');
  const darkSurface = extractToken(tokensCss, ':root', '--surface');
  const darkTextPrimary = extractToken(tokensCss, ':root', '--text-primary');
  const darkTextSecondary = extractToken(tokensCss, ':root', '--text-secondary');
  const darkTextAccent = extractToken(tokensCss, ':root', '--brand-magenta-soft');

  // Tokens de tema claro
  const lightSurface = extractToken(tokensCss, "[data-theme='light']", '--surface');
  const lightTextPrimary = extractToken(tokensCss, "[data-theme='light']", '--text-primary');
  const lightTextSecondary = extractToken(tokensCss, "[data-theme='light']", '--text-secondary');
  const lightBrandMagentaInk = extractToken(tokensCss, ':root', '--brand-magenta-ink');

  describe('Tema Oscuro (por defecto)', () => {
    it('Texto primario cumple WCAG AA y AAA (>= 4.5:1)', () => {
      const ratio = getContrastRatio(darkTextPrimary, darkSurface);
      expect(ratio).toBeGreaterThanOrEqual(4.5);
      expect(ratio).toBeGreaterThan(11.0); // Contrato especifica > 11:1
    });

    it('Texto secundario cumple WCAG AA (>= 4.5:1)', () => {
      const ratio = getContrastRatio(darkTextSecondary, darkSurface);
      expect(ratio).toBeGreaterThanOrEqual(4.5);
    });

    it('Texto acento (--brand-magenta-soft) cumple WCAG AA (>= 4.5:1)', () => {
      const ratio = getContrastRatio(darkTextAccent, darkSurface);
      expect(ratio).toBeGreaterThanOrEqual(4.5);
    });

    it('Acento de marca en controles de UI cumple WCAG 2.1 (>= 3.0:1)', () => {
      const ratio = getContrastRatio(brandMagenta, darkSurface);
      expect(ratio).toBeGreaterThanOrEqual(3.0);
    });
  });

  describe('Tema Claro', () => {
    it('Texto primario cumple WCAG AA y AAA (>= 4.5:1)', () => {
      const ratio = getContrastRatio(lightTextPrimary, lightSurface);
      expect(ratio).toBeGreaterThanOrEqual(4.5);
      expect(ratio).toBeGreaterThan(11.0); // Contrato especifica > 11:1
    });

    it('Texto secundario cumple WCAG AA (>= 4.5:1)', () => {
      const ratio = getContrastRatio(lightTextSecondary, lightSurface);
      expect(ratio).toBeGreaterThanOrEqual(4.5);
    });

    it('Texto acento (--brand-magenta-ink) cumple WCAG AA (>= 4.5:1)', () => {
      const ratio = getContrastRatio(lightBrandMagentaInk, lightSurface);
      expect(ratio).toBeGreaterThanOrEqual(4.5);
    });

    it('Acento de marca en controles de UI cumple WCAG 2.1 (>= 3.0:1)', () => {
      const ratio = getContrastRatio(brandMagenta, lightSurface);
      expect(ratio).toBeGreaterThanOrEqual(3.0);
    });
  });

  describe.each([
    ['Retro JP Oscuro', "[data-style='retro-jp'][data-theme='dark']", 10, 'soft'],
    ['Retro JP Claro', "[data-style='retro-jp'][data-theme='light']", 10, 'ink'],
  ] as const)('%s (WCAG 2.1)', (_name, selector, minPrimary, accentKind) => {
    const tok = (v: string) => extractToken(tokensCss, selector, v);
    const surface = tok('--surface');
    const elevated = tok('--surface-elevated');
    const contrast = tok('--surface-contrast');
    const onContrast = tok('--text-on-contrast');
    const accentText = tok(accentKind === 'soft' ? '--brand-magenta-soft' : '--brand-magenta-ink');
    const accentUi = tok('--brand-magenta');

    it('Texto primario >= 4.5:1 (y holgado)', () => {
      const r = getContrastRatio(tok('--text-primary'), surface);
      expect(r).toBeGreaterThanOrEqual(4.5);
      expect(r).toBeGreaterThan(minPrimary);
    });

    it('Texto secundario >= 4.5:1 sobre superficie y superficie elevada', () => {
      expect(getContrastRatio(tok('--text-secondary'), surface)).toBeGreaterThanOrEqual(4.5);
      expect(getContrastRatio(tok('--text-secondary'), elevated)).toBeGreaterThanOrEqual(4.5);
    });

    it('Texto atenuado >= 4.5:1', () => {
      expect(getContrastRatio(tok('--text-muted'), surface)).toBeGreaterThanOrEqual(4.5);
    });

    it('Texto de acento >= 4.5:1', () => {
      expect(getContrastRatio(accentText, surface)).toBeGreaterThanOrEqual(4.5);
    });

    it('Acento de UI >= 3.0:1', () => {
      expect(getContrastRatio(accentUi, surface)).toBeGreaterThanOrEqual(3.0);
    });

    it('Texto sobre --surface-contrast >= 4.5:1', () => {
      expect(getContrastRatio(onContrast, contrast)).toBeGreaterThanOrEqual(4.5);
    });
  });

  describe.each([
    ['B&W Oscuro', "[data-style='bw'][data-theme='dark']"],
    ['B&W Claro', "[data-style='bw'][data-theme='light']"],
  ] as const)('%s (WCAG 2.1)', (_name, selector) => {
    const tok = (v: string) => extractToken(tokensCss, selector, v);
    const surface = tok('--surface');
    const elevated = tok('--surface-elevated');

    it('Texto primario >= 4.5:1 y > 11:1', () => {
      const r = getContrastRatio(tok('--text-primary'), surface);
      expect(r).toBeGreaterThanOrEqual(4.5);
      expect(r).toBeGreaterThan(11.0);
    });

    it('Texto secundario >= 4.5:1 sobre superficie y elevada', () => {
      expect(getContrastRatio(tok('--text-secondary'), surface)).toBeGreaterThanOrEqual(4.5);
      expect(getContrastRatio(tok('--text-secondary'), elevated)).toBeGreaterThanOrEqual(4.5);
    });

    it('Texto atenuado >= 4.5:1', () => {
      expect(getContrastRatio(tok('--text-muted'), surface)).toBeGreaterThanOrEqual(4.5);
    });

    it('Acento de texto >= 4.5:1 y acento UI >= 3.0:1', () => {
      const accent = selector.includes('dark') ? '--brand-magenta-soft' : '--brand-magenta-ink';
      expect(getContrastRatio(tok(accent), surface)).toBeGreaterThanOrEqual(4.5);
      expect(getContrastRatio(tok('--brand-magenta'), surface)).toBeGreaterThanOrEqual(3.0);
    });

    it('Texto sobre --surface-contrast >= 4.5:1', () => {
      expect(
        getContrastRatio(tok('--text-on-contrast'), tok('--surface-contrast')),
      ).toBeGreaterThanOrEqual(4.5);
    });

    it('Es 100 % acromático', () => {
      for (const v of [
        '--surface',
        '--surface-elevated',
        '--surface-contrast',
        '--text-on-contrast',
        '--text-primary',
        '--text-secondary',
        '--text-muted',
        '--brand-magenta',
        '--status-warning',
      ]) {
        const [r, g, b] = hexToRgb(tok(v));
        expect(r === g && g === b).toBe(true);
      }
    });
  });

  describe('Estilo neumorphic intacto', () => {
    it('Los tokens retro-jp no sobrescriben :root', () => {
      const rootBlock = tokensCss.slice(tokensCss.indexOf(':root'), tokensCss.indexOf('}'));
      expect(rootBlock).not.toContain('retro-jp');
      expect(extractToken(tokensCss, ':root', '--surface')).toBe(darkSurface);
    });
  });

  describe('Ausencia de colores hexadecimales fuera de tokens.css', () => {
    function getAllSourceFiles(dir: string): string[] {
      const results: string[] = [];
      const entries = fs.readdirSync(dir, { withFileTypes: true });

      for (const entry of entries) {
        const fullPath = path.join(dir, entry.name);
        if (entry.isDirectory()) {
          results.push(...getAllSourceFiles(fullPath));
        } else if (
          entry.isFile() &&
          (entry.name.endsWith('.svelte') ||
            entry.name.endsWith('.ts') ||
            entry.name.endsWith('.css'))
        ) {
          results.push(fullPath);
        }
      }
      return results;
    }

    it('Ningún archivo en src/ contiene literales hexadecimales salvo tokens.css', () => {
      const srcDir = path.resolve(process.cwd(), 'src');
      const allFiles = getAllSourceFiles(srcDir);

      const hexRegex = new RegExp(HASH + '[0-9a-fA-F]{3,8}\\b', 'g');
      const violations: { file: string; matches: string[] }[] = [];

      for (const filePath of allFiles) {
        const normalizedRel = path.relative(srcDir, filePath).split(path.sep).join('/');
        // tokens.css es la única excepción permitida en src/
        if (normalizedRel === 'lib/styles/tokens.css') {
          continue;
        }

        const content = fs.readFileSync(filePath, 'utf-8');
        const matches = content.match(hexRegex);
        if (matches && matches.length > 0) {
          violations.push({
            file: normalizedRel,
            matches,
          });
        }
      }

      expect(violations).toEqual([]);
    });
  });
});
