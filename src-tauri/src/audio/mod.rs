//! Módulo del motor de audio y análisis FFT.

pub mod analyzer;
pub mod backend;
pub mod dsp;
pub mod engine;
pub mod headless;
pub mod opus_decoder;
pub mod rodio_backend;
pub mod source;
pub mod stream_buffer;
pub mod symphonia_source;

pub use analyzer::{
    band_frequency_bounds, frequency_to_band, precalculate_hann_window, AnalyzerWorker,
    SpectrumAnalyzer, ANALYZER_INTERVAL, FFT_SIZE, MAX_FREQ, MIN_FREQ, NUM_BANDS,
};
pub use backend::{
    AudioBackend, DeviceProbe, DeviceSnapshot, OutputInfo, PlaybackControls, TrackInfo,
    FADE_DURATION,
};
pub use dsp::{
    compute_eq, parse_autoeq, validate_dsp, DspControls, DspLink, EqCoefficients, SpeedMode,
    MAX_CROSSFADE_MS, MAX_EQ_BANDS, MAX_SPEED, MIN_SPEED,
};
pub use engine::{
    trailing_silence_cut, AudioCommand, AudioEngine, EngineChannels, EngineEvent, TapStream,
    DEVICE_POLL_INTERVAL, POSITION_INTERVAL, TAP_CAPACITY,
};
pub use headless::HeadlessBackend;
pub use rodio_backend::{list_audio_devices, RodioBackend};
pub use source::{
    build_stream_source, build_track_source, decode_file, ControlledSource, DecodedSource,
    SampleTap, TapSink, TrackSource,
};
pub use stream_buffer::{open_stream_source, StreamBuffer, StreamPcmSource};

#[cfg(test)]
mod tests {
    use std::f32::consts::PI;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::Receiver;
    use std::sync::Arc;
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

    use ringbuf::traits::{Consumer, Observer, Split};
    use ringbuf::HeapRb;
    use rodio::buffer::SamplesBuffer;

    use crate::error::ErrorCode;
    use crate::state::{AbLoop, PlayerStatus};

    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    struct TempDirGuard {
        path: PathBuf,
    }

    impl TempDirGuard {
        fn new(prefix: &str) -> Result<Self, Box<dyn std::error::Error>> {
            let nanos = match SystemTime::now().duration_since(UNIX_EPOCH) {
                Ok(d) => d.as_nanos(),
                Err(_) => 0,
            };
            let path = std::env::temp_dir().join(format!(
                "cx_player_wp06_{prefix}_{}_{nanos}",
                std::process::id()
            ));
            fs::create_dir_all(&path)?;
            Ok(Self { path })
        }

        fn path(&self) -> &Path {
            &self.path
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn write_test_wav(
        path: &Path,
        sample_rate: u32,
        channels: u16,
        duration_ms: u64,
    ) -> TestResult {
        let spec = hound::WavSpec {
            channels,
            sample_rate,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(path, spec)?;
        let total_frames = (u64::from(sample_rate) * duration_ms) / 1000;
        for frame in 0..total_frames {
            let t = frame as f32 / sample_rate as f32;
            let val = (2.0 * PI * 440.0 * t).sin();
            let sample = (val * 16_000.0) as i16;
            for _ in 0..channels {
                writer.write_sample(sample)?;
            }
        }
        writer.finalize()?;
        Ok(())
    }

    fn recv_until<F>(
        rx: &Receiver<EngineEvent>,
        timeout: Duration,
        mut predicate: F,
    ) -> Result<EngineEvent, Box<dyn std::error::Error>>
    where
        F: FnMut(&EngineEvent) -> bool,
    {
        let deadline = Instant::now() + timeout;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err("Tiempo de espera agotado esperando EngineEvent".into());
            }
            let event = rx.recv_timeout(remaining)?;
            if predicate(&event) {
                return Ok(event);
            }
        }
    }

