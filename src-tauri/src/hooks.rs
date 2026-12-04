//! Puntos de extensión para las integraciones de la Fase 7 (scrobbling, Discord RPC, Subsonic).
//!
//! El WP44 fijó **dónde** se llaman; el WP48 los conecta con [`crate::integrations`]. Se invocan
//! siempre desde hilos de control (nunca desde el hilo de audio) y no deben bloquear: aquí solo
//! se **encola** un mensaje para el hilo de trabajo, que es quien lee SQLite y hace la red.

/// Una pista empieza a sonar (reproducción directa, salto o transición *gapless*/crossfade).
///
/// Se llama una vez por pista, justo después de actualizar el estado y antes de emitir
/// `player://state`. Es el punto para "ahora suena" de ListenBrainz/Last.fm y Discord RPC.
pub fn on_now_playing<R: tauri::Runtime>(app: &tauri::AppHandle<R>, track_id: i64) {
    crate::integrations::notify_now_playing(app, track_id);
}

/// Una escucha superó el umbral de §2.11 y quedó registrada en `play_event` (no `skipped`).
///
/// `played_at` son segundos Unix del inicio de la escucha y `listened_ms` el tiempo realmente
/// escuchado. Es el punto para encolar el *scrobble* (`scrobble_queue`).
pub fn on_listen_counted<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    track_id: i64,
    played_at: i64,
    _listened_ms: i64,
) {
    crate::integrations::notify_listen_counted(app, track_id, played_at);
}
