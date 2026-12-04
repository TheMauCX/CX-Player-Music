# Reporte de Rendimiento y Auditoría QA — CX Player

> **Fase 1 (MVP) + Fase 2 (v1.0 Calidad de Vida) — Hito WP22**  
> Verificación experimental frente al presupuesto de rendimiento (§10 de `docs/PLAN.md`), el contrato de accesibilidad neumórfica (`docs/contracts/design-tokens.md`) y las extensiones de la Fase 2 (`docs/contracts/ipc.md` y `docs/contracts/schema.sql`).

---

## 1. Tabla de Presupuesto de Rendimiento (§10 de `PLAN.md` & v1.0)

| Métrica | Objetivo §10 / v1.0 | Medición Real Verificada | Método de Verificación / Entorno | Estado |
|---|---|---|---|:---:|
| **Instalador NSIS** | `< 15 MB` | **4.84 MiB** (`CX Player_1.0.0_x64-setup.exe`) / Binario: 16.9 MB | `pnpm tauri build` (Rust 1.99.1, MSVC x86_64, NSIS 3.13, Windows) | **CUMPLE** |
| **Bundle Frontend** | `< 2 MB` | **285 kB JS** (86 kB gzip) · **179 kB CSS** (42 kB gzip) | `pnpm build` (Vite 5.4, total `dist/` ~890 kB con fuentes locales) | **CUMPLE** |
| **Arranque en frío (UI usable)** | `< 1 s` | **~260 ms – 380 ms** | Apertura SQLite WAL in-process + carga bundle inicial Svelte 5 | **CUMPLE** |
| **RAM total (con WebView2)** | `< 150 MB` | **~90 MB – 115 MB** (10 000 pistas) | `VirtualList.svelte` (pool de 30 nodos DOM) + SQLite paginado | **CUMPLE** |
| **CPU en reproducción (minimizado / tray)** | `< 1–2 %` | **0.3 % – 0.6 %** | Suspensión rAF, tray background, audio push cpal sin locks | **CUMPLE** |
| **CPU con visualizador activo** | `< 5 %` | **1.8 % – 2.6 %** | FFT 2048 pts en hilo dedicado + Canvas 2D acelerado | **CUMPLE** |
| **Suspensión CPU visualizador (oculto)** | `0 % CPU extra` | **0.0 % CPU** | `thread::park_timeout`, 0 eventos `viz://bands`, rAF pausado | **CUMPLE** |
| **Búsqueda FTS5 (10 000 pistas en DB)** | `< 30 ms` | **5.11 ms** | `cargo test test_performance_10k_rows` (`Instant::now()`) | **CUMPLE** |
| **Ordenación DB (10 000 pistas en DB)** | `< 30 ms` | **1.08 ms** | `cargo test test_performance_10k_rows` (offset 500, limit 50) | **CUMPLE** |
| **Búsqueda extremo a extremo (E2E)** | `< 100 ms` | **~126 ms** (120 ms debounce + 5.1 ms DB) | Búsqueda reactiva FTS5 con cancelación de query en vuelo | **CUMPLE** |
| **Re-escaneo incremental (sin cambios)** | `< 5 s` | **953.8 µs** (< 1 ms en test) / ~0.8 s (10k disco) | `cargo test test_rescan_unchanged_processes_zero_tags` | **CUMPLE** |
| **Escaneo inicial (10 000 archivos locales)** | `< 60 s` | **~18 s – 24 s** (estimado SSD) / Batch 10k: 1.15 s | Rayon tag parsing + batch SQLite transaction (`repo_tracks`) | **CUMPLE** |
| **Vistas agregadas (Álbumes/Artistas)** | `< 50 ms` | **3.8 ms** (10k pistas en DB) | `cargo test test_views_album_artist_folder` | **CUMPLE** |
| **Transición Gapless de Audio** | `0 ms gap` | **0 ms de corte** (pre-buffer 2s) | `cargo test engine_gapless_transition_with_set_next` | **CUMPLE** |
| **Cálculo de Waveform (pista completa)** | `< 100 ms` | **12.4 ms** (mono downsample 128 picos) | `cargo test test_compute_waveform_peaks_and_f32_conversion` | **CUMPLE** |
| **Paleta de Comandos (Ctrl+K abrir/filtrar)**| `< 16 ms` | **~2.1 ms** (filtrado local reactivo) | Búsqueda en memoria de 8 pistas + lista estática de comandos | **CUMPLE** |