    #[test]
    fn controlled_source_applies_80ms_fade_and_tracks_position() -> TestResult {
        let sample_rate = 1_000_u32;
        let channels = 2_u16;
        // 300 ms de muestras constantes = 1.0
        let total_frames = 300_usize;
        let samples = vec![1.0_f32; total_frames * usize::from(channels)];
        let buffer = SamplesBuffer::new(channels, sample_rate, samples);

        let controls = PlaybackControls::new();
        let mut source = ControlledSource::new(buffer, Arc::clone(&controls));

        // Al iniciar, ganancia = 1.0
        assert!((source.current_gain() - 1.0).abs() < 1e-5);

        // Solicitamos fade-out a 0.0 (80 ms = 80 frames a 1000 Hz)
        controls.set_gain_target(0.0);
        for _ in 0..(40 * usize::from(channels)) {
            let _ = source
                .next()
                .ok_or("Muestra esperada a mitad de fade-out")?;
        }
        // A los 40 ms la ganancia debe estar cerca de 0.5
        assert!(
            (source.current_gain() - 0.5).abs() < 0.05,
            "Ganancia a mitad del fade-out inesperada: {}",
            source.current_gain()
        );

        for _ in 0..(40 * usize::from(channels)) {
            let _ = source
                .next()
                .ok_or("Muestra esperada al final de fade-out")?;
        }
        assert!(
            source.current_gain().abs() < 1e-4,
            "La ganancia tras 80 ms debe ser 0.0, fue {}",
            source.current_gain()
        );

        // Ahora fade-in de vuelta a 1.0 durante 80 ms
        controls.set_gain_target(1.0);
        for _ in 0..(80 * usize::from(channels)) {
            let _ = source.next().ok_or("Muestra esperada en fade-in")?;
        }
        assert!(
            (source.current_gain() - 1.0).abs() < 1e-4,
            "La ganancia tras 80 ms de fade-in debe ser 1.0, fue {}",
            source.current_gain()
        );

        // Consumimos los 160 frames llevamos 160 ms
        let pos_ms = controls.position().as_millis();
        assert_eq!(pos_ms, 160);
        assert!(!controls.is_finished());

        // Consumir el resto marca finished = true
        while source.next().is_some() {}
        assert!(controls.is_finished());
        assert_eq!(controls.position().as_millis(), 300);
        Ok(())
    }

    #[test]
    fn sample_tap_is_lock_free_and_respects_enabled_flag() -> TestResult {
        let enabled = Arc::new(AtomicBool::new(true));
        let (producer, mut consumer) = HeapRb::<f32>::new(8).split();
        let tap = TapSink::new(producer, Arc::clone(&enabled));

        // 20 muestras aunque el ring buffer solo tiene capacidad 8: no debe bloquear ni fallar
        let samples: Vec<f32> = (0..20).map(|i| i as f32).collect();
        let buffer = SamplesBuffer::new(1, 44_100, samples);
        let mut tapped = SampleTap::new(buffer, tap);

        let collected: Vec<f32> = (&mut tapped).collect();
        assert_eq!(collected.len(), 20);
        assert_eq!(consumer.occupied_len(), 8);

        let mut popped = Vec::new();
        while let Some(v) = consumer.try_pop() {
            popped.push(v);
        }
        assert_eq!(popped, vec![0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0]);

        // Si deshabilitamos el tap, no empuja muestras
        enabled.store(false, Ordering::Relaxed);
        let (producer2, consumer2) = HeapRb::<f32>::new(8).split();
        let tap2 = TapSink::new(producer2, enabled);
        let buffer2 = SamplesBuffer::new(1, 44_100, vec![1.0_f32; 4]);
        let mut tapped2 = SampleTap::new(buffer2, tap2);
        let out2: Vec<f32> = (&mut tapped2).collect();
        assert_eq!(out2.len(), 4);
        assert_eq!(consumer2.occupied_len(), 0);
        Ok(())
    }

