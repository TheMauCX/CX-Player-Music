import { describe, expect, it } from 'vitest';

// @ts-expect-error fs is provided by node runtime in vitest
import * as fs from 'node:fs';
// @ts-expect-error path is provided by node runtime in vitest
import * as path from 'node:path';

declare const process: { cwd: () => string };

const HASH = String.fromCharCode(35);

function readWorkspaceFile(relPath: string): string {
  return fs.readFileSync(path.resolve(process.cwd(), relPath), 'utf-8');
}

describe('WP29: Pulido UI (centrado Play, Jersey 25, colapsables, logos y PlayerBar)', () => {
  const tokensCss = readWorkspaceFile('src/lib/styles/tokens.css');
  const iconSvelte = readWorkspaceFile('src/lib/components/Icon.svelte');
  const playButtonSvelte = readWorkspaceFile('src/lib/components/PlayButton.svelte');
  const playerBarSvelte = readWorkspaceFile('src/lib/components/PlayerBar.svelte');
  const nowPlayingSvelte = readWorkspaceFile('src/views/NowPlayingView.svelte');
  const trackInfoDrawerSvelte = readWorkspaceFile('src/lib/components/TrackInfoDrawer.svelte');

  describe('a) Centrado óptico del botón Play en todos los tamaños y temas', () => {
    it('El triángulo play de Icon.svelte está centrado vertical y ópticamente en viewBox 256×256', () => {
      const playMatch = iconSvelte.match(/name === 'play'[\s\S]*?<polygon\s+points="([^"]+)"/m);
      expect(playMatch, 'Debe existir el polígono del icono play').not.toBeNull();

      const coords = playMatch![1]
        .trim()
        .split(/\s+/)
        .map((pair) => pair.split(',').map(Number));
      expect(coords).toHaveLength(3);

      const xs = coords.map(([x]) => x);
      const ys = coords.map(([, y]) => y);

      const minX = Math.min(...xs);
      const maxX = Math.max(...xs);
      const minY = Math.min(...ys);
      const maxY = Math.max(...ys);

      // Centrado vertical exacto (128 en viewBox 0..256)
      expect((minY + maxY) / 2).toBe(128);
      // Desplazamiento óptico suave y proporcional (+2..+5 % respecto al centro geométrico 128)
      const bboxCenterX = (minX + maxX) / 2;
      expect(bboxCenterX).toBeGreaterThanOrEqual(132);
      expect(bboxCenterX).toBeLessThanOrEqual(140);
    });

    it('PlayButton.svelte elimina translateX fijo y resetea padding para centrar todos los tamaños', () => {
      expect(playButtonSvelte).not.toMatch(/translateX\(\s*2px\s*\)/);
      expect(playButtonSvelte).toMatch(/\.inner-button\s*\{[\s\S]*?padding:\s*0;/);
      expect(playButtonSvelte).toMatch(/\.play-icon-offset\s*\{[\s\S]*?align-items:\s*center;/);
      expect(playButtonSvelte).toMatch(/\.play-icon-offset\s*\{[\s\S]*?justify-content:\s*center;/);
    });
  });

  describe('b) Fuente Jersey 25 en Retro JP', () => {
    it('Existen los archivos Jersey25-Regular.ttf y OFL-Jersey25.txt en src/lib/styles/fonts/', () => {
      const fontPath = path.resolve(process.cwd(), 'src/lib/styles/fonts/Jersey25-Regular.ttf');
      const licensePath = path.resolve(process.cwd(), 'src/lib/styles/fonts/OFL-Jersey25.txt');

      expect(fs.existsSync(fontPath)).toBe(true);
      expect(fs.existsSync(licensePath)).toBe(true);
      expect(fs.statSync(fontPath).size).toBeGreaterThan(10000);
      expect(fs.readFileSync(licensePath, 'utf-8')).toContain('SIL OPEN FONT LICENSE');
    });

    it('tokens.css declara @font-face Jersey 25 y --font-display por estilo sin alterar Neumorfismo', () => {
      expect(tokensCss).toContain("font-family: 'Jersey 25';");
      expect(tokensCss).toContain("url('./fonts/Jersey25-Regular.ttf')");

      const rootEnd = tokensCss.indexOf('}', tokensCss.indexOf(':root'));
      const rootBlock = tokensCss.slice(tokensCss.indexOf(':root'), rootEnd);
      expect(rootBlock).toContain('--font-display: var(--font-sans);');

      const retroStart = tokensCss.indexOf("[data-style='retro-jp']");
      const retroEnd = tokensCss.indexOf('}', retroStart);
      const retroBlock = tokensCss.slice(retroStart, retroEnd);
      expect(retroBlock).toContain("--font-display: 'Jersey 25', var(--font-sans);");
    });

    it('Usa var(--font-display) en Retro JP para cabeceras y títulos manteniendo var(--font-mono) en tiempos', () => {
      expect(nowPlayingSvelte).toContain('font-family: var(--font-display);');
      expect(playerBarSvelte).toContain('font-family: var(--font-display);');
      expect(trackInfoDrawerSvelte).toContain('font-family: var(--font-display);');

      // Los tiempos tabulares conservan JetBrains Mono
      expect(playerBarSvelte).toMatch(
        /\.mono-tabular\s*\{[\s\S]*?font-family:\s*var\(--font-mono\)/,
      );
      expect(nowPlayingSvelte).toMatch(/\.hero-time\s*\{[\s\S]*?font-family:\s*var\(--font-mono\)/);
    });
  });

  describe('c) Utilidades compactas y popovers en NowPlayingView.svelte', () => {
    it('Oculta enlaces cuando la pista no tiene y gestiona popovers de A–B / Sleep / Enlaces con $state(false)', () => {
      expect(nowPlayingSvelte).toContain('let linksMenuOpen = $state(false);');
      expect(nowPlayingSvelte).toContain('let abPopoverOpen = $state(false);');
      expect(nowPlayingSvelte).toContain('let sleepPopoverOpen = $state(false);');
      expect(nowPlayingSvelte).toContain('{#if activeLinks.length > 0}');
      expect(nowPlayingSvelte).toContain('aria-expanded={abPopoverOpen}');
      expect(nowPlayingSvelte).toContain('aria-expanded={sleepPopoverOpen}');
    });

    it('Usa pills compactas con popovers ligeros respetando prefers-reduced-motion', () => {
      expect(nowPlayingSvelte).toContain('class="compact-tools-strip"');
      expect(nowPlayingSvelte).toContain('class="compact-tool-popover"');
      expect(nowPlayingSvelte).toContain('role="dialog" aria-label="Bucle A–B"');
      expect(nowPlayingSvelte).toContain('role="dialog" aria-label="Sleep Timer"');
      expect(nowPlayingSvelte).toMatch(/@media\s*\(prefers-reduced-motion:\s*reduce\)/);
    });

    it('Muestra indicadores compactos de Bucle A–B, Sleep Timer y plataforma con icono', () => {
      expect(nowPlayingSvelte).toContain('{abSummaryLabel}');
      expect(nowPlayingSvelte).toContain('formatSleepRemaining');
      expect(nowPlayingSvelte).toContain('resolvePlatformIcon(link.platform, link.url)');
      expect(nowPlayingSvelte).toContain('formatPlatformName(link.platform, link.url)');
    });
  });

  describe('d) Logos SVG de plataformas y resolución por platform o dominio', () => {
    const requiredIcons = [
      'youtube',
      'soundcloud',
      'spotify',
      'bandcamp',
      'apple-music',
      'chevron-down',
      'external-link',
    ] as const;

    it('Icon.svelte declara y renderiza todos los iconos de plataforma y chevron-down/external-link', () => {
      for (const icon of requiredIcons) {
        expect(iconSvelte, `Tipo IconName debe incluir '${icon}'`).toContain(`'${icon}'`);
        expect(iconSvelte, `Template debe renderizar '${icon}'`).toContain(`name === '${icon}'`);
      }
    });

    it('NowPlayingView y TrackInfoDrawer resuelven iconos por plataforma y dominio con respaldo external-link', () => {
      for (const source of [nowPlayingSvelte, trackInfoDrawerSvelte]) {
        expect(source).toContain('resolvePlatformIcon(link.platform, link.url)');
        expect(source).toContain("return 'youtube';");
        expect(source).toContain("return 'soundcloud';");
        expect(source).toContain("return 'spotify';");
        expect(source).toContain("return 'bandcamp';");
        expect(source).toContain("return 'apple-music';");
        expect(source).toContain("return 'external-link';");
        expect(source).toContain('music.apple.com');
      }
    });
  });

  describe('e) Altura y espaciado vertical de PlayerBar.svelte', () => {
    it('PlayerBar tiene altura mínima holgada (>= 116px), padding vertical y separación entre transporte y waveform', () => {
      const shellMatch = playerBarSvelte.match(/\.playerbar-shell\s*\{([\s\S]*?)\}/);
      expect(shellMatch).not.toBeNull();
      const shellBody = shellMatch![1];

      const minHeightMatch = shellBody.match(/min-height:\s*(\d+)px;/);
      expect(minHeightMatch, 'playerbar-shell debe definir min-height en px').not.toBeNull();
      expect(Number(minHeightMatch![1])).toBeGreaterThanOrEqual(116);
      expect(shellBody).toContain('padding: var(--space-3) var(--space-4);');
      expect(shellBody).toContain('flex-shrink: 0;');

      const centerMatch = playerBarSvelte.match(/\.playerbar-center\s*\{([\s\S]*?)\}/);
      expect(centerMatch).not.toBeNull();
      expect(centerMatch![1]).toContain('gap: var(--space-2);');
    });
  });

  describe('Auditoría de reglas inquebrantables en archivos tocados', () => {
    const ownedSvelteFiles = [
      'src/lib/components/Icon.svelte',
      'src/lib/components/PlayButton.svelte',
      'src/lib/components/PlayerBar.svelte',
      'src/lib/components/TrackInfoDrawer.svelte',
      'src/views/NowPlayingView.svelte',
    ];

    it('Cero literales de color (hex, rgb/rgba, hsl/hsla) y cero transiciones de box-shadow', () => {
      const hexRegex = new RegExp(HASH + '[0-9a-fA-F]{3,8}\\b', 'g');
      const rgbRegex = /\brgba?\(\s*\d+/gi;
      const hslRegex = /\bhsla?\(\s*\d+/gi;
      const boxShadowTransitionRegex = /transition(?:-property)?\s*:[^;{}]*box-shadow[^;{}]*/gi;

      for (const relPath of ownedSvelteFiles) {
        const content = readWorkspaceFile(relPath);
        expect(content.match(hexRegex), `${relPath} no debe contener hex`).toBeNull();
        expect(content.match(rgbRegex), `${relPath} no debe contener rgb/rgba`).toBeNull();
        expect(content.match(hslRegex), `${relPath} no debe contener hsl/hsla`).toBeNull();
        expect(
          content.match(boxShadowTransitionRegex),
          `${relPath} no debe animar box-shadow`,
        ).toBeNull();
      }
    });

    it('Usa únicamente runes de Svelte 5 (sin export let, $: ni createEventDispatcher)', () => {
      for (const relPath of ownedSvelteFiles) {
        const content = readWorkspaceFile(relPath);
        expect(content).not.toMatch(/\bexport\s+let\b/);
        expect(content).not.toMatch(/^\s*\$:/m);
        expect(content).not.toContain('createEventDispatcher');
      }
    });
  });
});