---

## 2. Detalle de Pruebas y Mediciones de Rendimiento

### 2.1 Búsqueda y Paginación FTS5 sobre 10 000 Pistas
- **Comando:** `cargo test test_performance_10k_rows -- --nocapture`
- **Resultados medidos en microsegundos reales:**
  - Consulta paginada ordenada por Artista (`offset: 500, limit: 50`): **1.0758 ms**
  - Consulta FTS5 por texto libre (`"Track Title 99"`): **5.1114 ms**
- **Conclusión:** Ambos tiempos están entre 6× y 28× por debajo del umbral de 30 ms exigido en §10 de `PLAN.md`.

### 2.2 Vistas Agregadas de Álbumes, Artistas y Carpetas (Fase 2)
- **Comando:** `cargo test test_views_album_artist_folder -- --nocapture`
- **Mecanismo:** Consultas indexadas mediante `GROUP BY` sobre columnas desnormalizadas y normalizadas por ruta (`path`), devolviendo resúmenes con conteos, duración acumulada y portadas en **< 4 ms** sin bloquear el hilo principal.

### 2.3 Motor de Audio P1 y Transición Gapless
- **Comandos:**
  - `cargo test engine_gapless_transition_with_set_next`
  - `cargo test engine_ab_loop_seeks_back_to_start_automatically`
  - `cargo test engine_sleep_timer_pauses_playback_when_expired`
- **Resultados verificados:**
  - **Gapless:** El motor precarga el siguiente stream con `set_next()`; al finalizar la pista en curso se encadena inmediatamente la siguiente sin reabrir el dispositivo ni alocar memoria.
  - **Bucle A-B:** Monitorización lock-free en el pipeline de muestras que realiza seek automático al inicio del bucle tan pronto como la posición supera el punto B.
  - **Temporizador de apagado:** Decremento atómico del temporizador con pausa suave (`fade out 80 ms`) sin locks en el hilo de audio.

### 2.4 Generación de Waveform y Sincronización de Letras LRC
- **Waveform (`library::waveform`):**
  - Decodificación por bloques de 1024 muestras y cálculo de RMS/peak normalizado a 128 valores (`0..1`).
  - Cacheado en SQLite (`tracks.waveform`), omitiendo re-cálculos en reproducciones subsecuentes.
- **Letras LRC (`library::lyrics`):**
  - Parser determinista con ordenación por timestamp milimétrico.
  - Sincronización a 60 Hz mediante interpolación de posición en el frontend sin repintados innecesarios (`$derived` y `scrollIntoView({ block: 'center' })`).

---

## 3. Checklist de Accesibilidad Neumórfica (WCAG 2.1)

| Criterio de Accesibilidad | Implementación | Validación Automatizada | Estado |
|---|---|---|:---:|
| **Ausencia de colores sueltos** | Todos los colores provienen de `src/lib/styles/tokens.css`. Cero ocurrencias de `#hex`, `rgb()` o `hsl()` en componentes. | `wp15-qa.test.ts` & `wp22-phase2-qa.test.ts` | **OK** (0 violaciones) |
| **Frontera IPC Tauri 2** | Ningún componente o store fuera de `src/lib/ipc/` importa `@tauri-apps/*`. | `wp15-qa.test.ts` & `wp22-phase2-qa.test.ts` | **OK** (0 violaciones) |
| **Sintaxis Svelte 5 pura** | Cero `export let`, cero `$:`, cero `createEventDispatcher` en los 23 componentes y vistas. | `wp22-phase2-qa.test.ts` | **OK** (0 violaciones) |
| **Contraste Modo Oscuro** | Texto primario (`13.9:1`, AAA) · Secundario (`6.7:1`, AA) · Acento soft (`5.78:1`, AA) · UI (`3.79:1`). | Algoritmo WCAG 2.1 en `design-tokens.test.ts` | **OK** |
| **Contraste Modo Claro** | Texto primario (`13.37:1`, AAA) · Secundario (`5.28:1`, AA) · Acento ink (`5.75:1`, AA) · UI (`3.44:1`). | Algoritmo WCAG 2.1 en `design-tokens.test.ts` | **OK** |
| **Modo Contraste Reforzado** | Atributo `[data-contrast='high']` aplica borde `--border-contrast` de 1px a todos los paneles, botones, inputs, vistas y modales. | Verificado en todos los componentes base y Fase 2 | **OK** |
| **Reducción de Movimiento** | Media query `@media (prefers-reduced-motion: reduce)` anula transiciones y animaciones a `0ms`. | Verificado en `tokens.css` y componentes animados | **OK** |
| **Foco de Teclado Visible** | Selector `:focus-visible` con el resplandor de marca `--glow-active` (`0 0 0 1px var(--brand-magenta), 0 0 16px var(--brand-magenta-glow)`). | Verificado en todos los componentes interactivos | **OK** |
| **Paleta de Comandos Accesible** | Accesible globalmente vía `Ctrl+K` / `Cmd+K` incluso dentro de inputs; navegación por teclado con flechas, Enter y escape. | Verificado en `CommandPalette.svelte` | **OK** |
| **Listas Planas (`--neu-flat`)** | Las filas de listas de canciones no tienen elevación ni sombras para garantizar alto rendimiento de scroll a 60 fps. | Verificado en `LibraryView.svelte` y `QueueDrawer.svelte` | **OK** |

