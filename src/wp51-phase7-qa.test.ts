import { describe, expect, it } from 'vitest';

// @ts-expect-error fs is provided by node runtime in vitest
import * as fs from 'node:fs';
// @ts-expect-error path is provided by node runtime in vitest
import * as path from 'node:path';

import {
  DEFAULT_SETTINGS,
  IPC_EVENTS,
  eqListPresets,
  playerNext,
  playerPlayTracks,
  queueAdd,
  queueGet,
  queueSetRepeatN,
} from './lib/ipc';
import { defaultWrappedYear } from './views/DiscoverView.svelte';
import { WRAPPED_MAX_YEARS } from './views/WrappedView.svelte';

declare const process: { cwd: () => string };

const ROOT = process.cwd();
const HASH = String.fromCharCode(35);

function read(rel: string): string {
  return fs.readFileSync(path.resolve(ROOT, rel), 'utf-8');
}

function rel(file: string): string {
  return path.relative(ROOT, file).split(path.sep).join('/');
}

function walk(dir: string, exts: string[]): string[] {
  const out: string[] = [];
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) out.push(...walk(full, exts));
    else if (exts.some((e) => entry.name.endsWith(e))) out.push(full);
  }
  return out;
}

/** Nombres de comando de las tablas `| \`cmd\` | … |` de una sección del contrato. */
function contractCommands(section: string): string[] {
  return Array.from(section.matchAll(/^\|\s*`([a-z0-9_]+)`\s*\|/gm), (m: RegExpMatchArray) => m[1]);
}

function sectionBetween(text: string, start: string, end: string): string {
  const from = text.indexOf(start);
  const to = text.indexOf(end, from + start.length);
  expect(from, `sección "${start}"`).toBeGreaterThanOrEqual(0);
  expect(to, `fin de sección "${end}"`).toBeGreaterThan(from);
  return text.slice(from, to);
}

const IPC_MD = read('docs/contracts/ipc.md');
const SRC_FILES = walk(path.resolve(ROOT, 'src'), ['.svelte', '.ts', '.css']).filter(
  (f) => !f.endsWith('.test.ts'),
);

