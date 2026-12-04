//! Comandos v3 de audio (WP44, `docs/contracts/ipc.md` §3.1): ecualizador, DSP, ruta de audio y
//! umbral de escucha.
//!
//! Todo el trabajo corre en hilos de control (comandos de Tauri o `cx-audio-events`): aquí se
//! calculan coeficientes, se consulta SQLite y se envían [`AudioCommand`] al motor. Nada de esto
//! se ejecuta en el hilo de audio.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tauri::Manager;

use crate::audio::{compute_eq, parse_autoeq, validate_dsp, AudioCommand, AudioEngine};
use crate::db::{repo_extras, repo_stats, repo_tracks, Db};
use crate::error::{AppError, AppResult};
use crate::events;
use crate::hooks;
use crate::state::{
    AppState, AudioPathInfo, DspConfig, EqPreset, EqPresetInput, EqPresetSource, EqState,
    PlayerStatus, Settings, TrackDetail,
};

/// Frecuencia de muestreo con la que se precalcula el EQ cuando no se conoce la de la pista.
/// El motor recalcula los coeficientes para la frecuencia real de cada pista.
const DEFAULT_EQ_SAMPLE_RATE: u32 = 44_100;

/// Espera antes de leer la ruta de audio tras una orden al motor: el hilo `cx-audio` la
/// publica de forma asíncrona justo después de procesar la orden.
const AUDIO_PATH_SETTLE: Duration = Duration::from_millis(100);

/// Salto máximo de posición (ms) que se considera reproducción continua entre dos eventos
/// `Position` (4 Hz a hasta 2x de velocidad). Los saltos mayores son *seeks* y no suman.
const MAX_LISTEN_STEP_MS: u64 = 2_000;

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

// ---------------------------------------------------------------------------
// Umbral de escucha (§2.11)
// ---------------------------------------------------------------------------

/// Escucha terminada (la pista cambió, se detuvo o llegó al final).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FinishedListen {
    pub track_id: i64,
    /// Segundos Unix del inicio de la escucha.
    pub played_at: i64,
    pub listened_ms: i64,
    pub duration_ms: Option<i64>,
}

/// Acumula el tiempo realmente escuchado de la pista actual a partir de los eventos `Position`.
#[derive(Debug, Default)]
pub struct ListenTracker {
    track_id: Option<i64>,
    duration_ms: Option<i64>,
    started_at: i64,
    listened_ms: u64,
    last_pos_ms: Option<u64>,
}

impl ListenTracker {
    /// Empieza a seguir `track_id` (descarta cualquier seguimiento anterior sin registrarlo).
    pub fn begin(&mut self, track_id: i64, duration_ms: Option<i64>, now: i64) {
        *self = Self {
            track_id: Some(track_id),
            duration_ms,
            started_at: now,
            listened_ms: 0,
            last_pos_ms: None,
        };
    }

    /// Suma el avance entre dos posiciones consecutivas si es continuo (sin *seeks*).
    pub fn on_position(&mut self, position_ms: u64) {
        if self.track_id.is_none() {
            return;
        }
        if let Some(last) = self.last_pos_ms {
            if position_ms >= last {
                let step = position_ms - last;
                if step <= MAX_LISTEN_STEP_MS {
                    self.listened_ms += step;
                }
            }
        }
        self.last_pos_ms = Some(position_ms);
    }

    pub fn track_id(&self) -> Option<i64> {
        self.track_id
    }

    /// Cierra el seguimiento y devuelve la escucha acumulada (si había pista).
    pub fn take(&mut self) -> Option<FinishedListen> {
        let track_id = self.track_id?;
        let finished = FinishedListen {
            track_id,
            played_at: self.started_at,
            listened_ms: i64::try_from(self.listened_ms).unwrap_or(i64::MAX),
            duration_ms: self.duration_ms,
        };
        *self = Self::default();
        Some(finished)
    }
}