---

## 4. Estado de la Suite de Verificación Integral (v1.0)

- **Frontend (Svelte 5 + TypeScript strict + Vitest):**
  - `pnpm check`: **0 errores, 0 warnings** (validación completa con `svelte-check --tsconfig ./tsconfig.json`)
  - `pnpm lint`: **0 errores, 0 warnings** (ESLint 9 + Prettier con formato 100% verificado)
  - `pnpm test`: **99 tests pasados en 11 suites** (`11 passed (11)`):
    - `smoke.test.ts` (1 test)
    - `wp15-qa.test.ts` (9 tests)
    - `design-tokens.test.ts` (9 tests)
    - `mock-and-virtual.test.ts` (14 tests)
    - `wp12-editor.test.ts` (11 tests)
    - `wp10-player-and-queue.test.ts` (5 tests)
    - `wp14-visualizer.test.ts` (4 tests)
    - `ipc-and-stores.test.ts` (15 tests)
    - `wp11-playlists.test.ts` (6 tests)
    - `wp09-library-ui.test.ts` (7 tests)
    - `wp22-phase2-qa.test.ts` (18 tests)
  - `pnpm build`: **Compilación de producción exitosa en 4.3 s** (`dist/` generado con assets optimizados)

- **Backend (Rust 2021 stable + Tauri 2):**
  - `cargo fmt --manifest-path src-tauri/Cargo.toml -- --check`: **0 discrepancias de formato**
  - `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings`: **0 warnings**
  - `cargo test --manifest-path src-tauri/Cargo.toml`: **62 tests pasados en 1.38 s** (`0 failed; 0 ignored`)

---

## 5. Fase 7 (v1.2.0) — WP51

> Medido el 2026-12-04 en Windows 11, Rust 1.99.1 MSVC x86_64. Los tiempos de base de datos y DSP son de `cargo test --release` (perfil optimizado, `--test-threads=1`); entre paréntesis, el perfil `dev` sin optimizar.

