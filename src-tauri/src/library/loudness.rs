//! Análisis de sonoridad EBU R128 en un hilo de trabajo (`cx-loudness`).
//!
//! Decodifica cada pista (mismo decodificador que la reproducción: `symphonia`, con `rodio`
//! solo como respaldo para WAV), mide la sonoridad integrada con `ebur128` y guarda
//! `replaygain_db = -18 LUFS - medida` con `db::repo_tracks::set_track_loudness`, que no escribe
//! si la pista tiene ReplayGain en sus etiquetas. Nunca corre en el hilo de audio.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use ebur128::{EbuR128, Mode};
use rodio::Source;

use crate::audio::source::decode_file;
use crate::db::{repo_tracks, Db};
use crate::error::{AppError, AppResult};
use crate::state::{LoudnessPhase, LoudnessProgressEvent, ReplayGainSource};

/// Sonoridad de referencia para calcular la ganancia (`ipc.md` §2.10).
pub const REFERENCE_LUFS: f64 = -18.0;
/// Intervalo mínimo entre eventos de progreso (máx. 4 Hz).
pub const PROGRESS_INTERVAL: Duration = Duration::from_millis(250);
/// Frames por bloque entregado al medidor (y por comprobación de cancelación).
const CHUNK_FRAMES: usize = 4_096;

/// Resultado del análisis de un lote.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LoudnessSummary {
    /// Pistas medidas y escritas en la base de datos.
    pub analyzed: usize,
    /// Pistas omitidas (ReplayGain de etiquetas o ya medidas con `only_missing`).
    pub skipped: usize,
    /// Pistas que no se pudieron leer, decodificar o medir.
    pub failed: usize,
    pub cancelled: bool,
}

/// Mide la sonoridad integrada (LUFS) de `path`. Devuelve `Ok(None)` si se canceló.
pub fn measure_integrated_lufs(path: &Path, cancel: &AtomicBool) -> AppResult<Option<f64>> {
    let mut source = decode_file(path)?;
    let channels = source.channels().max(1);
    let rate = source.sample_rate();
    if rate == 0 {
        return Err(AppError::Audio(format!(
            "Formato de audio inválido en {}",
            path.display()
        )));
    }
    let mut meter = EbuR128::new(u32::from(channels), rate, Mode::I)
        .map_err(|e| AppError::Audio(format!("No se pudo iniciar el medidor EBU R128: {e}")))?;
    let ch = usize::from(channels);
    let chunk_len = CHUNK_FRAMES * ch;
    let mut buffer: Vec<f32> = Vec::with_capacity(chunk_len);
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Ok(None);
        }
        buffer.clear();
        buffer.extend(source.by_ref().take(chunk_len));
        let whole = buffer.len() - buffer.len() % ch;
        if whole > 0 {
            if let Some(frames) = buffer.get(..whole) {
                meter.add_frames_f32(frames).map_err(|e| {
                    AppError::Audio(format!("Error midiendo {}: {e}", path.display()))
                })?;
            }
        }
        if buffer.len() < chunk_len {
            break;
        }
    }
    let lufs = meter
        .loudness_global()
        .map_err(|e| AppError::Audio(format!("Error midiendo {}: {e}", path.display())))?;
    if !lufs.is_finite() {
        return Err(AppError::Audio(format!(
            "Sin señal medible (silencio) en {}",
            path.display()
        )));
    }
    Ok(Some(lufs))
}

/// Analiza `ids` en un hilo de trabajo (`cx-loudness`) y devuelve su `JoinHandle`.
///
/// - `only_missing`: omite pistas que ya tienen `loudness_lufs`.
/// - `cancel`: al ponerse a `true`, el análisis se detiene en el siguiente bloque de audio.
/// - `on_progress`: recibe eventos `working` como máximo a 4 Hz y uno final (`done` o `error`).
pub fn analyze_tracks<F>(
    db: Arc<Db>,
    ids: Vec<i64>,
    only_missing: bool,
    cancel: Arc<AtomicBool>,
    mut on_progress: F,
) -> AppResult<JoinHandle<LoudnessSummary>>
where
    F: FnMut(LoudnessProgressEvent) + Send + 'static,
{
    thread::Builder::new()
        .name("cx-loudness".into())
        .spawn(move || run_analysis(&db, &ids, only_missing, &cancel, &mut on_progress))
        .map_err(|e| AppError::Internal(format!("No se pudo crear el hilo de sonoridad: {e}")))
}

/// Resultado del análisis de una pista.
enum Outcome {
    Analyzed,
    Skipped,
    Failed,
    Cancelled,
}