/// Registra una escucha terminada con `record_listen` según el umbral de §2.11 y devuelve
/// `true` si cuenta como escucha (`false` = `skipped`).
pub fn record_finished_listen(
    db: &Db,
    settings: &Settings,
    finished: &FinishedListen,
) -> AppResult<bool> {
    let counted = repo_stats::listen_reaches_threshold(
        finished.listened_ms,
        finished.duration_ms,
        settings.play_count_threshold_pct,
        settings.play_count_min_seconds,
    );
    db.write(|conn| {
        repo_stats::record_listen(
            conn,
            finished.track_id,
            finished.played_at,
            finished.listened_ms,
            !counted,
        )
    })?;
    Ok(counted)
}

/// Cierra la escucha de la pista actual (si la hay), la registra y avisa a los *hooks*.
///
/// Es idempotente: una segunda llamada sin una nueva pista no hace nada.
pub fn finish_listen<R: tauri::Runtime>(app: &tauri::AppHandle<R>, state: &AppState) {
    let finished = match state.listen.lock() {
        Ok(mut tracker) => tracker.take(),
        Err(_) => None,
    };
    let Some(finished) = finished else {
        return;
    };
    let settings = state.db.read(repo_tracks::get_settings).unwrap_or_default();
    // Una pista borrada entre medias (NOT_FOUND) no debe interrumpir la reproducción.
    if let Ok(true) = record_finished_listen(&state.db, &settings, &finished) {
        hooks::on_listen_counted(
            app,
            finished.track_id,
            finished.played_at,
            finished.listened_ms,
        );
    }
}

/// Empieza a seguir la escucha de `track_id`.
pub fn begin_listen(state: &AppState, track_id: i64, duration_ms: Option<i64>) {
    if let Ok(mut tracker) = state.listen.lock() {
        tracker.begin(track_id, duration_ms, now_secs());
    }
}

/// Alimenta el seguimiento con un evento de posición del motor.
pub fn track_listen_position(state: &AppState, position_ms: u64) {
    if let Ok(mut tracker) = state.listen.lock() {
        tracker.on_position(position_ms);
    }
}

/// Descarta el seguimiento actual sin registrar nada (la pista no llegó a sonar por un error).
pub fn discard_listen(state: &AppState) {
    if let Ok(mut tracker) = state.listen.lock() {
        let _ = tracker.take();
    }
}

// ---------------------------------------------------------------------------
// EQ y DSP aplicados al motor
// ---------------------------------------------------------------------------

fn track_sample_rate(track: Option<&TrackDetail>) -> u32 {
    track
        .and_then(|t| t.sample_rate)
        .and_then(|r| u32::try_from(r).ok())
        .filter(|r| *r > 0)
        .unwrap_or(DEFAULT_EQ_SAMPLE_RATE)
}

/// EQ que debe sonar con `track`: con `perTrackEq` y un preset propio en la pista se usa ese
/// preset (activado, porque la asignación es explícita); si no, el EQ global de `Settings.eq`.
pub fn effective_eq(db: &Db, settings: &Settings, track: Option<&TrackDetail>) -> EqState {
    if settings.per_track_eq {
        if let Some(preset_id) = track.and_then(|t| t.eq_preset_id) {
            if let Ok(preset) = db.read(|conn| repo_extras::get_eq_preset(conn, preset_id)) {
                return EqState {
                    enabled: true,
                    preset_id: Some(preset.id),
                    preamp_db: preset.preamp_db,
                    bands: preset.bands,
                };
            }
        }
    }
    settings.eq.clone()
}

/// Valida `eq`, precalcula sus coeficientes y los envía al motor junto con su activación.
pub fn apply_eq_to_engine(
    engine: &AudioEngine,
    eq: &EqState,
    sample_rate: Option<u32>,
) -> AppResult<()> {
    let coefficients = compute_eq(eq, sample_rate.unwrap_or(DEFAULT_EQ_SAMPLE_RATE))?;
    engine.send(AudioCommand::SetEq(coefficients))?;
    engine.send(AudioCommand::SetEqEnabled(eq.enabled))
}

