import { describe, expect, it } from 'vitest';

// @ts-expect-error fs is provided by node runtime in vitest
import * as fs from 'node:fs';
// @ts-expect-error path is provided by node runtime in vitest
import * as path from 'node:path';

declare const process: { cwd: () => string };

const HASH = String.fromCharCode(35);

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

describe('WP35 UX Polish: Tipografía solo contorno estilo "THE BRIGADE" y limpieza de Showcase', () => {
  const rootDir = process.cwd();
  const srcDir = path.resolve(rootDir, 'src');
  const tokensPath = path.resolve(srcDir, 'lib/styles/tokens.css');
  const tokensCss = fs.readFileSync(tokensPath, 'utf-8');

  it('Define --outline-stroke-width en tokens.css (0px por defecto, 1.15px en [data-style="bw"] y 0px en alto contraste)', () => {
    const rootStart = tokensCss.indexOf(':root,');
    const rootEnd = tokensCss.indexOf('}', rootStart);
    const rootBlock = tokensCss.slice(rootStart, rootEnd);
    expect(rootBlock).toContain('--outline-stroke-width: 0px;');

    const bwStart = tokensCss.indexOf("[data-style='bw'],");
    const bwEnd = tokensCss.indexOf('}', bwStart);
    const bwBlock = tokensCss.slice(bwStart, bwEnd);
    expect(bwBlock).toContain('--outline-stroke-width: 1.15px;');

    const bwHighContrastStart = tokensCss.indexOf("[data-style='bw'][data-contrast='high']");
    const bwHighContrastEnd = tokensCss.indexOf('}', bwHighContrastStart);
    const bwHighContrastBlock = tokensCss.slice(bwHighContrastStart, bwHighContrastEnd);
    expect(bwHighContrastBlock).toContain('--outline-stroke-width: 0px;');
  });

  it('Importa @fontsource/space-grotesk en main.ts y configura Space Grotesk en [data-style="bw"] conservando Manrope y Jersey 25', () => {
    const mainTs = fs.readFileSync(path.resolve(srcDir, 'main.ts'), 'utf-8');
    expect(mainTs).toContain("import '@fontsource/space-grotesk/400.css';");
    expect(mainTs).toContain("import '@fontsource/space-grotesk/500.css';");
    expect(mainTs).toContain("import '@fontsource/space-grotesk/700.css';");
    expect(mainTs).toContain("import '@fontsource/manrope/400.css';");

    const rootStart = tokensCss.indexOf(':root,');
    const rootBlock = tokensCss.slice(rootStart, tokensCss.indexOf('}', rootStart));
    expect(rootBlock).toContain(
      "--font-sans: 'Manrope', system-ui, -apple-system, 'Segoe UI', sans-serif;",
    );
    expect(rootBlock).toContain('--font-display: var(--font-sans);');

    const retroStart = tokensCss.indexOf("[data-style='retro-jp'],");
    const retroBlock = tokensCss.slice(retroStart, tokensCss.indexOf('}', retroStart));
    expect(retroBlock).toContain("--font-display: 'Jersey 25', var(--font-sans);");
    expect(retroBlock).not.toContain('Space Grotesk');

    const bwStart = tokensCss.indexOf("[data-style='bw'],");
    const bwBlock = tokensCss.slice(bwStart, tokensCss.indexOf('}', bwStart));
    expect(bwBlock).toContain(
      "--font-sans: 'Space Grotesk', system-ui, -apple-system, 'Segoe UI', sans-serif;",
    );
    expect(bwBlock).toContain("--font-display: 'Space Grotesk', var(--font-sans);");

    const bwLightStart = tokensCss.indexOf("[data-style='bw'][data-theme='light']");
    const bwLightBlock = tokensCss.slice(bwLightStart, tokensCss.indexOf('}', bwLightStart));
    expect(bwLightBlock).not.toContain('--font-sans:');
    expect(bwLightBlock).not.toContain('--font-display:');
  });

  const outlineViews: ReadonlyArray<{
    relPath: string;
    titleSelector: string;
    highContrastSelector: string;
  }> = [
    {
      relPath: 'src/views/LibraryView.svelte',
      titleSelector: ":global([data-style='bw']) .library-title",
      highContrastSelector: ":global([data-style='bw'][data-contrast='high']) .library-title",
    },
    {
      relPath: 'src/views/AlbumsView.svelte',
      titleSelector: ":global([data-style='bw']) .view-title",
      highContrastSelector: ":global([data-style='bw'][data-contrast='high']) .view-title",
    },
    {
      relPath: 'src/views/ArtistsView.svelte',
      titleSelector: ":global([data-style='bw']) .view-title",
      highContrastSelector: ":global([data-style='bw'][data-contrast='high']) .view-title",
    },
    {
      relPath: 'src/views/FoldersView.svelte',
      titleSelector: ":global([data-style='bw']) .view-title",
      highContrastSelector: ":global([data-style='bw'][data-contrast='high']) .view-title",
    },
    {
      relPath: 'src/views/SettingsView.svelte',
      titleSelector: ":global([data-style='bw']) .settings-main-title",
      highContrastSelector: ":global([data-style='bw'][data-contrast='high']) .settings-main-title",
    },
    {
      relPath: 'src/views/Showcase.svelte',
      titleSelector: ":global([data-style='bw']) .brand-title",
      highContrastSelector: ":global([data-style='bw'][data-contrast='high']) .brand-title",
    },
  ];

  it('Aplica tipografía solo contorno (-webkit-text-stroke y -webkit-text-fill-color: transparent) en las vistas principales y Showcase', () => {
    for (const view of outlineViews) {
      const content = fs.readFileSync(path.resolve(rootDir, view.relPath), 'utf-8');

      const bwIdx = content.indexOf(view.titleSelector);
      expect(bwIdx, `${view.relPath} debe definir ${view.titleSelector}`).toBeGreaterThan(-1);

      const bwBlockEnd = content.indexOf('}', bwIdx);
      const bwRuleBlock = content.slice(bwIdx, bwBlockEnd);

      expect(bwRuleBlock).toContain('font-size: 28px;');
      expect(bwRuleBlock).toContain('font-weight: 800;');
      expect(bwRuleBlock).toContain('letter-spacing: 0.04em;');
      expect(bwRuleBlock).toContain('text-transform: uppercase;');
      expect(bwRuleBlock).toContain('-webkit-text-stroke:');
      expect(bwRuleBlock).toContain('var(--text-primary)');
      expect(bwRuleBlock).toContain('-webkit-text-fill-color: transparent;');
      expect(bwRuleBlock).toContain('color: transparent;');

      const hcIdx = content.indexOf(view.highContrastSelector);
      expect(hcIdx, `${view.relPath} debe definir fallback de alto contraste`).toBeGreaterThan(-1);

      const hcBlockEnd = content.indexOf('}', hcIdx);
      const hcRuleBlock = content.slice(hcIdx, hcBlockEnd);
      expect(hcRuleBlock).toContain('-webkit-text-fill-color: var(--text-primary);');
      expect(hcRuleBlock).toContain('color: var(--text-primary);');
    }
  });

  it('Aplica tipografía contorno en la muestra B&W de la Matriz de estilos de Showcase.svelte', () => {
    const showcaseContent = fs.readFileSync(
      path.resolve(rootDir, 'src/views/Showcase.svelte'),
      'utf-8',
    );
    expect(showcaseContent).toContain(".style-cell[data-style='bw'] .cell-title");
    expect(showcaseContent).toContain(
      ":global([data-contrast='high']) .style-cell[data-style='bw'] .cell-title",
    );
  });

  it('Elimina cualquier "//" decorativo en HTML y CSS de Showcase.svelte y usa figura geométrica', () => {
    const showcaseContent = fs.readFileSync(
      path.resolve(rootDir, 'src/views/Showcase.svelte'),
      'utf-8',
    );
    const scriptEnd = showcaseContent.indexOf('</script>');
    const styleStart = showcaseContent.indexOf('<style>');
    const styleEnd = showcaseContent.indexOf('</style>');

    expect(scriptEnd).toBeGreaterThan(-1);
    expect(styleStart).toBeGreaterThan(scriptEnd);
    expect(styleEnd).toBeGreaterThan(styleStart);

    const templatePart = showcaseContent.slice(scriptEnd + '</script>'.length, styleStart);
    const stylePart = showcaseContent.slice(styleStart, styleEnd);

    expect(templatePart).not.toContain('//');
    expect(stylePart).not.toContain('//');
    expect(templatePart).toContain('◆ again');
  });

  it('Cero literales hex, rgb()/rgba() o hsl()/hsla() fuera de tokens.css', () => {
    const nonTokenSourceFiles = getAllSourceFiles(srcDir).filter((p) => {
      const norm = p.split(path.sep).join('/');
      return !norm.endsWith('tokens.css') && !norm.endsWith('.test.ts');
    });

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

    expect(violations, 'Colores literales prohibidos encontrados fuera de tokens.css').toEqual([]);
  });
});