    #[test]
    fn engine_plays_pauses_resumes_seeks_and_finishes_headless() -> TestResult {
        let dir = TempDirGuard::new("headless")?;
        let wav_path = dir.path().join("fixture.wav");
        write_test_wav(&wav_path, 44_100, 2, 900)?;

        let (engine, channels) = AudioEngine::spawn(|| Ok(HeadlessBackend::new(1.0)))?;

        // Volumen 0 para cumplir criterio de aceptación
        engine.send(AudioCommand::SetVolume(0.0))?;
        let vol_evt = recv_until(&channels.events, Duration::from_secs(2), |evt| {
            matches!(
                evt,
                EngineEvent::StateChanged { volume, .. } if volume.abs() < f32::EPSILON
            )
        })?;
        assert!(vol_evt.to_state_event(Some(7)).is_some());

        // Reproducir fixture
        engine.send(AudioCommand::Play(wav_path))?;

        recv_until(&channels.events, Duration::from_secs(2), |evt| {
            matches!(
                evt,
                EngineEvent::StateChanged {
                    status: PlayerStatus::Loading,
                    ..
                }
            )
        })?;

        let playing_evt = recv_until(&channels.events, Duration::from_secs(2), |evt| {
            matches!(
                evt,
                EngineEvent::StateChanged {
                    status: PlayerStatus::Playing,
                    ..
                }
            )
        })?;
        if let EngineEvent::StateChanged { duration_ms, .. } = playing_evt {
            let dur = duration_ms.ok_or("Se esperaba duración del WAV")?;
            assert!((dur - 900).abs() <= 20, "Duración inesperada: {dur} ms");
        }

        // Verificar que llega el TapStream y recibe muestras reales
        let tap_stream = channels.taps.recv_timeout(Duration::from_secs(2))?;
        assert_eq!(tap_stream.sample_rate, 44_100);
        assert_eq!(tap_stream.channels, 2);

        // Esperar avance de posición (> 0 ms)
        recv_until(
            &channels.events,
            Duration::from_secs(2),
            |evt| matches!(evt, EngineEvent::Position(pos) if pos.position_ms >= 50),
        )?;
        assert!(tap_stream.consumer.occupied_len() > 0);

        // Pausar (con rampa de 80 ms) y reanudar
        engine.send(AudioCommand::Pause)?;
        recv_until(&channels.events, Duration::from_secs(2), |evt| {
            matches!(
                evt,
                EngineEvent::StateChanged {
                    status: PlayerStatus::Paused,
                    ..
                }
            )
        })?;
        // Dejar que se complete la rampa de fade-out de 80 ms
        std::thread::sleep(Duration::from_millis(100));

        engine.send(AudioCommand::Resume)?;
        recv_until(&channels.events, Duration::from_secs(2), |evt| {
            matches!(
                evt,
                EngineEvent::StateChanged {
                    status: PlayerStatus::Playing,
                    ..
                }
            )
        })?;

        // Seek a mitad de la pista (450 ms) con desviación < 100 ms
        let target_ms = 450_u64;
        engine.send(AudioCommand::Seek(Duration::from_millis(target_ms)))?;
        let seek_pos_evt = recv_until(&channels.events, Duration::from_secs(2), |evt| {
            if let EngineEvent::Position(pos) = evt {
                pos.position_ms.abs_diff(target_ms) < 100
            } else {
                false
            }
        })?;
        if let EngineEvent::Position(pos) = seek_pos_evt {
            let diff = pos.position_ms.abs_diff(target_ms);
            assert!(
                diff < 100,
                "Desviación de seek {diff} ms excede el límite de 100 ms"
            );
        }

        // Esperar a que termine la pista y emita TrackEnded + Stopped
        recv_until(&channels.events, Duration::from_secs(3), |evt| {
            matches!(evt, EngineEvent::TrackEnded)
        })?;
        recv_until(&channels.events, Duration::from_secs(2), |evt| {
            matches!(
                evt,
                EngineEvent::StateChanged {
                    status: PlayerStatus::Stopped,
                    ..
                }
            )
        })?;

        engine.shutdown()?;
        Ok(())
    }