fn analyze_one(db: &Db, id: i64, only_missing: bool, cancel: &AtomicBool) -> Outcome {
    let Ok(detail) = db.read(|conn| repo_tracks::get_track_detail(conn, id)) else {
        return Outcome::Failed;
    };
    if detail.replaygain_source == Some(ReplayGainSource::Tag)
        || (only_missing && detail.loudness_lufs.is_some())
    {
        return Outcome::Skipped;
    }
    match measure_integrated_lufs(Path::new(&detail.path), cancel) {
        Ok(Some(lufs)) => {
            let gain_db = REFERENCE_LUFS - lufs;
            match db.write(|conn| repo_tracks::set_track_loudness(conn, id, lufs, gain_db)) {
                Ok(true) => Outcome::Analyzed,
                Ok(false) => Outcome::Skipped,
                Err(_) => Outcome::Failed,
            }
        }
        Ok(None) => Outcome::Cancelled,
        Err(_) => Outcome::Failed,
    }
}

fn run_analysis<F>(
    db: &Db,
    ids: &[i64],
    only_missing: bool,
    cancel: &AtomicBool,
    on_progress: &mut F,
) -> LoudnessSummary
where
    F: FnMut(LoudnessProgressEvent),
{
    let total = ids.len();
    let mut summary = LoudnessSummary::default();
    let mut done = 0_usize;
    let mut last_emit: Option<Instant> = None;

    for &id in ids {
        if cancel.load(Ordering::Relaxed) {
            summary.cancelled = true;
            break;
        }
        if last_emit.is_none_or(|t| t.elapsed() >= PROGRESS_INTERVAL) {
            last_emit = Some(Instant::now());
            on_progress(LoudnessProgressEvent {
                phase: LoudnessPhase::Working,
                done,
                total,
                current_track_id: Some(id),
                message: None,
            });
        }
        match analyze_one(db, id, only_missing, cancel) {
            Outcome::Analyzed => summary.analyzed += 1,
            Outcome::Skipped => summary.skipped += 1,
            Outcome::Failed => summary.failed += 1,
            Outcome::Cancelled => {
                summary.cancelled = true;
                break;
            }
        }
        done += 1;
    }

    let all_failed = summary.failed > 0 && summary.analyzed == 0 && summary.skipped == 0;
    let message = if summary.cancelled {
        Some("Análisis cancelado".to_string())
    } else if summary.failed > 0 {
        Some(format!(
            "{} pista(s) no se pudieron analizar",
            summary.failed
        ))
    } else {
        None
    };
    on_progress(LoudnessProgressEvent {
        phase: if all_failed && !summary.cancelled {
            LoudnessPhase::Error
        } else {
            LoudnessPhase::Done
        },
        done,
        total,
        current_track_id: None,
        message,
    });
    summary
}

#[cfg(test)]
mod tests {
    use std::f32::consts::PI;
    use std::path::PathBuf;
    use std::sync::mpsc;