describe('WP35 UX Integration: Botón Ajustes único, contorno en Sidebar y cero "//"', () => {
  const rootDir = process.cwd();
  const srcDir = path.resolve(rootDir, 'src');

  it('TopBar.svelte no contiene botón hacia "settings" ni ariaLabel="Ajustes de CX Player"', () => {
    const topBarContent = fs.readFileSync(
      path.resolve(srcDir, 'lib/components/TopBar.svelte'),
      'utf-8',
    );
    expect(topBarContent).not.toContain("'settings'");
    expect(topBarContent).not.toContain('"settings"');
    expect(topBarContent).not.toContain('ariaLabel="Ajustes de CX Player"');
    expect(topBarContent).not.toContain('aria-label="Ajustes de CX Player"');
    expect(topBarContent).not.toContain('onOpenSettings');
  });

  it('Sidebar.svelte contiene el único botón de Ajustes y aplica tipografía contorno a .group-heading', () => {
    const sidebarContent = fs.readFileSync(
      path.resolve(srcDir, 'lib/components/Sidebar.svelte'),
      'utf-8',
    );

    const settingsMatches = sidebarContent.match(/selectNav\('settings'\)/g) ?? [];
    expect(settingsMatches).toHaveLength(1);
    expect(sidebarContent).toContain('<span class="nav-label">Ajustes</span>');

    const bwIdx = sidebarContent.indexOf(":global([data-style='bw']) .group-heading");
    expect(bwIdx).toBeGreaterThan(-1);
    const bwBlock = sidebarContent.slice(bwIdx, sidebarContent.indexOf('}', bwIdx));
    expect(bwBlock).toContain('text-transform: uppercase;');
    expect(bwBlock).toContain('-webkit-text-stroke:');
    expect(bwBlock).toContain('var(--text-primary)');
    expect(bwBlock).toContain('-webkit-text-fill-color: transparent;');

    const hcIdx = sidebarContent.indexOf(
      ":global([data-style='bw'][data-contrast='high']) .group-heading",
    );
    expect(hcIdx).toBeGreaterThan(-1);
    const hcBlock = sidebarContent.slice(hcIdx, sidebarContent.indexOf('}', hcIdx));
    expect(hcBlock).toContain('-webkit-text-stroke: 0;');
    expect(hcBlock).toContain('-webkit-text-fill-color: var(--text-primary);');
  });

  it('NowPlayingView.svelte incluye el minibotón de Ajustes (onOpenSettings) y pasa ontoggle={onToggleVisualizer} a VisualizerCanvas', () => {
    const nowPlayingContent = fs.readFileSync(
      path.resolve(srcDir, 'views/NowPlayingView.svelte'),
      'utf-8',
    );

    expect(nowPlayingContent).toContain('onOpenSettings?: () => void;');
    expect(nowPlayingContent).toContain('onToggleVisualizer?: () => void;');

    const actionsStart = nowPlayingContent.indexOf('<div class="nav-right-actions">');
    expect(actionsStart).toBeGreaterThan(-1);
    const actionsEnd = nowPlayingContent.indexOf('</header>', actionsStart);
    const actionsBlock = nowPlayingContent.slice(actionsStart, actionsEnd);

    expect(actionsBlock).toContain('ariaLabel="Ajustes de CX Player"');
    expect(actionsBlock).toContain('onclick={onOpenSettings}');
    expect(actionsBlock).toContain('<Icon name="gear"');

    expect(nowPlayingContent).toContain(
      '<VisualizerCanvas mode={visualizerMode} {isPlaying} ontoggle={onToggleVisualizer} />',
    );
  });

  it('Cero "//" decorativos en CSS (content:) ni plantillas HTML de src/lib/components/*.svelte y src/views/*.svelte', () => {
    const svelteFiles = [
      ...getAllSourceFiles(path.resolve(srcDir, 'lib/components'), ['.svelte']),
      ...getAllSourceFiles(path.resolve(srcDir, 'views'), ['.svelte']),
    ];

    expect(svelteFiles.length).toBeGreaterThan(0);

    const violations: { file: string; area: 'css' | 'html'; line: string }[] = [];

    for (const file of svelteFiles) {
      const content = fs.readFileSync(file, 'utf-8');
      const rel = path.relative(rootDir, file).split(path.sep).join('/');

      // 1. Revisar bloques <style>...</style> (ignorando comentarios /* ... */ y URLs ://)
      const styleRegex = /<style(?:\s[^>]*)?>([\s\S]*?)<\/style>/g;
      let styleMatch: RegExpExecArray | null;
      while ((styleMatch = styleRegex.exec(content)) !== null) {
        const cssBody = styleMatch[1]
          .replace(/\/\*[\s\S]*?\*\//g, '')
          .replace(/:\/\//g, 'URL_PROTO');
        for (const rawLine of cssBody.split(/\r?\n/)) {
          if (rawLine.includes('//') || /content\s*:[^;]*\/\//.test(rawLine)) {
            violations.push({ file: rel, area: 'css', line: rawLine.trim() });
          }
        }
      }

      // 2. Revisar plantilla HTML (sin <script> ni <style>, ignorando URLs :// y comentarios //)
      const templateBody = content
        .replace(/<script(?:\s[^>]*)?>[\s\S]*?<\/script>/g, '')
        .replace(/<style(?:\s[^>]*)?>[\s\S]*?<\/style>/g, '')
        .replace(/<!--[\s\S]*?-->/g, '')
        .replace(/:\/\//g, 'URL_PROTO');

      for (const rawLine of templateBody.split(/\r?\n/)) {
        const trimmed = rawLine.trim();
        if (trimmed.startsWith('//')) continue;
        if (trimmed.includes('//')) {
          violations.push({ file: rel, area: 'html', line: trimmed });
        }
      }
    }

    expect(violations, 'Se encontraron "//" decorativos en CSS o plantillas HTML').toEqual([]);
  });

  it('En vistas filtradas, App.svelte encierra collection-filter-bar y LibraryView en un contenedor flex con min-height: 0 para no recortar .batch-action-bar', () => {
    const appSvelte = fs.readFileSync(path.resolve(srcDir, 'App.svelte'), 'utf-8');
    expect(appSvelte).toContain('<div class="library-stage">');
    expect(appSvelte).toContain('<div class="library-stage-body">');
    expect(appSvelte).toMatch(
      /\.library-stage\s*\{[^}]*display:\s*flex;[^}]*flex-direction:\s*column;[^}]*height:\s*100%;[^}]*min-height:\s*0;/s,
    );
    expect(appSvelte).toMatch(
      /\.library-stage-body\s*\{[^}]*flex:\s*1\s+1\s+0%;[^}]*min-height:\s*0;/s,
    );
    expect(appSvelte).toMatch(/\.collection-filter-bar\s*\{[^}]*flex-shrink:\s*0;/s);

    const librarySvelte = fs.readFileSync(
      path.resolve(srcDir, 'views/LibraryView.svelte'),
      'utf-8',
    );
    expect(librarySvelte).toMatch(
      /\.batch-action-bar\s*\{[^}]*max-width:\s*calc\(100%\s*-\s*var\(--space-6\)\);[^}]*flex-wrap:\s*wrap;/s,
    );
    expect(librarySvelte).toContain('manualPlaylists');
    expect(librarySvelte).toContain('batch-playlist-menu');
    expect(appSvelte).toContain('onBatchAddToPlaylist={handleBatchAddToPlaylist}');
  });
});