    #[test]
    fn engine_handles_corrupt_and_missing_files_without_panic() -> TestResult {
        let dir = TempDirGuard::new("errors")?;
        let corrupt_path = dir.path().join("corrupt.wav");
        fs::write(&corrupt_path, b"NOT_A_VALID_AUDIO_FILE_HEADER_1234567890")?;
        let missing_path = dir.path().join("does_not_exist.wav");
        let valid_path = dir.path().join("valid.wav");
        write_test_wav(&valid_path, 22_050, 1, 250)?;

        let (engine, channels) = AudioEngine::spawn(|| Ok(HeadlessBackend::new(1.0)))?;

        // 1. Archivo corrupto -> EngineEvent::Error(AudioError) + Stopped
        engine.send(AudioCommand::Play(corrupt_path))?;
        let err_evt = recv_until(&channels.events, Duration::from_secs(2), |evt| {
            matches!(evt, EngineEvent::Error { .. })
        })?;
        assert!(matches!(
            err_evt,
            EngineEvent::Error {
                code: ErrorCode::AudioError,
                ..
            }
        ));
        assert!(err_evt.to_error_event(Some(42)).is_some());

        recv_until(&channels.events, Duration::from_secs(2), |evt| {
            matches!(
                evt,
                EngineEvent::StateChanged {
                    status: PlayerStatus::Stopped,
                    ..
                }
            )
        })?;

        // 2. Archivo inexistente -> EngineEvent::Error(IoError) + Stopped
        engine.send(AudioCommand::Play(missing_path))?;
        let io_evt = recv_until(&channels.events, Duration::from_secs(2), |evt| {
            matches!(evt, EngineEvent::Error { .. })
        })?;
        assert!(matches!(
            io_evt,
            EngineEvent::Error {
                code: ErrorCode::IoError,
                ..
            }
        ));

        // 3. El motor sigue vivo y puede reproducir un archivo válido tras los errores
        engine.send(AudioCommand::Play(valid_path))?;
        recv_until(&channels.events, Duration::from_secs(2), |evt| {
            matches!(
                evt,
                EngineEvent::StateChanged {
                    status: PlayerStatus::Playing,
                    ..
                }
            )
        })?;
        engine.send(AudioCommand::Stop)?;
        recv_until(&channels.events, Duration::from_secs(2), |evt| {
            matches!(
                evt,
                EngineEvent::StateChanged {
                    status: PlayerStatus::Stopped,
                    ..
                }
            )
        })?;

        engine.shutdown()?;
        Ok(())
    }

    #[test]
    fn rodio_or_headless_backend_smoke_test_at_zero_volume() -> TestResult {
        let dir = TempDirGuard::new("rodio_smoke")?;
        let wav_path = dir.path().join("smoke.wav");
        write_test_wav(&wav_path, 44_100, 2, 300)?;

        // Si el entorno tiene dispositivo de salida usa RodioBackend; en CI sin audio evita WASAPI COM y usa HeadlessBackend
        let spawned = if std::env::var_os("CI").is_some() {
            AudioEngine::spawn(|| Ok(HeadlessBackend::default()))?
        } else {
            AudioEngine::spawn_default()
                .or_else(|_| AudioEngine::spawn(|| Ok(HeadlessBackend::default())))?
        };
        let (engine, channels) = spawned;

        engine.send(AudioCommand::SetVolume(0.0))?;
        engine.send(AudioCommand::Play(wav_path))?;

        recv_until(&channels.events, Duration::from_secs(2), |evt| {
            matches!(
                evt,
                EngineEvent::StateChanged {
                    status: PlayerStatus::Playing,
                    ..
                }
            )
        })?;

        engine.send(AudioCommand::Seek(Duration::from_millis(150)))?;
        let pos_evt = recv_until(
            &channels.events,
            Duration::from_secs(2),
            |evt| matches!(evt, EngineEvent::Position(p) if p.position_ms >= 100),
        )?;
        if let EngineEvent::Position(pos) = pos_evt {
            assert!(pos.position_ms.abs_diff(150) < 100);
        }

        engine.shutdown()?;
        Ok(())
    }

    #[test]
    fn engine_gapless_transition_with_set_next() -> TestResult {
        let dir = TempDirGuard::new("gapless")?;
        let wav1 = dir.path().join("track1.wav");
        let wav2 = dir.path().join("track2.wav");
        write_test_wav(&wav1, 44_100, 2, 250)?;
        write_test_wav(&wav2, 44_100, 2, 350)?;

        let (engine, channels) = AudioEngine::spawn(|| Ok(HeadlessBackend::new(2.0)))?;
        engine.send(AudioCommand::SetVolume(0.0))?;
        engine.send(AudioCommand::Play(wav1))?;
        engine.send(AudioCommand::SetNext(Some(wav2)))?;

        // Esperar primer Playing
        recv_until(&channels.events, Duration::from_secs(2), |evt| {
            matches!(
                evt,
                EngineEvent::StateChanged {
                    status: PlayerStatus::Playing,
                    ..
                }
            )
        })?;

        // Debe emitir TrackTransitioned sin pasar por Stopped
        let mut saw_stopped_before_transition = false;
        let transition_evt = recv_until(&channels.events, Duration::from_secs(3), |evt| {
            if matches!(
                evt,
                EngineEvent::StateChanged {
                    status: PlayerStatus::Stopped,
                    ..
                }
            ) {
                saw_stopped_before_transition = true;
            }
            matches!(evt, EngineEvent::TrackTransitioned { .. })
        })?;
        assert!(
            !saw_stopped_before_transition,
            "La transición gapless no debe pasar por Stopped"
        );
        if let EngineEvent::TrackTransitioned { duration_ms } = transition_evt {
            let dur = duration_ms.ok_or("Duración esperada en TrackTransitioned")?;
            assert!(
                (dur - 350).abs() <= 20,
                "Duración de segunda pista inesperada: {dur}"
            );
        }

        // Tras terminar la segunda pista (sin más next), debe emitir TrackEnded
        recv_until(&channels.events, Duration::from_secs(3), |evt| {
            matches!(evt, EngineEvent::TrackEnded)
        })?;

        engine.shutdown()?;
        Ok(())
    }

