# Benchmark funcional — CX Player v1.1.0 → v1.2.0 vs. reproductores de referencia

> **Fecha:** 2026-12-03 · **Origen del alcance de la Fase 7** (`docs/PLAN.md` §14).
> **Fuentes:** README oficiales de Strawberry, Tauon, Auxio, Gramophone, Namida y la web de Clementine (aportados por el usuario), más inventario del código de CX Player (`schema.sql` v4, `ipc.md`, `Cargo.toml`).
> **Nota de licencias:** Namida es *source-available* (EULA propio), no open source: sirve solo como referencia de funciones. Strawberry, Auxio, Gramophone, Tauon y Clementine son GPL: **no se copia código**, solo se toma la idea de la función.

> **Actualizado:** 2026-12-04 (WP51) con la columna "CX v1.2" tras cerrar la Fase 7.

Leyenda: ✅ completo · ⚠️ parcial · ❌ ausente

## 1. Reproducción y motor de audio

| Función | CX v1.1 | CX v1.2 (tras Fase 7) | Referentes |
|---|---|---|---|
| Gapless, ReplayGain (lectura), bucle A‑B, sleep timer, reanudación pistas largas | ✅ | ✅ | Strawberry, Tauon, Auxio, Gramophone |
| Fade al pausar/reanudar | ✅ | ✅ | Namida |
| Selección de dispositivo de salida | ✅ | ✅ | Strawberry, Namida |
| Ecualizador paramétrico + importación AutoEQ + presets | ❌ | ✅ | Namida (paramétrico + AutoEQ), Strawberry, Clementine |
| Crossfade / saltar silencios | ❌ | ✅ | Namida (crossfade con beat matching), Strawberry |
| Velocidad y tono | ❌ | ⚠️ (tono: WSOLA experimental) | Namida |
| Análisis de sonoridad EBU R128 (pistas sin ReplayGain) | ❌ | ✅ | Strawberry |
| Audio mono, presets de sonido por pista | ❌ | ✅ | Namida |
| Ruta de audio visible (archivo → decodificador → salida) | ❌ | ✅ | Namida |
| Pausar al desconectar auriculares / seguir cambio de dispositivo | ❌ | ✅ | Auxio, Clementine |

## 2. Biblioteca y metadatos

| Función | CX v1.1 | CX v1.2 (tras Fase 7) | Referentes |
|---|---|---|---|
| FTS5 sin acentos, vistas álbum/artista/carpeta, edición en lote | ✅ | ✅ | Todos |
| Notas, etiquetas propias, enlaces por plataforma, `.cxpack`, catálogo remoto | ✅ | ✅ | Diferencial de CX |
| Valoración 1–5 estrellas | ⚠️ (solo favorito) | ✅ | Namida, Strawberry |
| Smart playlists | ⚠️ (9 campos, 4 operadores) | ✅ (reglas v3) | Strawberry, Clementine, Namida |
| Vistas de géneros, años/décadas | ⚠️ (solo filtro) | ✅ | Namida, Auxio |
| Artistas múltiples (`feat.`, `;`, `/`) unificados con artista del álbum | ❌ | ✅ | Auxio, Namida |
| Vigilar carpetas, carpetas excluidas, duración/tamaño mínimo | ❌ | ✅ | Gramophone, Namida, Strawberry |
| Gestor de duplicados y archivos perdidos | ⚠️ (marca `missing` sin UI) | ✅ | Namida |
| Orden natural y etiquetas de ordenación | ❌ | ✅ | Gramophone, Auxio |
| Búsqueda tolerante a erratas | ❌ | ✅ | Namida |
| Portada de carpeta (`cover.jpg`, `folder.jpg`) | ❌ | ✅ | Namida |
| Autoetiquetado AcoustID / MusicBrainz | ❌ | ❌ (fuera de alcance) | Strawberry, Clementine (fuera de alcance F7) |

## 3. Letras, portadas y visual

| Función | CX v1.1 | CX v1.2 (tras Fase 7) | Referentes |
|---|---|---|---|
| Letras LRC sincronizadas, waveform, visualizador FFT, 3 estilos × 2 polaridades | ✅ | ✅ | CX supera a todos en diseño |
| Karaoke por palabra/sílaba (LRC extendido, TTML, SRT) | ❌ | ✅ | Gramophone, Namida |
| Editor de sincronización de letras | ❌ | ✅ | Namida |
| Descarga opcional de letras (LRCLIB) y portadas (Cover Art Archive) | ⚠️ (catálogo o manual) | ✅ (opcional, apagada por defecto) | Strawberry, Clementine |
| Colores dinámicos según portada | ❌ (`artwork.dominant_color` ya existe) | ✅ | Tauon, Namida, Gramophone |
| Moodbar | ❌ | ✅ | Strawberry, Clementine |
| Visualizaciones Milkdrop | ❌ | ❌ | Tauon, Clementine (experimental) |

## 4. Integraciones

| Función | CX v1.1 | CX v1.2 (tras Fase 7) | Referentes |
|---|---|---|---|
| SMTC, bandeja, mini-player, instancia única, `Ctrl+K` | ✅ | ✅ | Todos (paleta: diferencial de CX) |
| Atajos globales | ❌ | ✅ | Strawberry, Clementine, Namida |
| Scrobbling ListenBrainz / Last.fm | ❌ | ✅ | Strawberry, Clementine, Namida |
| Discord Rich Presence | ❌ | ✅ | Strawberry |
| Servidor/cliente Subsonic | ❌ | ⚠️ (servidor de solo lectura; sin cliente) | Tauon, Strawberry, Clementine, Namida |
| Radio por Internet (Radio Browser) | ❌ | ❌ (requiere contrato v4) | Strawberry, Clementine |

## 5. Descubrimiento y estadísticas

| Función | CX v1.1 | CX v1.2 (tras Fase 7) | Referentes |
|---|---|---|---|
| Historial y "más escuchadas" por rango | ❌ (datos en `play_event`) | ✅ | Namida |
| Umbral mínimo para contar una escucha | ❌ | ✅ | Namida |
| "En este día" y resumen anual (Wrapped) | ❌ | ✅ | Namida |
| Generar similares por co-escucha | ❌ | ✅ | Namida |
| Repetir N veces, insertar tras lo último insertado | ❌ | ✅ | Namida |
| Marcadores en pistas | ❌ | ✅ | Namida |
| "Añadidas en los últimos 30 días" | ❌ | ✅ (plantilla de smart playlist `addedAt inLastDays 30`) | Clementine |

## 6. Valoración global

| Área | v1.1 | v1.2 |
|---|---|---|
| Diseño y UX | ★★★★★ | ★★★★★ |
| Reproducción básica | ★★★★☆ | ★★★★★ |
| Biblioteca y metadatos | ★★★★☆ | ★★★★★ |
| Procesado de audio | ★★☆☆☆ | ★★★★☆ |
| Descubrimiento y estadísticas | ★★☆☆☆ | ★★★★☆ |
| Integraciones | ★★☆☆☆ | ★★★★☆ |
| Multiplataforma | ★☆☆☆☆ | ★☆☆☆☆ |

## 7. Fuera de alcance (decidido)
Integraciones no oficiales con Spotify/Tidal/Qobuz, inicio de sesión en YouTube, CD de audio, iPod/MTP, vídeo, Chromecast/AirPlay/DLNA, transcodificación (pendiente de decidir ffmpeg), autoetiquetado AcoustID.