describe('WP51 · 1. Paridad de contrato (ipc.md §3/§3.1/§3.2/§4)', () => {
  const v2 = contractCommands(sectionBetween(IPC_MD, '## 3. Comandos Tauri', '### 3.1'));
  const v3 = contractCommands(sectionBetween(IPC_MD, '### 3.1 Comandos v3', '### 3.2'));
  const v4 = contractCommands(sectionBetween(IPC_MD, '### 3.2 Comandos v4', '### 3.3'));
  const v5 = contractCommands(sectionBetween(IPC_MD, '### 3.3 Comandos v5', '### 3.4'));
  const v6 = contractCommands(sectionBetween(IPC_MD, '### 3.4 Comandos v6', '## 4. Eventos'));
  const contract = new Set([...v2, ...v3, ...v4, ...v5, ...v6]);

  const libRs = read('src-tauri/src/lib.rs');
  const handlerBlock = libRs.slice(libRs.indexOf('generate_handler!['));
  const handlers = new Set(
    Array.from(
      handlerBlock.slice(0, handlerBlock.indexOf(']')).matchAll(/commands::(?:\w+::)?(\w+),/g),
      (m) => m[1],
    ),
  );

  const ipcDir = path.resolve(ROOT, 'src/lib/ipc');
  const wrappers = new Set<string>();
  for (const file of walk(ipcDir, ['.ts'])) {
    for (const m of read(rel(file)).matchAll(/invoke(?:<[^>]*>)?\(\s*'([a-z0-9_]+)'/g)) {
      wrappers.add(m[1]);
    }
  }

  it('el contrato no repite comandos y lista los 60 v2 + 40 v3 + 8 v4 + 5 v5 + 8 v6', () => {
    expect(v2.length).toBe(60);
    expect(v3.length).toBe(40);
    expect(v4.length).toBe(8);
    expect(v5.length).toBe(5);
    expect(v6.length).toBe(8);
    expect(v5).toContain('tracks_metadata_autofill');
    expect(v5).toContain('stats_daily_activity');
    expect(v5).toContain('library_storage_summary');
    expect(v6).toContain('lyrics_fetch_rich');
    expect(v6).toContain('artwork_get_animated');
    expect(v6).toContain('online_search');
    expect(v6).toContain('online_play_stream');
    expect(v6).toContain('track_delete_file');
    expect(new Set(v2).size).toBe(v2.length);
    expect(new Set(v3).size).toBe(v3.length);
    expect(new Set(v4).size).toBe(v4.length);
    expect(new Set(v6).size).toBe(v6.length);
    expect(contract.size).toBe(v2.length + v3.length + v4.length + v5.length + v6.length);
    expect(v3).toContain('library_remove_tracks');
    expect(v3).toContain('library_counts');
    expect(v3).toContain('tracks_query_ids');
    expect(v3).toContain('subsonic_server_status');
    expect(v4).toContain('download_tools_status');
    expect(v4).toContain('download_clear_history');
  });

  it('generate_handler! registra exactamente los comandos del contrato (v2 + v3 + v4)', () => {
    expect([...handlers].sort()).toEqual([...contract].sort());
  });

  it('cada comando del contrato tiene un wrapper TS en src/lib/ipc/ y no hay invocaciones ajenas', () => {
    expect([...wrappers].sort()).toEqual([...contract].sort());
  });

  it('IPC_EVENTS coincide 1:1 con la tabla de eventos de §4 (incluidos v4)', () => {
    const section = IPC_MD.slice(IPC_MD.indexOf('## 4. Eventos'));
    const events = Array.from(
      section.matchAll(/^\|\s*`([a-z]+:\/\/[a-z-]+)`/gm),
      (m: RegExpMatchArray) => m[1],
    );
    expect(events.length).toBeGreaterThan(0);
    expect(events).toContain('download://progress');
    expect(events).toContain('download://tools');
    expect(Object.values(IPC_EVENTS).sort()).toEqual([...events].sort());
  });

  it('los eventos emitidos por Rust están en §4 (excepción documentada: os://cli-files, WP13)', () => {
    const emitted = new Set<string>();
    for (const file of walk(path.resolve(ROOT, 'src-tauri/src'), ['.rs'])) {
      for (const m of read(rel(file)).matchAll(/"([a-z]+:\/\/[a-z-]+)"/g)) emitted.add(m[1]);
    }
    const known = new Set<string>([...Object.values(IPC_EVENTS), 'os://cli-files']);
    expect([...emitted].filter((e) => !known.has(e))).toEqual([]);
    for (const e of Object.values(IPC_EVENTS)) {
      expect(emitted.has(e), e).toBe(true);
    }
  });

  it('§2.14 aclara que MoodbarData es segmento-mayor', () => {
    expect(IPC_MD).toContain('segmento-mayor');
    expect(IPC_MD).toContain('[g0, m0, a0, g1, m1, a1');
  });
});

describe('WP51 · 2. Auditoría AGENTS.md', () => {
  it('ningún @tauri-apps/* fuera de src/lib/ipc/', () => {
    const offenders = SRC_FILES.filter((f) => !rel(f).startsWith('src/lib/ipc/')).filter((f) =>
      /from\s+['"]@tauri-apps\//.test(fs.readFileSync(f, 'utf-8')),
    );
    expect(offenders.map(rel)).toEqual([]);
  });

  it('ningún color literal fuera de tokens.css ni animación de box-shadow', () => {
    const hex = new RegExp(HASH + '[0-9a-fA-F]{3,8}\\b');
    const color = /\b(?:rgba?|hsla?)\(\s*\d+/i;
    const shadowAnim = /transition(?:-property)?\s*:[^;{}]*box-shadow/i;
    const bad: string[] = [];
    for (const f of SRC_FILES) {
      if (f.endsWith('tokens.css')) continue;
      const text = fs.readFileSync(f, 'utf-8');
      if (hex.test(text) || color.test(text)) bad.push(`${rel(f)}: color literal`);
      if (shadowAnim.test(text)) bad.push(`${rel(f)}: transition box-shadow`);
      for (const kf of text.matchAll(/@keyframes\s+[^{]+\{[\s\S]*?\}\s*\}/g)) {
        if (/box-shadow/.test(kf[0])) bad.push(`${rel(f)}: @keyframes box-shadow`);
      }
    }
    expect(bad).toEqual([]);
  });

  it('Svelte 5 estricto: sin export let, $: ni createEventDispatcher', () => {
    const bad: string[] = [];
    for (const f of SRC_FILES.filter((x) => x.endsWith('.svelte'))) {
      const text = fs.readFileSync(f, 'utf-8');
      const script = Array.from(
        text.matchAll(/<script[^>]*>([\s\S]*?)<\/script>/g),
        (m: RegExpMatchArray) => m[1],
      );
      for (const s of script) {
        if (/\bexport\s+let\b/.test(s)) bad.push(`${rel(f)}: export let`);
        if (/^\s*\$:/m.test(s)) bad.push(`${rel(f)}: $:`);
        if (/createEventDispatcher/.test(s)) bad.push(`${rel(f)}: createEventDispatcher`);
      }
    }
    expect(bad).toEqual([]);
  });

  it('motor de audio: sin .unwrap()/.expect() y lock() solo en la excepción revisada', () => {
    const audioDir = path.resolve(ROOT, 'src-tauri/src/audio');
    const locks: string[] = [];
    const bad: string[] = [];
    for (const f of walk(audioDir, ['.rs'])) {
      if (/[\\/]tests(_\w+)?\.rs$/.test(f)) continue;
      let text = fs.readFileSync(f, 'utf-8');
      const testMod = text.search(/#\[cfg\(test\)\]\s*mod\s/);
      if (testMod >= 0) text = text.slice(0, testMod);
      const code = text
        .split('\n')
        .filter((l: string) => !l.trim().startsWith('//'))
        .join('\n');
      if (/\.unwrap\(\)|\.expect\(/.test(code)) bad.push(rel(f));
      const count = code.match(/\.lock\(\)/g)?.length ?? 0;
      for (let i = 0; i < count; i += 1) locks.push(rel(f));
    }
    expect(bad).toEqual([]);
    // Revisión documentada (docs/perf.md): `audio_path` (Mutex<AudioPathInfo>) se publica desde el
    // hilo de control `cx-audio` y se lee desde comandos; nunca desde el callback de salida.
    expect(locks).toEqual(['src-tauri/src/audio/engine.rs', 'src-tauri/src/audio/engine.rs']);
    const engine = read('src-tauri/src/audio/engine.rs');
    expect(engine).toMatch(/fn publish_audio_path[\s\S]*?self\.audio_path\.lock\(\)/);
    expect(engine).toMatch(/fn audio_path_snapshot[\s\S]*?self\.audio_path\.lock\(\)/);
  });

  it('SQLite nunca desde src-tauri/src/audio/', () => {
    for (const f of walk(path.resolve(ROOT, 'src-tauri/src/audio'), ['.rs'])) {
      expect(/rusqlite|crate::db\b/.test(fs.readFileSync(f, 'utf-8')), rel(f)).toBe(false);
    }
  });
});

describe('WP51 · 3. Privacidad', () => {
  it('con los ajustes por defecto ninguna función de red nueva de la Fase 7 está activa', () => {
    expect(DEFAULT_SETTINGS.lyricsAutoFetch).toBe(false);
    expect(DEFAULT_SETTINGS.coverAutoFetch).toBe(false);
    expect(DEFAULT_SETTINGS.discordRpc).toBe(false);
    expect(DEFAULT_SETTINGS.scrobbleListenbrainz).toBe(false);
    expect(DEFAULT_SETTINGS.scrobbleLastfm).toBe(false);
    expect(DEFAULT_SETTINGS.subsonicServer?.enabled).toBe(false);
    expect(DEFAULT_SETTINGS.subsonicServer?.bindLan).toBe(false);
    expect(DEFAULT_SETTINGS.globalShortcutsEnabled).toBe(false);
    expect(DEFAULT_SETTINGS.downloads?.enabled).toBe(false);
    expect(DEFAULT_SETTINGS.downloads?.disclaimerAccepted).toBe(false);

    const state = read('src-tauri/src/state.rs');
    for (const field of [
      'lyrics_auto_fetch: false',
      'cover_auto_fetch: false',
      'discord_rpc: false',
      'scrobble_listenbrainz: false',
      'scrobble_lastfm: false',
    ]) {
      expect(state, field).toContain(field);
    }
  });

  it('las descargas automáticas de letras y portadas dependen de su ajuste', () => {
    const visual = read('src/lib/stores/visual.svelte.ts');
    expect(visual).toContain('settingsStore.settings.lyricsAutoFetch === true');
    expect(visual).toContain('settingsStore.settings.coverAutoFetch === true');
  });

  it('no hay secretos versionados (credenciales solo vía option_env!)', () => {
    const secret =
      /BEGIN [A-Z ]*PRIVATE KEY|ghp_[A-Za-z0-9]{20}|AKIA[0-9A-Z]{16}|sk-[A-Za-z0-9]{20,}|(?:api_?key|secret|password)\s*[:=]\s*['"][A-Za-z0-9]{16,}['"]/i;
    const files = [
      ...walk(path.resolve(ROOT, 'src'), ['.ts', '.svelte']),
      ...walk(path.resolve(ROOT, 'src-tauri/src'), ['.rs']),
      path.resolve(ROOT, 'src-tauri/tauri.conf.json'),
    ];
    expect(files.filter((f) => secret.test(fs.readFileSync(f, 'utf-8'))).map(rel)).toEqual([]);
    expect(read('src-tauri/src/integrations/scrobble.rs')).toContain(
      'option_env!("CX_LASTFM_API_KEY")',
    );
  });
});

describe('WP51 · Pendientes cerrados', () => {
  it('TrackPatch: null = borrar con deserialize_with de doble opción', () => {
    const state = read('src-tauri/src/state.rs');
    const patch = state.slice(state.indexOf('pub struct TrackPatch'));
    const body = patch.slice(0, patch.indexOf('\n}'));
    const fields = body.match(/pub \w+: Option<Option</g) ?? [];
    const doubles = body.match(/deserialize_with = "double_option"/g) ?? [];
    expect(fields.length).toBe(16);
    expect(doubles.length).toBe(fields.length);
  });

  it('los llamadores ya no usan la cadena vacía para vaciar sort tags', () => {
    const drawer = read('src/lib/components/TrackInfoDrawer.svelte');
    const batch = read('src/lib/components/BatchEditModal.svelte');
    expect(drawer).toContain('patch[field] = next || null');
    for (const f of ['artistSort', 'albumSort', 'albumArtistSort']) {
      expect(batch).toContain(`patch.${f} = ${f}Value.trim() || null;`);
    }
    // BatchEditModal solo envía los campos marcados (el resto queda ausente = sin cambio).
    expect(batch).toContain('const patch: TrackPatch = {};');
  });

  it('presets EQ de los mocks = builtin de repo_extras.rs', async () => {
    const rs = read('src-tauri/src/db/repo_extras.rs');
    const block = rs.slice(
      rs.indexOf('const BUILTIN_PRESETS'),
      rs.indexOf('];', rs.indexOf('const BUILTIN_PRESETS')),
    );
    const names = Array.from(block.matchAll(/"([^"]+)"/g), (m: RegExpMatchArray) => m[1]);
    const presets = (await eqListPresets()).filter((p) => p.source === 'builtin');
    expect(presets.map((p) => p.name)).toEqual(names);
    const voz = presets.find((p) => p.name === 'Voz');
    expect(voz?.preampDb).toBe(-4);
    expect(voz?.bands.map((b) => b.gainDb)).toEqual([-3, -2, -1, 0, 2, 4, 4, 2, 0, -1]);
    expect(voz?.bands.every((b) => b.q === 1.41)).toBe(true);
  });

  it('tarjeta Wrapped: año de la escucha más reciente, o el actual sin historial', () => {
    const now = new Date(2026, 5, 15).getTime() / 1000;
    expect(defaultWrappedYear(now)).toBe(2026);
    expect(defaultWrappedYear(now, null)).toBe(2026);
    expect(defaultWrappedYear(now, new Date(2025, 10, 1).getTime() / 1000)).toBe(2025);
    const tooOld = new Date(2026 - WRAPPED_MAX_YEARS, 0, 10).getTime() / 1000;
    expect(defaultWrappedYear(now, tooOld)).toBe(2026);
  });

  it('mock de queueAdd: afterLastInserted encadena y repeatN se conserva como en el backend', async () => {
    await playerPlayTracks([1, 2, 3, 4], 0);
    let q = await queueAdd([10], 'next');
    expect(q.trackIds).toEqual([1, 10, 2, 3, 4]);
    expect(q.lastInsertedIndex).toBe(1);
    q = await queueAdd([11, 12], 'afterLastInserted');
    expect(q.trackIds).toEqual([1, 10, 11, 12, 2, 3, 4]);
    expect(q.lastInsertedIndex).toBe(3);
    q = await queueAdd([13], 'end');
    expect(q.lastInsertedIndex).toBe(3);
    q = await queueAdd([14], 'next');
    expect(q.trackIds.slice(0, 3)).toEqual([1, 14, 10]);
    expect(q.lastInsertedIndex).toBe(1);

    await queueSetRepeatN(3);
    expect((await queueGet()).repeatN).toBe(3);
    await playerNext();
    expect((await queueGet()).repeatN).toBeNull();

    await playerPlayTracks([5, 6], 1);
    q = await queueGet();
    expect(q.lastInsertedIndex).toBeNull();
    q = await queueAdd([7], 'afterLastInserted');
    expect(q.trackIds).toEqual([5, 6, 7]);
  });

  it('esquemas generados de Tauri versionados (global-shortcut) y fuera de prettier', () => {
    expect(read('src-tauri/gen/schemas/desktop-schema.json')).toContain('global-shortcut:');
    expect(read('.prettierignore')).toMatch(/^src-tauri\/gen\/$/m);
  });
});

describe('WP51 · 7. Versión coherente', () => {
  it('package.json, tauri.conf.json, Cargo.toml y Cargo.lock comparten versión', () => {
    const version: string = JSON.parse(read('package.json')).version;
    expect(version).toMatch(/^\d+\.\d+\.\d+$/);
    const escaped = version.split('.').join('\\.');
    expect(JSON.parse(read('src-tauri/tauri.conf.json')).version).toBe(version);
    expect(read('src-tauri/Cargo.toml')).toMatch(new RegExp(`^version = "${escaped}"\\r?$`, 'm'));
    expect(read('src-tauri/Cargo.lock')).toMatch(
      new RegExp(`name = "cx-player"\\r?\\nversion = "${escaped}"`),
    );
  });
});
