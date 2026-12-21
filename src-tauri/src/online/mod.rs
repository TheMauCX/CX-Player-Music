//! Módulo de exploración y streaming online (v6, 100% lazy).
//!
//! No realiza ninguna petición de red al arrancar CX Player; solo actúa bajo invocación explícita
//! del usuario cuando `Settings.online_enabled == true`.

pub mod innertube;
pub mod resolver;
pub mod stream_buffer;
