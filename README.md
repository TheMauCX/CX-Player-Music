# CX Player

> Reproductor de música de escritorio con interfaz neumórfica, motor de audio de alto rendimiento y privacidad total.

Construido sobre **Tauri 2**, **Svelte 5** (runes) y **Rust**, diseñado para ofrecer una experiencia fluida, moderna y sin consumo innecesario de recursos.

---

## Características principales

- **Motor de audio dedicado (Rust):**
  - Soporte para formatos FLAC (16/24-bit), MP3, M4A/AAC, WAV, OGG y Opus.
  - Reproducción continua (_gapless_), nivelación de volumen con _ReplayGain_, bucle A-B y temporizador de apagado (_sleep timer_).
  - Hilo de audio en tiempo real sin bloqueos de mutex ni pausas de recolección de basura.

- **Diseño neumórfico:**
  - Sistema de diseño de superficies suaves (_soft UI_) basado exclusivamente en tokens CSS.
  - Modos Claro, Oscuro y Alto Contraste con soporte para preferencias del sistema (`prefers-reduced-motion`).
  - Animación dinámica en portada con respuesta rítmica a los graves del audio.

- **Biblioteca local indexada:**
  - Base de datos SQLite integrada con motor de búsqueda instantánea FTS5 y plegado de acentos.
  - Exploración por Álbumes, Artistas y Carpetas con ordenación y filtros avanzados por fecha (modificación, creación y fecha de agregado).
  - Listas de reproducción inteligentes con reglas dinámicas y soporte de listas M3U8.

- **Visualizador espectral FFT:**
  - Analizador lock-free de 64 bandas en tiempo real mediante Canvas 2D con modos de barras y curva de sonrisa.
  - Conteo de consumidores para optimizar el consumo de batería y CPU cuando el visualizador está oculto.

- **Modo Mini-player:**
  - Ventana compacta flotante (_always-on-top_) con controles rápidos.
  - Detección inteligente de maximizado en pantallas de alta resolución y escalado DPI.

- **Portabilidad de biblioteca (.cxpack):**
  - Exportación e importación de paquetes independientes que preservan pistas, metadatos, enlaces personalizados y carátulas originales.

- **Procesado de audio (v1.2):**
  - Ecualizador paramétrico de 10 bandas con presets integrados, importación de AutoEQ (`ParametricEQ.txt`) y preset por pista.
  - Crossfade, saltar silencios, velocidad (con conservación de tono experimental), audio mono y análisis de sonoridad EBU R128.
  - Panel de ruta de audio (archivo → decodificador → procesado → salida) con indicador _bit-perfect_; pausa al desconectar auriculares y seguimiento del dispositivo predeterminado.

- **Biblioteca v3 (v1.2):**
  - Valoración de 1 a 5 estrellas, vistas de Géneros, Años/Décadas, Historial y Más escuchadas, y smart playlists ampliadas.
  - Artistas múltiples (`feat.`, `;`, `/`) unificados, etiquetas de ordenación, orden natural y búsqueda tolerante a erratas.
  - Vigilancia de carpetas, carpetas excluidas, mínimos de duración/tamaño, portada de carpeta y gestor de duplicados y archivos perdidos (nunca borra archivos del disco).

- **Letras y visual (v1.2):**
  - Karaoke por palabra (LRC extendido, TTML y SRT), editor de sincronización y descarga opcional de letras (LRCLIB) y portadas (MusicBrainz + Cover Art Archive).
  - Colores dinámicos según la portada y _moodbar_ por pista.

- **Descubrimiento (v1.2):**
  - Umbral configurable para contar una escucha, "En este día", resumen anual **CX Wrapped** exportable como imagen y pistas similares por co-escucha.
  - Repetir la pista N veces, insertar tras lo último insertado y marcadores dentro de las pistas.

- **Integraciones (v1.2):**
  - Atajos globales de teclado, scrobbling a ListenBrainz y Last.fm, Discord Rich Presence y servidor Subsonic de solo lectura para escuchar la biblioteca desde otros dispositivos de la red local.

- **Privacidad y ligereza:**
  - Sin analíticas, sin rastreo y sin telemetría.
  - Todas las funciones en línea nuevas (letras, portadas, scrobbling, Discord y Subsonic) están desactivadas por defecto; el servidor Subsonic escucha solo en `127.0.0.1` salvo que se active el acceso por red local.
  - Instalador ligero (< 15 MB).

---

## Atajos de teclado y controles

| Acción                   | Control                                                   |
| :----------------------- | :-------------------------------------------------------- |
| **Reproducir / Pausar**  | `Espacio`                                                 |
| **Pista siguiente**      | `Ctrl + Flecha Derecha`                                   |
| **Pista anterior**       | `Ctrl + Flecha Izquierda`                                 |
| **Volumen**              | Rueda del ratón sobre el control (±5 %, con `Shift` ±1 %) |
| **Paleta de comandos**   | `Ctrl + K`                                                |
| **Alternar Mini-player** | `Ctrl + M`                                                |
| **Buscar**               | `Ctrl + F`                                                |

---

## Compilación y desarrollo

### Requisitos previos

- [Node.js](https://nodejs.org/) (versión 20 o superior)
- [pnpm](https://pnpm.io/) (versión 10)
- [Rust](https://www.rust-lang.org/) (toolchain stable)

### Instalación de dependencias

```bash
pnpm install
```

### Ejecución en modo desarrollo

```bash
pnpm tauri dev
```

### Pruebas de verificación

```bash
# Frontend
pnpm check
pnpm lint
pnpm test

# Backend
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml
```

### Generación del instalador

```bash
pnpm tauri build
```

El instalador NSIS para Windows se genera en `src-tauri/target/release/bundle/nsis/`.

---

## Licencia

Distribuido bajo los términos de la Licencia MIT. Consulta el archivo [LICENSE](LICENSE) para más información.
