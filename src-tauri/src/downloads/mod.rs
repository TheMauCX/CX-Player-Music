//! Motor de descargas con `yt-dlp` (Fase 8, WP53).
//!
//! Submódulos:
//! - [`tools`]: instalación, verificación SHA-256 y actualización de `yt-dlp` y motor JS (`QuickJS` por defecto).
//! - [`process`]: validación estricta de URLs/rutas, ejecución sin shell y Job Object en Windows.
//! - [`queue`]: cola concurrente (1..3), etiquetado con `library/tags.rs` e importación con `library/scanner.rs`.

pub mod process;
pub mod queue;
pub mod tools;

#[cfg(test)]
mod tests;

pub use queue::{DownloadEventEmitter, DownloadManager, NoopDownloadEmitter, TauriDownloadEmitter};