/// Aplica al motor el EQ efectivo para `track` (preset por pista o EQ global).
pub fn apply_eq_for_track(state: &AppState, settings: &Settings, track: Option<&TrackDetail>) {
    let eq = effective_eq(&state.db, settings, track);
    let rate = Some(track_sample_rate(track));
    if let Ok(engine) = state.audio_engine.lock() {
        // Un EQ persistido inválido no debe impedir reproducir: simplemente no se aplica.
        let _ = apply_eq_to_engine(&engine, &eq, rate);
    }
}

/// Aplica el EQ efectivo a la pista que suena ahora (o a la restaurada de la sesión).
pub fn apply_eq_for_current_track(state: &AppState, settings: &Settings) {
    let track = current_track_detail(state);
    apply_eq_for_track(state, settings, track.as_ref());
}

fn current_track_detail(state: &AppState) -> Option<TrackDetail> {
    let id = state.current_track_id.lock().ok().and_then(|g| *g)?;
    state
        .db
        .read(|conn| repo_tracks::get_track_detail(conn, id))
        .ok()
}

/// Envía al motor la forma de onda de `track` para "saltar silencios" (`SetWaveform`).
///
/// Si la pista aún no tiene forma de onda y "saltar silencios" está activo, se calcula en un
/// hilo propio (`cx-waveform`), se guarda en la base de datos y se envía al terminar. SQLite no
/// se toca nunca desde el hilo de audio.
pub fn send_track_waveform(state: &AppState, settings: &Settings, track: &TrackDetail) {
    let path = PathBuf::from(&track.path);
    match track.waveform.as_ref().filter(|w| !w.is_empty()) {
        Some(peaks) => {
            if let Ok(engine) = state.audio_engine.lock() {
                let _ = engine.send(AudioCommand::SetWaveform {
                    path,
                    peaks: peaks.clone(),
                });
            }
        }
        None if settings.dsp.skip_silence => {
            spawn_waveform_job(state, track.id, path);
        }
        None => {}
    }
}

fn spawn_waveform_job(state: &AppState, track_id: i64, path: PathBuf) {
    let db = std::sync::Arc::clone(&state.db);
    let engine = std::sync::Arc::clone(&state.audio_engine);
    let _ = std::thread::Builder::new()
        .name("cx-waveform".into())
        .spawn(move || {
            let Ok(bytes) = crate::library::waveform::compute_waveform_peaks(
                Path::new(&path),
                crate::library::waveform::DEFAULT_WAVEFORM_BUCKETS,
            ) else {
                return;
            };
            let _ = db.write(|conn| repo_tracks::set_track_waveform(conn, track_id, &bytes));
            let peaks = crate::library::waveform::waveform_bytes_to_f32(&bytes);
            if peaks.is_empty() {
                return;
            }
            if let Ok(engine) = engine.lock() {
                let _ = engine.send(AudioCommand::SetWaveform { path, peaks });
            }
        });
}

/// Aplica al arrancar los ajustes de audio guardados: seguimiento del dispositivo
/// predeterminado, DSP (incluye mono) y EQ (respetando `perTrackEq` con la pista restaurada).
pub fn apply_persisted_audio_settings(state: &AppState) {
    let settings = state.db.read(repo_tracks::get_settings).unwrap_or_default();
    if let Ok(engine) = state.audio_engine.lock() {
        let _ = engine.send(AudioCommand::SetFollowDefaultDevice(
            settings.follow_default_device,
        ));
        let dsp = if validate_dsp(&settings.dsp).is_ok() {
            settings.dsp
        } else {
            DspConfig::default()
        };
        let _ = engine.send(AudioCommand::SetDsp(dsp));
    }
    apply_eq_for_current_track(state, &settings);
}