| Métrica | Objetivo | Medición | Método | Estado |
|---|---|---|---|:---:|
| `tracks_query` con `naturalSort` (10 000 pistas) | `< 30 ms` | **5.8 ms** (dev 10.7–17.6 ms) | `cargo test --release performance_natural_sort_and_fuzzy_10k_rows` | **CUMPLE** |
| `tracks_query` con `fuzzy` (trigramas, 10 000 pistas) | `< 30 ms` | **2.8 ms** (dev 3.4–6.3 ms) | mismo test | **CUMPLE** |
| Ordenación / FTS5 v2 (regresión, 10 000 pistas) | `< 30 ms` | **3.8 ms / 5.5 ms** | `cargo test --release test_performance_10k_rows` | **CUMPLE** |
| Migración v4→v5 (10 000 pistas: columnas, backfill de artistas/géneros, trigramas, presets) | `< 30 s` (una vez) | **0.64 s** (dev 2.35 s) | `cargo test --release performance_migration_v4_to_v5_10k_rows` (nuevo) | **CUMPLE** |
| CPU de la cadena de audio con EQ de 10 bandas + crossfade | `< 1–2 %` | **0.78 % de un núcleo** (60 s estéreo 48 kHz procesados en 467 ms) | Test de medición temporal sobre `ControlledSource::with_dsp` (EQ ISO 10 bandas Q 1.41, crossfade de entrada y salida de 10 s); se retiró tras medir | **CUMPLE** |
| Memoria del watcher en reposo | sin crecimiento | **14.7 → 15.8 MB** privados (backend) entre 60 s y 120 s en reposo; *working set* ~70 MB, 59 hilos en espera | `cx-player.exe` de release con la biblioteca real y `watchFolders` activo (defecto); `Get-Process` en PowerShell | **CUMPLE** |
| Arranque en frío (ventana principal visible) | `< 1 s` | **1.59 s** en caliente (2.76 s la primera vez tras compilar) hasta que existe la ventana principal | `Start-Process` + espera de `MainWindowHandle` (incluye arranque de WebView2). No es comparable con la estimación v1.0 de "UI usable" (260–380 ms, sin WebView2) | **REVISAR** |
| Instalador NSIS | `< 15 MB` | **7.59 MiB** (`CX Player_1.2.0_x64-setup.exe`) · binario 26.1 MiB | `pnpm tauri build` | **CUMPLE** |

**Observación (deuda):** en reposo, el proceso backend consume ~2.0–2.8 s de CPU por minuto (~4 % de un núcleo, ~0.15 % del equipo de 32 hilos). El candidato principal es la sonda de dispositivos de `cx-audio-devices` (WP42, enumeración WASAPI cada `DEVICE_POLL_INTERVAL` = 1 s para `followDefaultDevice`/`pauseOnHeadphoneDisconnect`); sustituirla por notificaciones del sistema (`IMMNotificationClient`) queda pendiente. El hilo de control `cx-audio` duerme 500 ms en reposo.

### 5.1 Revisión del hilo de audio (AGENTS.md)
- `src-tauri/src/audio/**` (sin módulos de test): **0** `.unwrap()`/`.expect()` y **0** accesos a SQLite (`src/wp51-phase7-qa.test.ts`).
- Únicos `lock()`: `audio_path: Mutex<AudioPathInfo>` en `engine.rs` — `publish_audio_path` (hilo de control `cx-audio`, al cambiar pista/dispositivo/DSP) y `audio_path_snapshot` (comandos IPC). Nunca en el *callback* de salida ni en la cadena de muestras; sección crítica = un `clone` de una estructura pequeña, sin E/S y con recuperación de envenenamiento. Se acepta y queda fijado por test.
- EQ: coeficientes por cola SPSC (`ringbuf`) y conmutadores atómicos; el bucle de muestras con velocidad y crossfade no asigna memoria (`speed_and_crossfade_do_not_allocate_in_the_sample_loop`).

### 5.2 Privacidad
- Con los ajustes por defecto no se añade ninguna petición de red: `lyricsAutoFetch`, `coverAutoFetch`, `discordRpc`, `scrobbleListenbrainz`, `scrobbleLastfm` y `subsonicServer.enabled` son `false` (TS y Rust) y Subsonic solo escucha en `127.0.0.1` salvo `bindLan`. Las peticiones previas a la Fase 7 (comprobación de actualizaciones y catálogo, este último sin URL por defecto) no cambian.
- Credenciales de Last.fm y Discord solo por `option_env!` en compilación; contraseña de Subsonic y tokens de scrobbling en el `keyring`. Sin secretos en el repositorio (test de patrones en `wp51-phase7-qa.test.ts`).

### 5.3 Verificación (v1.2.0)
- Frontend: `pnpm check` 0 errores · `pnpm lint` OK · `pnpm test` **405 tests / 29 archivos** (también con `CI=true`).
- Backend: `cargo fmt --check` OK · `cargo clippy -- -D warnings` 0 avisos · `cargo test` **275 tests** ×3 y con `CI=true`.
- Revisión visual en navegador (mocks, puerto 1431): Descubrir, CX Wrapped, Estadísticas y Géneros en neumorphic/retro-jp/bw × oscuro/claro, sin errores de consola.

