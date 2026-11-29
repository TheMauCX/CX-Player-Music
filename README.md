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

- **Privacidad y ligereza:**
  - 100 % fuera de línea: sin analíticas, sin rastreo y sin telemetría.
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