/// Reaplica al motor lo que cambió entre `previous` y `next` en `settings_set`.
///
/// El DSP y el EQ se validan antes de persistir con [`validate_audio_settings`].
pub fn apply_changed_audio_settings<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    state: &AppState,
    previous: &Settings,
    next: &Settings,
) {
    if let Ok(engine) = state.audio_engine.lock() {
        let _ = engine.send(AudioCommand::SetFollowDefaultDevice(
            next.follow_default_device,
        ));
        if previous.dsp != next.dsp {
            let _ = engine.send(AudioCommand::SetDsp(next.dsp));
        }
    }
    if previous.eq != next.eq || previous.per_track_eq != next.per_track_eq {
        apply_eq_for_current_track(state, next);
    }
    if previous.eq != next.eq || previous.dsp != next.dsp {
        emit_audio_path_deferred(app);
    }
}

/// Comprueba que `Settings.dsp` y `Settings.eq` estén en rango (`INVALID_INPUT`).
pub fn validate_audio_settings(settings: &Settings) -> AppResult<()> {
    validate_dsp(&settings.dsp)?;
    compute_eq(&settings.eq, DEFAULT_EQ_SAMPLE_RATE).map(|_| ())
}

// ---------------------------------------------------------------------------
// Ruta de audio
// ---------------------------------------------------------------------------

/// Instantánea de la ruta de audio con `trackId` = pista actual (el motor lo deja en `None`).
pub fn current_audio_path(state: &AppState) -> AudioPathInfo {
    let mut info = match state.audio_engine.lock() {
        Ok(engine) => engine.audio_path_snapshot(),
        Err(_) => AudioPathInfo::default(),
    };
    info.track_id = state.current_track_id.lock().ok().and_then(|g| *g);
    info
}

/// Emite `player://audio-path` con la ruta actual.
pub fn emit_audio_path_now<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    let state = app.state::<AppState>();
    let info = current_audio_path(&state);
    let _ = events::emit_audio_path(app, &info);
}

static AUDIO_PATH_EMIT_PENDING: AtomicBool = AtomicBool::new(false);

/// Emite `player://audio-path` tras una breve espera, para que el motor haya publicado ya la
/// ruta resultante de la orden enviada. Las llamadas seguidas se agrupan en una sola emisión.
pub fn emit_audio_path_deferred<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    if AUDIO_PATH_EMIT_PENDING.swap(true, Ordering::AcqRel) {
        return;
    }
    let app = app.clone();
    let spawned = std::thread::Builder::new()
        .name("cx-audio-path".into())
        .spawn(move || {
            std::thread::sleep(AUDIO_PATH_SETTLE);
            AUDIO_PATH_EMIT_PENDING.store(false, Ordering::Release);
            emit_audio_path_now(&app);
        });
    if spawned.is_err() {
        AUDIO_PATH_EMIT_PENDING.store(false, Ordering::Release);
    }
}

/// `EngineEvent::DeviceLost`: pausa si `pauseOnHeadphoneDisconnect` y avisa del cambio de ruta.
pub fn handle_device_lost<R: tauri::Runtime>(app: &tauri::AppHandle<R>, state: &AppState) {
    let settings = state.db.read(repo_tracks::get_settings).unwrap_or_default();
    let playing = state
        .status
        .lock()
        .map(|s| *s == PlayerStatus::Playing)
        .unwrap_or(false);
    if settings.pause_on_headphone_disconnect && playing {
        // El motor responde con `StateChanged { Paused }`, que actualiza y emite el estado.
        if let Ok(engine) = state.audio_engine.lock() {
            let _ = engine.send(AudioCommand::Pause);
        }
    }
    emit_audio_path_deferred(app);
}

// ---------------------------------------------------------------------------
// Comandos
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn eq_list_presets(state: tauri::State<'_, AppState>) -> AppResult<Vec<EqPreset>> {
    state.db.read(repo_extras::list_eq_presets)
}

#[tauri::command]
pub fn eq_save_preset(
    state: tauri::State<'_, AppState>,
    preset: EqPresetInput,
) -> AppResult<EqPreset> {
    state
        .db
        .write(|conn| repo_extras::save_eq_preset(conn, &preset))
}

