//! Tests del WP43: crossfade, saltar silencios, velocidad y `SetDsp`.

use std::f32::consts::PI;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use ringbuf::traits::Split;
use ringbuf::HeapRb;
use rodio::buffer::SamplesBuffer;

use crate::audio::source::build_track_source;
use crate::audio::{
    trailing_silence_cut, AudioCommand, AudioEngine, ControlledSource, EngineEvent,
    HeadlessBackend, PlaybackControls, SampleTap, TapSink,
};
use crate::error::{AppError, ErrorCode};
use crate::state::{AudioPathInfo, DspConfig, PlayerStatus};

use super::tests::allocations;
use super::*;

type TestResult = Result<(), Box<dyn std::error::Error>>;

struct TempDir(PathBuf);

impl TempDir {
    fn new(prefix: &str) -> Result<Self, Box<dyn std::error::Error>> {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path =
            std::env::temp_dir().join(format!("cx_wp43_{prefix}_{}_{nanos}", std::process::id()));
        std::fs::create_dir_all(&path)?;
        Ok(Self(path))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// WAV estéreo: `silence_ms` de silencio, `tone_ms` de seno de 440 Hz y `tail_ms` de silencio.
fn write_wav(path: &Path, rate: u32, silence_ms: u64, tone_ms: u64, tail_ms: u64) -> TestResult {
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: rate,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(path, spec)?;
    let frames = |ms: u64| u64::from(rate) * ms / 1000;
    for _ in 0..frames(silence_ms) {
        writer.write_sample(0_i16)?;
        writer.write_sample(0_i16)?;
    }
    for n in 0..frames(tone_ms) {
        let v = (2.0 * PI * 440.0 * n as f32 / rate as f32).sin();
        let s = (v * 16_000.0) as i16;
        writer.write_sample(s)?;
        writer.write_sample(s)?;
    }
    for _ in 0..frames(tail_ms) {
        writer.write_sample(0_i16)?;
        writer.write_sample(0_i16)?;
    }
    writer.finalize()?;
    Ok(())
}

fn sine(freq: f32, rate: u32, channels: u16, frames: usize) -> Vec<f32> {
    let mut out = Vec::with_capacity(frames * usize::from(channels));
    for n in 0..frames {
        let v = 0.5 * (2.0 * PI * freq * n as f32 / rate as f32).sin();
        for _ in 0..channels {
            out.push(v);
        }
    }
    out
}

fn source_with(
    samples: Vec<f32>,
    channels: u16,
    rate: u32,
    dsp: &Arc<DspControls>,
    controls: Arc<PlaybackControls>,
) -> ControlledSource<SamplesBuffer<f32>> {
    let (_tx, rx) = eq_queue();
    let link = DspLink::new(rx, EqCoefficients::default(), Arc::clone(dsp));
    ControlledSource::with_dsp(SamplesBuffer::new(channels, rate, samples), controls, link)
}

fn zero_crossings(samples: &[f32]) -> usize {
    samples
        .windows(2)
        .filter(|w| (w[0] < 0.0) != (w[1] < 0.0))
        .count()
}

fn db(linear: f32) -> f32 {
    20.0 * linear.max(f32::MIN_POSITIVE).log10()
}

// ---------------------------------------------------------------------------
// Crossfade
// ---------------------------------------------------------------------------

#[test]
fn crossfade_is_equal_power_with_minus_3_db_per_source_at_midpoint() -> TestResult {
    let rate = 1_000_u32;
    let dsp = DspControls::new();

    // Entrante: fundido de entrada de 1 s (1000 frames).
    let in_controls = PlaybackControls::new();
    in_controls.set_crossfade_in_ms(1_000);
    let mut incoming = source_with(vec![1.0; 3_000], 1, rate, &dsp, in_controls);
    // Saliente: fundido de salida de 1 s iniciado ahora.
    let out_controls = PlaybackControls::new();
    let mut outgoing = source_with(vec![1.0; 3_000], 1, rate, &dsp, Arc::clone(&out_controls));
    out_controls.start_crossfade_out(1_000);

    let mut last = (0.0_f32, 0.0_f32);
    for _ in 0..=500 {
        last = (
            incoming.next().ok_or("entrante")?,
            outgoing.next().ok_or("saliente")?,
        );
    }
    let (g_in, g_out) = last;
    assert!((db(g_in) + 3.01).abs() < 0.1, "entrante {} dB", db(g_in));
    assert!((db(g_out) + 3.01).abs() < 0.1, "saliente {} dB", db(g_out));
    // Igual potencia: la suma de potencias se mantiene en 1.
    assert!((g_in * g_in + g_out * g_out - 1.0).abs() < 0.01);

    // El saliente termina al acabar su fundido aunque le quede audio; el entrante sigue a 1.0.
    let remaining_out = outgoing.by_ref().count();
    assert!(
        remaining_out <= 500,
        "saliente siguió {remaining_out} frames"
    );
    assert!(out_controls.is_finished());
    for _ in 0..600 {
        let _ = incoming.next().ok_or("entrante")?;
    }
    assert!((incoming.crossfade_gain() - 1.0).abs() < f32::EPSILON);
    Ok(())
}

// ---------------------------------------------------------------------------
// Saltar silencios
// ---------------------------------------------------------------------------

#[test]
fn leading_silence_is_trimmed_when_skip_silence_is_enabled() -> TestResult {
    let dir = TempDir::new("lead")?;
    let wav = dir.0.join("lead.wav");
    write_wav(&wav, 44_100, 1_000, 500, 0)?;

    let build = |skip: bool| -> Result<_, AppError> {
        let dsp = DspControls::new();
        dsp.set_skip_silence(skip);
        let controls = PlaybackControls::new();
        let (_tx, rx) = eq_queue();
        let link = DspLink::new(rx, EqCoefficients::default(), dsp);
        let (source, _info) =
            build_track_source(&wav, Arc::clone(&controls), TapSink::disabled(), link)?;
        Ok((source, controls))
    };

    // Sin recorte: empieza en silencio absoluto.
    let (mut plain, _c) = build(false)?;
    assert_eq!(plain.next(), Some(0.0));

    // Con recorte: la primera muestra ya es audible y la posición arranca en ~1 s.
    let (mut trimmed, controls) = build(true)?;
    let pos = controls.position().as_millis();
    assert!((990..=1_010).contains(&pos), "posición inicial {pos} ms");
    let first: Vec<f32> = trimmed.by_ref().take(20).collect();
    assert!(
        first.iter().any(|s| s.abs() > SILENCE_THRESHOLD),
        "{first:?}"
    );
    // El resto dura ~0.5 s (estéreo).
    let rest = trimmed.count() + 20;
    assert!(
        (rest as i64 - 44_100).abs() < 200,
        "muestras restantes inesperadas: {rest}"
    );
    Ok(())
}

#[test]
fn trailing_silence_cut_comes_from_the_waveform() {
    let mut peaks = vec![0.8_f32; 6];
    peaks.extend([0.0_f32; 2]);
    assert_eq!(trailing_silence_cut(&peaks), Some(0.75));
    assert_eq!(trailing_silence_cut(&[0.5, 0.2, 0.9]), None);
    assert_eq!(trailing_silence_cut(&[0.0, 0.0]), None);
    assert_eq!(trailing_silence_cut(&[]), None);
}

#[test]
fn end_frame_stops_the_source_at_the_cut_point() -> TestResult {
    let dsp = DspControls::new();
    let controls = PlaybackControls::new();
    controls.set_end_frame(300);
    let source = source_with(vec![0.5; 1_000 * 2], 2, 1_000, &dsp, Arc::clone(&controls));
    assert_eq!(source.count(), 600);
    assert!(controls.is_finished());
    assert_eq!(controls.position().as_millis(), 300);
    Ok(())
}

// ---------------------------------------------------------------------------
// Velocidad
// ---------------------------------------------------------------------------

#[test]
fn speed_two_halves_the_duration_in_both_modes() -> TestResult {
    let rate = 44_100_u32;
    let frames = rate as usize; // 1 s
    for preserve in [false, true] {
        let dsp = DspControls::new();
        dsp.set_speed(2.0);
        dsp.set_preserve_pitch(preserve);
        let controls = PlaybackControls::new();
        let source = source_with(
            sine(440.0, rate, 2, frames),
            2,
            rate,
            &dsp,
            Arc::clone(&controls),
        );
        let out: Vec<f32> = source.collect();
        let out_frames = out.len() / 2;
        let ratio = out_frames as f64 / frames as f64;
        assert!(
            (ratio - 0.5).abs() < 0.03,
            "preservePitch={preserve}: proporción {ratio}"
        );
        // La posición informa del tiempo de la pista (≈ 1 s), no del de salida.
        let pos = controls.position().as_millis();
        assert!(
            pos >= 950,
            "preservePitch={preserve}: posición final {pos} ms"
        );

        // Tono: con remuestreo se duplica (880 Hz); con WSOLA se conserva (440 Hz).
        let left: Vec<f32> = out.iter().step_by(2).copied().collect();
        let secs = left.len() as f64 / f64::from(rate);
        let freq = zero_crossings(&left) as f64 / 2.0 / secs;
        let expected = if preserve { 440.0 } else { 880.0 };
        assert!(
            (freq - expected).abs() / expected < 0.05,
            "preservePitch={preserve}: frecuencia {freq:.1} Hz"
        );
    }
    Ok(())
}

#[test]
fn half_speed_doubles_the_duration_with_wsola() -> TestResult {
    let rate = 48_000_u32;
    let frames = rate as usize / 2;
    let dsp = DspControls::new();
    dsp.set_speed(0.5);
    let source = source_with(
        sine(1_000.0, rate, 1, frames),
        1,
        rate,
        &dsp,
        PlaybackControls::new(),
    );
    let out: Vec<f32> = source.collect();
    let ratio = out.len() as f64 / frames as f64;
    assert!((ratio - 2.0).abs() < 0.06, "proporción {ratio}");
    let freq = zero_crossings(&out) as f64 / 2.0 / (out.len() as f64 / f64::from(rate));
    assert!((freq - 1_000.0).abs() < 50.0, "frecuencia {freq:.1} Hz");
    // Sin saltos bruscos (la ventana de Hann suma 1 y el solapamiento está alineado).
    let max_step = out
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0_f32, f32::max);
    assert!(max_step < 0.2, "discontinuidad {max_step}");
    Ok(())
}

#[test]
fn default_dsp_config_output_is_bit_identical() -> TestResult {
    let rate = 44_100;
    let input = sine(997.0, rate, 2, 8_192);
    let plain: Vec<u32> = input.iter().map(|s| s.clamp(-1.0, 1.0).to_bits()).collect();
    let dsp = DspControls::new();
    let config = DspConfig::default();
    validate_dsp(&config)?;
    dsp.set_speed(config.speed);
    dsp.set_preserve_pitch(config.preserve_pitch);
    dsp.set_skip_silence(config.skip_silence);
    dsp.set_mono(config.mono);
    let out: Vec<u32> = source_with(input, 2, rate, &dsp, PlaybackControls::new())
        .map(f32::to_bits)
        .collect();
    assert_eq!(out, plain);
    Ok(())
}

#[test]
fn speed_and_crossfade_do_not_allocate_in_the_sample_loop() -> TestResult {
    let rate = 48_000;
    let dsp = DspControls::new();
    dsp.set_speed(1.5);
    let controls = PlaybackControls::new();
    controls.set_crossfade_in_ms(200);
    let source = source_with(
        sine(440.0, rate, 2, rate as usize * 2),
        2,
        rate,
        &dsp,
        Arc::clone(&controls),
    );
    let (producer, _consumer) = HeapRb::<f32>::new(1_024).split();
    let mut chain = SampleTap::new(
        source,
        TapSink::new(producer, Arc::new(AtomicBool::new(true))),
    );

    let before = allocations();
    let mut acc = 0.0_f32;
    let mut n = 0_usize;
    for s in chain.by_ref() {
        acc += s;
        n += 1;
        match n {
            20_000 => dsp.set_preserve_pitch(false),
            40_000 => dsp.set_speed(0.75),
            60_000 => dsp.set_preserve_pitch(true),
            80_000 => dsp.set_speed(1.0),
            100_000 => dsp.set_speed(2.0),
            120_000 => controls.start_crossfade_out(300),
            _ => {}
        }
    }
    let after = allocations();
    assert!(acc.is_finite());
    assert_eq!(after - before, 0, "el bucle de audio asignó memoria");
    Ok(())
}

// ---------------------------------------------------------------------------
// Motor: SetDsp, ruta de audio y transiciones
// ---------------------------------------------------------------------------

fn wait_event<F>(rx: &Receiver<EngineEvent>, timeout: Duration, mut pred: F) -> Option<EngineEvent>
where
    F: FnMut(&EngineEvent) -> bool,
{
    let deadline = Instant::now() + timeout;
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return None;
        }
        match rx.recv_timeout(remaining) {
            Ok(evt) if pred(&evt) => return Some(evt),
            Ok(_) => {}
            Err(_) => return None,
        }
    }
}