    use super::*;
    use crate::db::repo_tracks::TrackUpsert;
    use crate::state::RootKind;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(prefix: &str) -> Self {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let path = std::env::temp_dir().join(format!(
                "cx_wp43_loud_{prefix}_{}_{nanos}",
                std::process::id()
            ));
            std::fs::create_dir_all(&path).expect("crear dir temporal");
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Seno de 1 kHz estéreo con amplitud de pico `dbfs` (EBU Tech 3341: -23 dBFS => -23 LUFS).
    fn write_tone(path: &Path, dbfs: f32, secs: u32) {
        let rate = 48_000_u32;
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: rate,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let amp = 10.0_f32.powf(dbfs / 20.0) * f32::from(i16::MAX);
        let mut writer = hound::WavWriter::create(path, spec).expect("crear wav");
        for n in 0..rate * secs {
            let v = (2.0 * PI * 1_000.0 * n as f32 / rate as f32).sin() * amp;
            writer.write_sample(v as i16).expect("muestra L");
            writer.write_sample(v as i16).expect("muestra R");
        }
        writer.finalize().expect("cerrar wav");
    }

    fn insert_track(db: &Db, root_id: i64, path: &Path, replaygain_db: Option<f64>) -> i64 {
        let upsert = TrackUpsert {
            root_id,
            path: path.to_string_lossy().into_owned(),
            size: 1,
            mtime: 1,
            ctime: None,
            title: None,
            artist: None,
            album: None,
            album_artist: None,
            track_no: None,
            disc_no: None,
            year: None,
            genre: None,
            duration_ms: None,
            sample_rate: None,
            bitrate: None,
            codec: None,
            artwork_id: None,
            replaygain_db,
            waveform: None,
        };
        db.write(|conn| repo_tracks::upsert_track(conn, &upsert))
            .expect("insertar pista")
    }

    #[test]
    fn reference_tone_measures_within_half_lu_and_writes_gain() {
        let dir = TempDir::new("tone");
        let wav = dir.0.join("tone.wav");
        write_tone(&wav, -23.0, 5);

        let lufs = measure_integrated_lufs(&wav, &AtomicBool::new(false))
            .expect("medir")
            .expect("sin cancelar");
        assert!((lufs + 23.0).abs() <= 0.5, "sonoridad {lufs} LUFS");

        let db = Arc::new(Db::open_in_memory().expect("db"));
        let root = db
            .write(|conn| repo_tracks::add_root(conn, &dir.0.to_string_lossy(), RootKind::Local))
            .expect("raíz");
        let analyzed_id = insert_track(&db, root.id, &wav, None);
        let tagged_wav = dir.0.join("tagged.wav");
        std::fs::copy(&wav, &tagged_wav).expect("copiar");
        let tagged_id = insert_track(&db, root.id, &tagged_wav, Some(-1.5));

        let (tx, rx) = mpsc::channel();
        let handle = analyze_tracks(
            Arc::clone(&db),
            vec![analyzed_id, tagged_id],
            false,
            Arc::new(AtomicBool::new(false)),
            move |evt| {
                let _ = tx.send(evt);
            },
        )
        .expect("lanzar");
        let summary = handle.join().expect("hilo");
        assert_eq!(summary.analyzed, 1);
        assert_eq!(summary.skipped, 1);
        assert!(!summary.cancelled);

        let events: Vec<LoudnessProgressEvent> = rx.try_iter().collect();
        let last = events.last().expect("evento final");
        assert_eq!(last.phase, LoudnessPhase::Done);
        assert_eq!((last.done, last.total), (2, 2));

        let detail = db
            .read(|conn| repo_tracks::get_track_detail(conn, analyzed_id))
            .expect("detalle");
        let stored = detail.loudness_lufs.expect("loudness_lufs");
        assert!((stored + 23.0).abs() <= 0.5);
        let gain = detail.replaygain_db.expect("replaygain_db");
        assert!((gain - (REFERENCE_LUFS - stored)).abs() < 1e-9);
        assert_eq!(detail.replaygain_source, Some(ReplayGainSource::Analyzed));

        // La pista con ReplayGain de etiquetas no se toca.
        let tagged = db
            .read(|conn| repo_tracks::get_track_detail(conn, tagged_id))
            .expect("detalle");
        assert_eq!(tagged.replaygain_db, Some(-1.5));
        assert_eq!(tagged.replaygain_source, Some(ReplayGainSource::Tag));
        assert_eq!(tagged.loudness_lufs, None);
    }

    #[test]
    fn analysis_can_be_cancelled() {
        let dir = TempDir::new("cancel");
        let db = Arc::new(Db::open_in_memory().expect("db"));
        let root = db
            .write(|conn| repo_tracks::add_root(conn, &dir.0.to_string_lossy(), RootKind::Local))
            .expect("raíz");
        let mut ids = Vec::new();
        for i in 0..3 {
            let wav = dir.0.join(format!("t{i}.wav"));
            write_tone(&wav, -20.0, 2);
            ids.push(insert_track(&db, root.id, &wav, None));
        }

        // Cancelado antes de empezar: no se mide nada y llega un único evento final.
        let cancel = Arc::new(AtomicBool::new(true));
        let (tx, rx) = mpsc::channel();
        let summary = analyze_tracks(Arc::clone(&db), ids.clone(), true, cancel, move |e| {
            let _ = tx.send(e);
        })
        .expect("lanzar")
        .join()
        .expect("hilo");
        assert!(summary.cancelled);
        assert_eq!(summary.analyzed, 0);
        let events: Vec<LoudnessProgressEvent> = rx.try_iter().collect();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].phase, LoudnessPhase::Done);
        assert_eq!(events[0].message.as_deref(), Some("Análisis cancelado"));

        // Cancelación durante la medición: se corta en el siguiente bloque.
        let flag = AtomicBool::new(false);
        let wav = dir.0.join("t0.wav");
        flag.store(true, Ordering::Relaxed);
        assert_eq!(measure_integrated_lufs(&wav, &flag).expect("medir"), None);

        // Cancelación desde el callback de progreso tras la primera pista.
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_cb = Arc::clone(&cancel);
        let summary = analyze_tracks(Arc::clone(&db), ids, true, cancel, move |e| {
            if e.phase == LoudnessPhase::Working {
                cancel_cb.store(true, Ordering::Relaxed);
            }
        })
        .expect("lanzar")
        .join()
        .expect("hilo");
        assert!(summary.cancelled);
        assert_eq!(summary.analyzed, 0, "la primera pista se corta en curso");
    }
}