#[tauri::command]
pub fn eq_delete_preset(state: tauri::State<'_, AppState>, id: i64) -> AppResult<()> {
    state
        .db
        .write(|conn| repo_extras::delete_eq_preset(conn, id))?;
    // Si era el preset seleccionado, el EQ guardado conserva su curva pero deja de referenciarlo.
    let mut settings = state.db.read(repo_tracks::get_settings).unwrap_or_default();
    if settings.eq.preset_id == Some(id) {
        settings.eq.preset_id = None;
        state
            .db
            .write(|conn| repo_tracks::set_settings(conn, &settings))?;
    }
    Ok(())
}

#[tauri::command]
pub fn eq_import_autoeq(
    state: tauri::State<'_, AppState>,
    path: String,
    name: Option<String>,
) -> AppResult<EqPreset> {
    let text = std::fs::read_to_string(&path)?;
    let (preamp_db, bands) = parse_autoeq(&text)?;
    let name = name
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty())
        .or_else(|| {
            Path::new(&path)
                .file_stem()
                .and_then(|s| s.to_str())
                .map(str::to_string)
        })
        .unwrap_or_else(|| "AutoEQ".to_string());
    let input = EqPresetInput {
        id: None,
        name,
        preamp_db,
        bands,
    };
    state
        .db
        .write(|conn| repo_extras::create_eq_preset(conn, &input, EqPresetSource::Autoeq))
}

/// Valida, aplica en vivo y persiste el EQ activo (`Settings.eq`).
#[tauri::command]
pub fn player_set_eq<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    app_state: tauri::State<'_, AppState>,
    state: EqState,
) -> AppResult<EqState> {
    let track = current_track_detail(&app_state);
    {
        let engine = app_state
            .audio_engine
            .lock()
            .map_err(|_| AppError::Internal("Motor de audio no disponible".into()))?;
        apply_eq_to_engine(&engine, &state, Some(track_sample_rate(track.as_ref())))?;
    }
    let mut settings = app_state
        .db
        .read(repo_tracks::get_settings)
        .unwrap_or_default();
    settings.eq = state.clone();
    app_state
        .db
        .write(|conn| repo_tracks::set_settings(conn, &settings))?;
    emit_audio_path_deferred(&app);
    Ok(state)
}

/// Asigna (o quita) el preset de EQ propio de una pista; si suena ahora, se aplica al instante.
#[tauri::command]
pub fn track_set_eq_preset<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: tauri::State<'_, AppState>,
    id: i64,
    preset_id: Option<i64>,
) -> AppResult<()> {
    state
        .db
        .write(|conn| repo_extras::set_track_eq_preset(conn, id, preset_id))?;
    let is_current = state.current_track_id.lock().ok().and_then(|g| *g) == Some(id);
    if is_current {
        let settings = state.db.read(repo_tracks::get_settings).unwrap_or_default();
        apply_eq_for_current_track(&state, &settings);
        emit_audio_path_deferred(&app);
    }
    Ok(())
}

/// Valida rangos, aplica en vivo y persiste el DSP (`Settings.dsp`, incluye mono).
#[tauri::command]
pub fn player_set_dsp<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: tauri::State<'_, AppState>,
    config: DspConfig,
) -> AppResult<DspConfig> {
    validate_dsp(&config)?;
    state
        .audio_engine
        .lock()
        .map_err(|_| AppError::Internal("Motor de audio no disponible".into()))?
        .send(AudioCommand::SetDsp(config))?;
    let mut settings = state.db.read(repo_tracks::get_settings).unwrap_or_default();
    settings.dsp = config;
    state
        .db
        .write(|conn| repo_tracks::set_settings(conn, &settings))?;
    emit_audio_path_deferred(&app);
    Ok(config)
}