fn wait_path<F>(engine: &AudioEngine, timeout: Duration, mut pred: F) -> Option<AudioPathInfo>
where
    F: FnMut(&AudioPathInfo) -> bool,
{
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        let info = engine.audio_path_snapshot();
        if pred(&info) {
            return Some(info);
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    None
}

fn is_playing(e: &EngineEvent) -> bool {
    matches!(
        e,
        EngineEvent::StateChanged {
            status: PlayerStatus::Playing,
            ..
        }
    )
}

#[test]
fn set_dsp_validates_ranges_and_updates_the_audio_path() -> TestResult {
    let dir = TempDir::new("setdsp")?;
    let wav = dir.0.join("tone.wav");
    write_wav(&wav, 22_050, 0, 3_000, 0)?;
    let (engine, channels) = AudioEngine::spawn(|| Ok(HeadlessBackend::new(1.0)))?;

    for bad in [
        DspConfig {
            speed: 2.5,
            ..DspConfig::default()
        },
        DspConfig {
            speed: f32::NAN,
            ..DspConfig::default()
        },
        DspConfig {
            crossfade_ms: 12_001,
            ..DspConfig::default()
        },
    ] {
        let err = engine
            .send(AudioCommand::SetDsp(bad))
            .err()
            .ok_or("debía rechazarse")?;
        assert_eq!(err.code(), ErrorCode::InvalidInput);
    }

    engine.send(AudioCommand::Play(wav))?;
    wait_event(&channels.events, Duration::from_secs(2), is_playing).ok_or("sin Playing")?;
    let info = wait_path(&engine, Duration::from_secs(2), |i| {
        i.source_sample_rate.is_some()
    })
    .ok_or("sin ruta")?;
    assert!(info.bit_perfect, "{info:?}");
    for label in ["Velocidad", "Crossfade", "Mono"] {
        assert!(
            info.stages.iter().any(|s| s.label == label && !s.active),
            "falta la etapa {label}: {info:?}"
        );
    }

    engine.send(AudioCommand::SetDsp(DspConfig {
        crossfade_ms: 4_000,
        crossfade_on_manual_skip: true,
        skip_silence: true,
        speed: 1.25,
        preserve_pitch: false,
        mono: true,
    }))?;
    let info = wait_path(&engine, Duration::from_secs(2), |i| {
        i.stages.iter().any(|s| s.label == "Velocidad" && s.active)
    })
    .ok_or("ruta sin velocidad")?;
    assert!(!info.bit_perfect);
    let active = |label: &str| info.stages.iter().any(|s| s.label == label && s.active);
    assert!(active("Crossfade") && active("Mono"));
    assert!(info
        .stages
        .iter()
        .any(|s| s.label == "Velocidad" && s.detail.starts_with("1.25×")));
    engine.shutdown()?;
    Ok(())
}

#[test]
fn engine_crossfades_into_the_next_track_before_the_end() -> TestResult {
    let dir = TempDir::new("xfade")?;
    let first = dir.0.join("a.wav");
    let second = dir.0.join("b.wav");
    write_wav(&first, 22_050, 0, 2_000, 0)?;
    write_wav(&second, 22_050, 0, 800, 0)?;

    let (engine, channels) = AudioEngine::spawn(|| Ok(HeadlessBackend::new(1.0)))?;
    engine.send(AudioCommand::SetVolume(0.0))?;
    engine.send(AudioCommand::SetDsp(DspConfig {
        crossfade_ms: 1_500,
        ..DspConfig::default()
    }))?;
    engine.send(AudioCommand::Play(first))?;
    engine.send(AudioCommand::SetNext(Some(second)))?;
    wait_event(&channels.events, Duration::from_secs(2), is_playing).ok_or("sin Playing")?;
    let started = Instant::now();

    let mut stopped = false;
    let evt = wait_event(&channels.events, Duration::from_secs(4), |e| {
        if matches!(
            e,
            EngineEvent::StateChanged {
                status: PlayerStatus::Stopped,
                ..
            }
        ) {
            stopped = true;
        }
        matches!(e, EngineEvent::TrackTransitioned { .. })
    })
    .ok_or("sin TrackTransitioned")?;
    let elapsed = started.elapsed();
    assert!(!stopped, "el crossfade no debe pasar por Stopped");
    // Sin crossfade la transición llegaría a los ~2 s; con 1.5 s de fundido, hacia los 0.5 s.
    assert!(
        elapsed < Duration::from_millis(1_500),
        "transición tardía: {elapsed:?}"
    );
    if let EngineEvent::TrackTransitioned { duration_ms } = evt {
        let dur = duration_ms.ok_or("duración")?;
        assert!((dur - 800).abs() <= 20, "duración {dur}");
    }
    wait_event(&channels.events, Duration::from_secs(4), |e| {
        matches!(e, EngineEvent::TrackEnded)
    })
    .ok_or("sin TrackEnded")?;
    engine.shutdown()?;
    Ok(())
}

#[test]
fn engine_cuts_trailing_silence_from_the_waveform() -> TestResult {
    let dir = TempDir::new("tail")?;
    let wav = dir.0.join("tail.wav");
    // 0.6 s de tono + 1.2 s de silencio final.
    write_wav(&wav, 22_050, 0, 600, 1_200)?;

    let (engine, channels) = AudioEngine::spawn(|| Ok(HeadlessBackend::new(1.0)))?;
    engine.send(AudioCommand::SetVolume(0.0))?;
    engine.send(AudioCommand::SetDsp(DspConfig {
        skip_silence: true,
        ..DspConfig::default()
    }))?;
    let mut peaks = vec![1.0_f32; 4];
    peaks.extend([0.0_f32; 8]);
    engine.send(AudioCommand::SetWaveform {
        path: wav.clone(),
        peaks,
    })?;
    engine.send(AudioCommand::Play(wav))?;
    wait_event(&channels.events, Duration::from_secs(2), is_playing).ok_or("sin Playing")?;
    let started = Instant::now();

    let mut last_pos = 0;
    wait_event(&channels.events, Duration::from_secs(4), |e| {
        if let EngineEvent::Position(p) = e {
            last_pos = p.position_ms;
        }
        matches!(e, EngineEvent::TrackEnded)
    })
    .ok_or("sin TrackEnded")?;
    let elapsed = started.elapsed();
    assert!(
        (550..=700).contains(&last_pos),
        "posición final {last_pos} ms (corte esperado en 600 ms)"
    );
    assert!(
        elapsed < Duration::from_millis(1_400),
        "terminó tarde: {elapsed:?}"
    );
    engine.shutdown()?;
    Ok(())
}