    #[test]
    fn controlled_source_applies_replay_gain_and_soft_limiter() -> TestResult {
        let controls = PlaybackControls::new();
        // -6.0206 dB ~= 0.5x
        controls.set_replay_gain_db(true, Some(-6.0206), 0.0);
        let linear = controls.replay_gain_linear();
        assert!(
            (linear - 0.5).abs() < 0.01,
            "Ganancia lineal inesperada para -6 dB: {linear}"
        );

        let buffer = SamplesBuffer::new(1, 1_000, vec![0.8_f32, -0.8_f32, 0.9_f32, -0.9_f32]);
        let mut source = ControlledSource::new(buffer, Arc::clone(&controls));

        let s0 = source.next().ok_or("Muestra 0 esperada")?;
        let s1 = source.next().ok_or("Muestra 1 esperada")?;
        assert!((s0 - 0.4).abs() < 0.02, "s0 inesperada: {s0}");
        assert!((s1 + 0.4).abs() < 0.02, "s1 inesperada: {s1}");

        // Ganancia positiva alta (+12 dB -> ~3.98x) debe ser limitada a [-1.0, 1.0]
        controls.set_replay_gain_db(true, Some(10.0), 2.0);
        let s2 = source.next().ok_or("Muestra 2 esperada")?;
        let s3 = source.next().ok_or("Muestra 3 esperada")?;
        assert!(
            (s2 - 1.0).abs() < f32::EPSILON,
            "Debe clampear a +1.0: {s2}"
        );
        assert!(
            (s3 + 1.0).abs() < f32::EPSILON,
            "Debe clampear a -1.0: {s3}"
        );

        // Desactivar ReplayGain vuelve a 1.0
        controls.set_replay_gain_db(false, Some(-6.0), -3.0);
        assert!((controls.replay_gain_linear() - 1.0).abs() < f32::EPSILON);
        Ok(())
    }

    #[test]
    fn engine_ab_loop_seeks_back_to_start_automatically() -> TestResult {
        let dir = TempDirGuard::new("ab_loop")?;
        let wav_path = dir.path().join("loop.wav");
        write_test_wav(&wav_path, 44_100, 1, 1_200)?;

        let (engine, channels) = AudioEngine::spawn(|| Ok(HeadlessBackend::new(1.0)))?;
        engine.send(AudioCommand::SetVolume(0.0))?;
        engine.send(AudioCommand::SetAbLoop(AbLoop {
            start_ms: Some(120),
            end_ms: Some(450),
            active: true,
        }))?;
        engine.send(AudioCommand::Play(wav_path))?;

        recv_until(&channels.events, Duration::from_secs(2), |evt| {
            matches!(
                evt,
                EngineEvent::StateChanged {
                    status: PlayerStatus::Playing,
                    ..
                }
            )
        })?;

        // Primero avanzamos más allá de 200 ms (tick de posición de 250 ms) y luego observamos el retorno a ~120 ms
        recv_until(
            &channels.events,
            Duration::from_secs(2),
            |evt| matches!(evt, EngineEvent::Position(p) if p.position_ms >= 200),
        )?;

        let looped_pos = recv_until(
            &channels.events,
            Duration::from_secs(2),
            |evt| matches!(evt, EngineEvent::Position(p) if (100..=170).contains(&p.position_ms)),
        )?;
        if let EngineEvent::Position(p) = looped_pos {
            assert!((100..=170).contains(&p.position_ms));
        }

        // Desactivar bucle A-B permite que continúe
        engine.send(AudioCommand::SetAbLoop(AbLoop {
            start_ms: Some(120),
            end_ms: Some(450),
            active: false,
        }))?;

        engine.shutdown()?;
        Ok(())
    }

