<div align="center">

<img src="assets/brand/logo-mark.png" alt="Logo de CX Player" width="150" />

# CX Player

**Tu música, en tu equipo, con la cara que tú elijas.**

Reproductor de música para Windows con motor de audio en Rust, tres estilos visuales,<br />
ecualizador paramétrico, estadísticas, letras karaoke y servidor propio para tu red local.

[![Última versión](https://img.shields.io/github/v/release/TheMauCX/CX-Player-Music?label=versi%C3%B3n&color=C42BDD)](https://github.com/TheMauCX/CX-Player-Music/releases/latest)
![Plataforma](https://img.shields.io/badge/Windows-10%20%7C%2011-0078D4)
![Tauri 2](https://img.shields.io/badge/Tauri-2-24C8DB)
![Svelte 5](https://img.shields.io/badge/Svelte-5-FF3E00)
![Rust](https://img.shields.io/badge/Rust-stable-B7410E)
[![Licencia MIT](https://img.shields.io/badge/licencia-MIT-green)](LICENSE)

### [⬇️ Descargar para Windows](https://github.com/TheMauCX/CX-Player-Music/releases/latest)

Instalador de unos 8 MB · sin cuentas · sin anuncios · sin telemetría

<img src="docs/screenshots/inicio.jpg" alt="Vista de Inicio de CX Player en estilo neumórfico oscuro" width="860" />

</div>

---

## Tres estilos, claro y oscuro

Cambia toda la apariencia sin tocar tu biblioteca: **Neumórfico CX**, **Retro JP** y **B&W editorial**, cada uno en modo claro y oscuro, con alto contraste y movimiento reducido.

|                                     Neumorfismo CX · Ahora suena                                      |                                          Retro JP · Ahora suena                                          |                                       B&W editorial · Ahora suena                                       |
| :---------------------------------------------------------------------------------------------------: | :------------------------------------------------------------------------------------------------------: | :-----------------------------------------------------------------------------------------------------: |
| <img src="docs/screenshots/ahora-suena.jpg" alt="Ahora suena en estilo Neumorfismo CX" width="280" /> | <img src="docs/screenshots/ahora-suena-retro-jp.jpg" alt="Ahora suena en estilo Retro JP" width="280" /> | <img src="docs/screenshots/ahora-suena-bw.jpg" alt="Ahora suena en estilo B&W editorial" width="280" /> |

|                                               Retro JP · Géneros                                                |                                               B&W · CX Wrapped                                               |
| :-------------------------------------------------------------------------------------------------------------: | :----------------------------------------------------------------------------------------------------------: |
| <img src="docs/screenshots/generos-retro-jp.jpg" alt="Vista de géneros en estilo Retro JP claro" width="420" /> | <img src="docs/screenshots/wrapped-bw.jpg" alt="Resumen anual CX Wrapped en estilo B&W claro" width="420" /> |

---

## ✨ Novedades de la versión 1.5

> **Parche `v1.5.3`:** **Discord Rich Presence enriquecido** (soporte para Explorar Online, barra de progreso real `start + end`, `StatusDisplayType::Details`, portadas reales en streaming y logo `cx_logo`, álbum en tooltip y botones clicables a YouTube/CX Player) y mayor estabilidad en el streaming por bloques de **Explorar Online** (manejo seguro de HTTP `200`/`206` y menos throttling del CDN).

> **Parche `v1.5.2`:** corrección completa de **Windows SMTC** (`souvlaki` en local y online, portadas nativas, limpieza de metadatos/portada al cambiar de pista y sincronización al hacer seek), **Discord Rich Presence** habilitado en la compilación oficial, **Ajustes en ventana modal con sidebar propia**, scrollbars oscuros adaptados al tema, placeholders `Sin artista` / `Sin álbum` y corrección de bordes en tarjetas de Retro JP y switches.

> **Parche `v1.5.1`:** optimización fuerte del **Modo Inmersivo** (fondo pre-desenfocado en `<canvas>` 48×48 y animación limitada a 12 FPS), reduciendo el uso de GPU en WebView2 de **~86% → ~11%**, CPU de **5.0% → 1.5%** y RAM a la mitad sin perder calidad visual. También se actualizó la tarjeta «Acerca de» dentro de Ajustes.

**☁️ Explorar Online (híbrido InnerTube + yt-dlp)**

- Busca música en directo con **YouTube Music InnerTube** (búsqueda rápida, sugerencias de autocompletado en vivo e historial reciente en desplegable) sin interferir con tu biblioteca local.
- Reproduce en tiempo real con **StreamBuffer** dedicado, cola de reproducción online integrada en el cajón de cola y soporte para **portadas animadas y videoclips 720p** sincronizados.
- Descarga pistas y playlists completas de YouTube (M4A/AAC) con opción de crear automáticamente la playlist en tu biblioteca.

<div align="center">
<img src="docs/screenshots/explorar-online.jpg" alt="Explorar Online en CX Player con InnerTube" width="860" />
</div>

**🌌 Modo inmersivo dinámico**

- Fondo animado **frosted glass** que reacciona a los colores de la portada y a la energía de la canción (siempre oscuro cinematográfico).
- Letras sincronizadas palabra por palabra con desenfoque progresivo y selección de proveedor (**Better Lyrics**, **LyricsPlus**, **LRCLIB**, **lrc.red**), además de opción para ocultar/mostrar letras desde el menú.
- Alineación unificada de la barra superior entre los modos **Disco**, **Letras** e **Inmersivo**.

|                                              Modo Inmersivo · Portada                                              |                                            Modo Inmersivo · Letras palabra por palabra                                            |
| :----------------------------------------------------------------------------------------------------------------: | :-------------------------------------------------------------------------------------------------------------------------------: |
| <img src="docs/screenshots/inmersivo-portada.jpg" alt="Modo Inmersivo con portada y fondo dinámico" width="420" /> | <img src="docs/screenshots/inmersivo-letras.jpg" alt="Modo Inmersivo con letras sincronizadas palabra por palabra" width="420" /> |

**🎛️ Visualizadores renovados**

- Nuevos escenarios en tiempo real reactivos al audio FFT (**Wired**, **Retro TV**, **Trip** y **Dimension Glitch**) junto con los clásicos Halo, Ondas y Barras.

|                                           Wired                                            |                                                     Retro TV                                                     |
| :----------------------------------------------------------------------------------------: | :--------------------------------------------------------------------------------------------------------------: |
| <img src="docs/screenshots/visualizador-wired.jpg" alt="Visualizador Wired" width="420" /> |         <img src="docs/screenshots/visualizador-retro-tv.jpg" alt="Visualizador Retro TV" width="420" />         |
|                                            Trip                                            |                                                 Dimension Glitch                                                 |
|  <img src="docs/screenshots/visualizador-trip.jpg" alt="Visualizador Trip" width="420" />  | <img src="docs/screenshots/visualizador-dimension-glitch.jpg" alt="Visualizador Dimension Glitch" width="420" /> |

**🎨 Rediseño de interfaz y personalización**

- Nueva vista de **Inicio** predeterminada al abrir la app (al abrir un archivo de audio externo va directo a **Ahora suena**).
- Nuevo grupo colapsable **Catálogo** (Álbumes, Artistas, Géneros y Años) en el menú lateral con respuesta fluida a clic y hover.
- Editor de **columnas visibles** en Ajustes → Biblioteca, redimensionamiento de columnas y ordenamiento persistente por fecha de modificación.
- **Animaciones fluidas de interfaz** aceleradas por GPU (desactivables en Ajustes).
- Utilidades compactas de **Enlaces**, **Bucle A–B** y **Sleep Timer** en popovers ligeros y menú contextual responsivo con scroll y eliminación directa de archivos del PC con confirmación.

|                                                  Biblioteca Musical                                                  |                                          Playlists y filtros                                           |
| :------------------------------------------------------------------------------------------------------------------: | :----------------------------------------------------------------------------------------------------: |
|           <img src="docs/screenshots/biblioteca.jpg" alt="Biblioteca Musical en CX Player" width="420" />            | <img src="docs/screenshots/playlist.jpg" alt="Vista de Playlist con filtros y columnas" width="420" /> |
|                                                   Detalle de álbum                                                   |                                                Ajustes                                                 |
| <img src="docs/screenshots/album-detalle.jpg" alt="Vista de detalle de álbum con Catálogo desplegado" width="420" /> | <img src="docs/screenshots/ajustes.jpg" alt="Ajustes de apariencia y estilos visuales" width="420" />  |

---

## 🗂️ Novedades de la versión 1.4

**🏷️ Metadatos en línea** (opcional, solo cuando tú lo pides)

- Clic derecho en una canción → **Buscar metadatos en línea…**: elige entre los candidatos de Deezer e iTunes y aplica título, artista, álbum, año, género, número de pista y portada.
- Selecciona varias canciones y pulsa **Completar metadatos** para rellenar automáticamente solo los datos que faltan, con barra de progreso.
- Los artistas reciben su **foto** y ya no se duplican por mayúsculas (`bbno$` y `Bbno$` son el mismo).
- Nada se sobrescribe sin tu permiso: puedes elegir si reemplazar los datos existentes y si escribir los cambios en el archivo.

**🪟 Barra de tareas de Windows**

- Botones **⏮ ⏯ ⏭** en la miniatura del icono: controla la música sin abrir la ventana.
- Clic derecho en el icono: reproducir/pausar, siguiente y anterior desde el menú de tareas.

**⚡ Más ligero y más fiable**

- Al cerrar a la bandeja se libera la interfaz y el consumo de memoria baja mucho; la música sigue sonando.
- Menos uso de CPU mientras se reproduce.
- Las canciones descargadas con `yt-dlp` ya no aparecen como "Sin conexión"; las que ya lo estaban se reparan solas al actualizar, conservando reproducciones, favoritos y listas.
- Opción **Completar metadatos al descargar** en Ajustes → Descargas.

---

## 🗂️ Lo que llegó en la versión 1.2

<table>
<tr>
<td width="50%" valign="top">

**🎚️ Audio**

- Ecualizador paramétrico de 10 bandas con curva arrastrable
- 5 presets, importación de AutoEQ y preset por canción
- Crossfade de 0 a 12 s y salto de silencios
- Velocidad de 0.5× a 2× (conservar el tono es experimental)
- Audio mono y análisis de sonoridad EBU R128
- Panel de ruta de audio con indicador _bit-perfect_
- Pausa al desconectar los auriculares

</td>
<td width="50%" valign="top">

**📚 Biblioteca**

- Valoración de 1 a 5 estrellas
- Vistas de Géneros, Años, Historial y Estadísticas
- Listas inteligentes con más reglas y plantillas
- Artistas invitados (`feat.`) bien separados
- Búsqueda que perdona erratas y orden natural
- Vigilancia de carpetas y carpetas excluidas
- Gestor de duplicados (nunca borra tus archivos)

</td>
</tr>
<tr>
<td width="50%" valign="top">

**🎤 Letras y visual**

- Karaoke palabra por palabra (LRC, TTML y SRT)
- Editor para sincronizar tus propias letras
- Letras y portadas en línea (opcional)
- Colores según la portada
- _Moodbar_: el "color" de cada canción

</td>
<td width="50%" valign="top">

**🔭 Descubrimiento**

- **CX Wrapped**: tu año en música, exportable
- "En este día" y canciones similares a la que suena
- Repetir una canción N veces
- Encadenar canciones tras la última añadida
- Marcadores dentro de las pistas

</td>
</tr>
<tr>
<td colspan="2" valign="top">

**🔌 Integraciones** (todas desactivadas hasta que tú las enciendas)

- Atajos globales de teclado
- Scrobbling a ListenBrainz y Last.fm\*
- Discord Rich Presence\*
- **Servidor Subsonic** de solo lectura: escucha tu biblioteca desde el móvil u otro PC de tu red

<sub>\* Last.fm y Discord necesitan claves de aplicación propias al compilar; el instalador publicado no las incluye. Consulta [Compilar desde el código](#️-compilar-desde-el-código).</sub>

</td>
</tr>
</table>

<div align="center">
<img src="docs/screenshots/ecualizador.jpg" alt="Ecualizador paramétrico de CX Player" width="860" />
</div>

---

## 🎧 Y todo lo que ya tenía

- **Formatos:** MP3, FLAC, WAV, OGG, Opus y M4A/AAC.
- **Reproducción:** _gapless_, ReplayGain, bucle A-B, temporizador de apagado y selector de dispositivo.
- **Biblioteca:** búsqueda instantánea sin distinguir acentos, álbumes, artistas, carpetas y filtros por fecha.
- **Listas:** manuales e inteligentes, con importación y exportación M3U8.
- **Editor de etiquetas:** individual y por lotes, con portadas, notas, etiquetas propias y enlaces.
- **Visualizador** de 64 bandas, barra de forma de onda y **mini-player** siempre visible.
- **Windows:** controles multimedia del sistema, botones en la barra de tareas, bandeja, asociación de archivos y arrastrar y soltar.
- **Portabilidad:** copia de seguridad JSON, paquetes `.cxpack` y catálogo remoto sincronizable.
- **Paleta de comandos** con `Ctrl + K`.

---

## 🚀 Instalación

1. Descarga `CX.Player_x.y.z_x64-setup.exe` desde [la última release](https://github.com/TheMauCX/CX-Player-Music/releases/latest).
2. Ejecútalo. Si Windows SmartScreen avisa de un editor desconocido, pulsa **Más información → Ejecutar de todas formas**.
3. Añade tu carpeta de música y listo.

Las versiones instaladas pueden actualizarse desde la propia aplicación; las actualizaciones van firmadas.

> **Si vienes de la 1.1:** la 1.2 migra tu base de datos automáticamente y no se puede volver atrás. Si quieres conservar una copia, guarda antes `%APPDATA%\com.maucx.cxplayer\cx_player.db`.

---

## ⌨️ Atajos

| Acción                     | En la ventana           | Global (opcional)      |
| :------------------------- | :---------------------- | :--------------------- |
| Reproducir / pausar        | `Espacio`               | `Ctrl + Alt + Espacio` |
| Siguiente / anterior       | `Ctrl + →` / `Ctrl + ←` | `Ctrl + Alt + →` / `←` |
| Adelantar / retroceder 5 s | `→` / `←`               | —                      |
| Subir / bajar volumen      | `↑` / `↓`               | `Ctrl + Alt + ↑` / `↓` |
| Paleta de comandos         | `Ctrl + K`              | —                      |

Los atajos globales se activan y personalizan en **Ajustes → Integraciones**.

---

## 📱 Escuchar desde otros dispositivos

1. En **Ajustes → Integraciones → Servidor Subsonic**, elige usuario y contraseña y actívalo.
2. Para usarlo desde otro equipo, activa también el acceso por red local.
3. Conecta un cliente compatible con Subsonic usando la dirección que muestra la app.

El servidor es de solo lectura, exige contraseña y bloquea los intentos repetidos. La conexión usa HTTP **sin cifrar**: úsalo solo en redes de confianza y no lo expongas a Internet.

---

## ⬇️ Descargas (v1.3, opcional)

CX Player incluye una vista de **Descargas** desactivada por defecto para obtener audio **M4A/AAC** de URLs compatibles con `yt-dlp`, etiquetarlo automáticamente e importarlo a tu biblioteca (y opcionalmente a una playlist).

- **Bajo demanda:** ni `yt-dlp` ni el motor JavaScript (`QuickJS`) se incluyen en el instalador. Solo se descargan si lo activas y lo solicitas, verificando su integridad con **SHA-256**.
- **Seguro y local:** sin shell, solo URLs `https://` públicas, sin sobrescribir archivos existentes y con cancelación limpia del árbol de procesos. Limpiar el historial nunca borra tus archivos del disco.
- **Uso responsable:** eres responsable de tener derecho a descargar el contenido y de respetar los términos de servicio de cada sitio (incluidos sitios de terceros como YouTube, cuyos términos prohíben la descarga salvo donde lo permiten expresamente). CX Player no elude protecciones DRM ni restricciones de acceso.

---

## 🔒 Privacidad

Sin analíticas, rastreo ni telemetría. Tu biblioteca vive en una base de datos en tu equipo.

| Conexión                                                     | Por defecto  | Dónde se cambia                       |
| :----------------------------------------------------------- | :----------: | :------------------------------------ |
| Comprobar actualizaciones (GitHub)                           |   Activada   | Ajustes                               |
| Sincronizar el catálogo de música original de MauCX (GitHub) |   Activada   | Ajustes → Catálogo                    |
| Letras (LRCLIB) y portadas (MusicBrainz, Cover Art Archive)  | Desactivada¹ | Ajustes → Letras y visual             |
| Metadatos, portadas y fotos de artistas (Deezer, iTunes)     | Desactivada² | Menú contextual / Ajustes → Descargas |
| Scrobbling y Discord                                         | Desactivada  | Ajustes → Integraciones               |
| Servidor Subsonic                                            | Desactivado  | Ajustes → Integraciones               |
| Descargas (yt-dlp y QuickJS desde GitHub Releases)           | Desactivada  | Ajustes → Descargas                   |

<sub>¹ También se consulta si pulsas expresamente "Buscar en LRCLIB".<br />² Solo se consulta cuando pulsas "Buscar metadatos en línea…" o "Completar metadatos", o al descargar si activas "Completar metadatos al descargar". Solo se envían el título y el artista de la canción (o el texto que escribas en la búsqueda).</sub>

Las contraseñas y tokens se guardan en el Administrador de credenciales de Windows, nunca en la base de datos.

---

## 🛠️ Compilar desde el código

**Requisitos:** Windows 10/11, [Node.js](https://nodejs.org/) 20+, [pnpm](https://pnpm.io/) 10, [Rust](https://www.rust-lang.org/) estable y las [herramientas previas de Tauri](https://tauri.app/start/prerequisites/).

```bash
pnpm install
pnpm tauri dev     # desarrollo
pnpm tauri build   # instalador en src-tauri/target/release/bundle/nsis/
```

`tauri build` genera además artefactos del actualizador y termina con error si no existe `TAURI_SIGNING_PRIVATE_KEY`, aunque el instalador ya se haya creado.

Para habilitar Last.fm y Discord, define antes de compilar `CX_LASTFM_API_KEY`, `CX_LASTFM_SECRET` y `CX_DISCORD_CLIENT_ID` con tus propias claves.

**Verificación:**

```bash
pnpm check && pnpm lint && pnpm test
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml
```

### Arquitectura

| Capa           | Tecnología                                               |
| :------------- | :------------------------------------------------------- |
| Aplicación     | Tauri 2                                                  |
| Interfaz       | Svelte 5 (runes), TypeScript estricto y CSS con _tokens_ |
| Motor de audio | Rust, `rodio` / `symphonia`, DSP propio                  |
| Datos          | SQLite con búsqueda FTS5                                 |

Más detalle en [contrato IPC](docs/contracts/ipc.md), [esquema de datos](docs/contracts/schema.sql), [rendimiento](docs/perf.md) y [comparativa de funciones](docs/benchmark.md).

---

## 📄 Licencia

[MIT](LICENSE) © TheMauCX. Las tipografías incluidas se distribuyen bajo SIL Open Font License.

<div align="center">

**Hecho por MauCX** ✦

</div>