#[tauri::command]
pub fn player_get_audio_path(state: tauri::State<'_, AppState>) -> AppResult<AudioPathInfo> {
    Ok(current_audio_path(&state))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::repo_tracks::TrackUpsert;
    use crate::state::{EqBand, EqBandKind, RootKind};

    /// Umbral de la prueba: 50 % de la duración o 60 s (lo que ocurra antes).
    fn test_settings() -> Settings {
        Settings {
            play_count_threshold_pct: 50,
            play_count_min_seconds: 60,
            ..Settings::default()
        }
    }

    fn insert_track(state: &AppState, name: &str, duration_ms: i64) -> i64 {
        state
            .db
            .write(|conn| {
                let root = repo_tracks::add_root(conn, "C:/Music", RootKind::Local)?;
                repo_tracks::upsert_track(
                    conn,
                    &TrackUpsert {
                        root_id: root.id,
                        path: format!("C:/Music/{name}.mp3"),
                        size: 1_000,
                        mtime: 1,
                        ctime: None,
                        title: Some(name.to_string()),
                        artist: Some("Artista".to_string()),
                        album: None,
                        album_artist: None,
                        track_no: None,
                        disc_no: None,
                        year: None,
                        genre: None,
                        duration_ms: Some(duration_ms),
                        sample_rate: Some(48_000),
                        bitrate: None,
                        codec: Some("mp3".to_string()),
                        artwork_id: None,
                        replaygain_db: None,
                        waveform: None,
                    },
                )
            })
            .expect("insertar pista de prueba")
    }

    /// Simula `seconds` de reproducción continua con eventos de posición cada 250 ms.
    fn listen_for(tracker: &mut ListenTracker, from_ms: u64, seconds: u64) {
        let mut pos = from_ms;
        tracker.on_position(pos);
        for _ in 0..(seconds * 4) {
            pos += 250;
            tracker.on_position(pos);
        }
    }

    #[test]
    fn tracker_accumulates_continuous_playback_and_ignores_seeks() {
        let mut tracker = ListenTracker::default();
        tracker.begin(7, Some(100_000), 1_000);
        listen_for(&mut tracker, 0, 10);
        // Salto hacia delante (seek): no suma.
        tracker.on_position(80_000);
        // Salto hacia atrás: no suma y reancla.
        tracker.on_position(5_000);
        tracker.on_position(5_250);
        let finished = tracker.take().expect("hay escucha en curso");
        assert_eq!(finished.track_id, 7);
        assert_eq!(finished.played_at, 1_000);
        assert_eq!(finished.listened_ms, 10_250);
        assert_eq!(finished.duration_ms, Some(100_000));
        assert!(tracker.take().is_none(), "take es idempotente");
    }

    #[test]
    fn tracker_without_track_ignores_positions() {
        let mut tracker = ListenTracker::default();
        tracker.on_position(1_000);
        tracker.on_position(1_250);
        assert!(tracker.take().is_none());
        assert_eq!(tracker.track_id(), None);
    }

    #[test]
    fn listen_below_threshold_is_recorded_as_skipped() {
        let state = AppState::default();
        let id = insert_track(&state, "corta", 100_000);
        let settings = test_settings();

        let mut tracker = ListenTracker::default();
        tracker.begin(id, Some(100_000), 5_000);
        listen_for(&mut tracker, 0, 40);
        let finished = tracker.take().expect("escucha");
        assert_eq!(finished.listened_ms, 40_000);

        let counted = record_finished_listen(&state.db, &settings, &finished).expect("registrar");
        assert!(!counted, "40 s de 100 s: saltada");

        let detail = state
            .db
            .read(|conn| repo_tracks::get_track_detail(conn, id))
            .expect("detalle");
        assert_eq!(detail.play_count, 0);
        assert_eq!(detail.skip_count, 1);
        assert_eq!(detail.last_played_at, None);

        let history = state
            .db
            .read(|conn| {
                repo_stats::history_query(
                    conn,
                    &crate::state::HistoryQueryParams {
                        offset: 0,
                        limit: 10,
                        include_skipped: Some(true),
                        ..Default::default()
                    },
                )
            })
            .expect("historial");
        assert_eq!(history.items.len(), 1);
        assert!(history.items[0].skipped);
        assert_eq!(history.items[0].listened_ms, 40_000);
    }

    #[test]
    fn listen_above_threshold_counts_as_play() {
        let state = AppState::default();
        let id = insert_track(&state, "larga", 100_000);
        let settings = test_settings();

        let mut tracker = ListenTracker::default();
        tracker.begin(id, Some(100_000), 9_000);
        listen_for(&mut tracker, 0, 55);
        let finished = tracker.take().expect("escucha");
        assert_eq!(finished.listened_ms, 55_000);

        let counted = record_finished_listen(&state.db, &settings, &finished).expect("registrar");
        assert!(counted, "55 s de 100 s: cuenta como escucha");

        let detail = state
            .db
            .read(|conn| repo_tracks::get_track_detail(conn, id))
            .expect("detalle");
        assert_eq!(detail.play_count, 1);
        assert_eq!(detail.skip_count, 0);
        assert_eq!(detail.last_played_at, Some(9_000));
    }

    #[test]
    fn listen_threshold_uses_min_seconds_when_it_comes_first() {
        let state = AppState::default();
        let id = insert_track(&state, "minseg", 600_000);
        // Valores por defecto: 50 % o 30 s, lo que ocurra antes.
        let settings = Settings::default();
        let finished = FinishedListen {
            track_id: id,
            played_at: 1,
            listened_ms: 30_000,
            duration_ms: Some(600_000),
        };
        assert!(record_finished_listen(&state.db, &settings, &finished).expect("registrar"));
    }

    #[test]
    fn effective_eq_prefers_track_preset_only_with_per_track_eq() {
        let state = AppState::default();
        let id = insert_track(&state, "eq", 200_000);
        let preset = state
            .db
            .write(|conn| {
                repo_extras::save_eq_preset(
                    conn,
                    &EqPresetInput {
                        id: None,
                        name: "Solo pista".to_string(),
                        preamp_db: -3.0,
                        bands: vec![EqBand {
                            kind: EqBandKind::Peaking,
                            freq_hz: 1_000.0,
                            gain_db: 4.0,
                            q: 1.0,
                        }],
                    },
                )
            })
            .expect("preset");
        state
            .db
            .write(|conn| repo_extras::set_track_eq_preset(conn, id, Some(preset.id)))
            .expect("asignar preset");
        let detail = state
            .db
            .read(|conn| repo_tracks::get_track_detail(conn, id))
            .expect("detalle");
        assert_eq!(detail.eq_preset_id, Some(preset.id));

        let mut settings = Settings::default();
        let global = effective_eq(&state.db, &settings, Some(&detail));
        assert!(global.enabled && global.preset_id == Some(preset.id));
        assert_eq!(global.bands.len(), 1);
        assert_eq!(global.preamp_db, -3.0);

        settings.per_track_eq = false;
        let flat = effective_eq(&state.db, &settings, Some(&detail));
        assert_eq!(flat, settings.eq);

        settings.per_track_eq = true;
        assert_eq!(effective_eq(&state.db, &settings, None), settings.eq);
    }

    #[test]
    fn audio_settings_validation_rejects_out_of_range_values() {
        let mut settings = Settings::default();
        assert!(validate_audio_settings(&settings).is_ok());
        settings.dsp.speed = 3.0;
        assert!(validate_audio_settings(&settings).is_err());
        settings.dsp = DspConfig::default();
        settings.eq.preamp_db = 40.0;
        assert!(validate_audio_settings(&settings).is_err());
    }

    #[test]
    fn audio_path_carries_current_track_id() {
        let state = AppState::default();
        assert_eq!(current_audio_path(&state).track_id, None);
        *state.current_track_id.lock().expect("lock") = Some(42);
        assert_eq!(current_audio_path(&state).track_id, Some(42));
    }
}