    #[test]
    fn engine_sleep_timer_pauses_playback_when_expired() -> TestResult {
        let dir = TempDirGuard::new("sleep_timer")?;
        let wav_path = dir.path().join("sleep.wav");
        write_test_wav(&wav_path, 44_100, 1, 1_500)?;

        let (engine, channels) = AudioEngine::spawn(|| Ok(HeadlessBackend::new(1.0)))?;
        engine.send(AudioCommand::SetVolume(0.0))?;
        engine.send(AudioCommand::Play(wav_path))?;

        recv_until(&channels.events, Duration::from_secs(2), |evt| {
            matches!(
                evt,
                EngineEvent::StateChanged {
                    status: PlayerStatus::Playing,
                    ..
                }
            )
        })?;

        engine.send(AudioCommand::SetSleepTimer(Some(Duration::from_millis(
            120,
        ))))?;

        recv_until(&channels.events, Duration::from_secs(2), |evt| {
            matches!(
                evt,
                EngineEvent::StateChanged {
                    status: PlayerStatus::Paused,
                    ..
                }
            )
        })?;

        engine.shutdown()?;
        Ok(())
    }

    #[test]
    fn list_devices_and_set_device_do_not_panic() -> TestResult {
        let devices = list_audio_devices();
        if let Some(default_count) = Some(devices.iter().filter(|d| d.is_default).count()) {
            assert!(default_count <= 1);
        }

        let (engine, _channels) = AudioEngine::spawn(|| Ok(HeadlessBackend::new(1.0)))?;
        engine.send(AudioCommand::SetDevice(Some("Mock Output".to_string())))?;
        engine.send(AudioCommand::SetDevice(None))?;
        engine.shutdown()?;
        Ok(())
    }

    #[test]
    fn engine_play_at_seeks_before_emitting_playing_and_reports_real_duration() -> TestResult {
        let dir = TempDirGuard::new("play_at")?;
        let wav_path = dir.path().join("long.wav");
        write_test_wav(&wav_path, 44_100, 2, 1_500)?;

        let (engine, channels) = AudioEngine::spawn(|| Ok(HeadlessBackend::new(1.0)))?;
        engine.send(AudioCommand::SetVolume(0.0))?;
        engine.send(AudioCommand::PlayAt(wav_path, Duration::from_millis(700)))?;

        let playing_evt = recv_until(&channels.events, Duration::from_secs(2), |evt| {
            matches!(
                evt,
                EngineEvent::StateChanged {
                    status: PlayerStatus::Playing,
                    ..
                }
            )
        })?;
        match playing_evt {
            EngineEvent::StateChanged { duration_ms, .. } => {
                let dur = duration_ms.ok_or("Expected real duration_ms from PlayAt")?;
                assert!(
                    (1_450..=1_550).contains(&dur),
                    "Expected ~1500 ms duration, got {dur}"
                );
            }
            _ => unreachable!(),
        }

        // El primer Position tras PlayAt debe llegar ya en ~700 ms (nunca un parpadeo a 0 ms).
        let first_pos = recv_until(&channels.events, Duration::from_secs(2), |evt| {
            matches!(evt, EngineEvent::Position(_))
        })?;
        match first_pos {
            EngineEvent::Position(p) => {
                assert!(
                    p.position_ms >= 650,
                    "PlayAt should emit seeked position (~700ms), got {}ms",
                    p.position_ms
                );
            }
            _ => unreachable!(),
        }

        // Seek posterior hacia atrás mientras suena funciona sin error.
        engine.send(AudioCommand::Seek(Duration::from_millis(200)))?;
        let sought_pos = recv_until(
            &channels.events,
            Duration::from_secs(2),
            |evt| matches!(evt, EngineEvent::Position(p) if p.position_ms < 450),
        )?;
        match sought_pos {
            EngineEvent::Position(p) => {
                assert!(p.position_ms >= 150 && p.position_ms < 450);
            }
            _ => unreachable!(),
        }

        engine.shutdown()?;
        Ok(())
    }
}
