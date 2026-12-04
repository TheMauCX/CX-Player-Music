//! Tests del DSP: respuesta en frecuencia, estabilidad, AutoEQ, mono, bypass, asignaciones,
//! ruta de audio y detección de dispositivos.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::f32::consts::PI;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use ringbuf::traits::{Producer, Split};
use ringbuf::HeapRb;
use rodio::buffer::SamplesBuffer;

use crate::audio::{
    AudioCommand, AudioEngine, ControlledSource, DeviceSnapshot, EngineEvent, HeadlessBackend,
    PlaybackControls, SampleTap, TapSink,
};
use crate::error::{AppError, ErrorCode};
use crate::state::{AudioPathInfo, EqBand, EqBandKind, EqState, PlayerStatus};

use super::*;

type TestResult = Result<(), Box<dyn std::error::Error>>;

// ---------------------------------------------------------------------------
// Contador de asignaciones por hilo (solo en el binario de tests)
// ---------------------------------------------------------------------------

struct CountingAlloc;

thread_local! {
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

fn bump_allocations() {
    let _ = ALLOCATIONS.try_with(|c| c.set(c.get() + 1));
}

pub(super) fn allocations() -> usize {
    ALLOCATIONS.try_with(Cell::get).unwrap_or(0)
}

// SAFETY: delega íntegramente en `System`; solo añade un contador `Cell` por hilo.
unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        bump_allocations();
        // SAFETY: mismo contrato que `GlobalAlloc::alloc`.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        bump_allocations();
        // SAFETY: mismo contrato que `GlobalAlloc::alloc_zeroed`.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        bump_allocations();
        // SAFETY: mismo contrato que `GlobalAlloc::realloc`.
        unsafe { System.realloc(ptr, layout, new_size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: mismo contrato que `GlobalAlloc::dealloc`.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static GLOBAL: CountingAlloc = CountingAlloc;

// ---------------------------------------------------------------------------
// Utilidades
// ---------------------------------------------------------------------------

fn band(kind: EqBandKind, freq_hz: f32, gain_db: f32, q: f32) -> EqBand {
    EqBand {
        kind,
        freq_hz,
        gain_db,
        q,
    }
}

fn eq_state(preamp_db: f32, bands: Vec<EqBand>) -> EqState {
    EqState {
        enabled: true,
        preset_id: None,
        preamp_db,
        bands,
    }
}

fn sine(freq: f32, sample_rate: u32, channels: u16, frames: usize, amp: f32) -> Vec<f32> {
    let mut out = Vec::with_capacity(frames * usize::from(channels));
    for n in 0..frames {
        let v = amp * (2.0 * PI * freq * n as f32 / sample_rate as f32).sin();
        for _ in 0..channels {
            out.push(v);
        }
    }
    out
}

fn rms(samples: &[f32]) -> f64 {
    let sum: f64 = samples.iter().map(|s| f64::from(*s) * f64::from(*s)).sum();
    (sum / samples.len().max(1) as f64).sqrt()
}

/// Fuente con DSP enlazado; devuelve también el productor de coeficientes y los conmutadores.
fn dsp_source(
    samples: Vec<f32>,
    channels: u16,
    sample_rate: u32,
    initial: EqCoefficients,
    eq_enabled: bool,
    mono: bool,
) -> (
    ControlledSource<SamplesBuffer<f32>>,
    ringbuf::HeapProd<EqCoefficients>,
    Arc<DspControls>,
) {
    let controls = DspControls::new();
    controls.set_eq_enabled(eq_enabled);
    controls.set_mono(mono);
    let (tx, rx) = eq_queue();
    let link = DspLink::new(rx, initial, Arc::clone(&controls));
    let buffer = SamplesBuffer::new(channels, sample_rate, samples);
    let source = ControlledSource::with_dsp(buffer, PlaybackControls::new(), link);
    (source, tx, controls)
}

// ---------------------------------------------------------------------------
// Respuesta en frecuencia y estabilidad
// ---------------------------------------------------------------------------

#[test]
fn peaking_gain_at_center_frequency() {
    for &sr in &[44_100_u32, 48_000, 96_000] {
        for &(f0, gain, q) in &[
            (60.0_f32, 6.0_f32, 1.0_f32),
            (1_000.0, -12.0, 0.7),
            (4_000.0, 24.0, 4.0),
            (12_000.0, -24.0, 10.0),
            (20.0, 9.0, 0.1),
        ] {
            let c = BiquadCoeffs::design(EqBandKind::Peaking, f0, gain, q, sr);
            let got = c.magnitude_db(f64::from(f0), sr);
            assert!(
                (got - f64::from(gain)).abs() <= 0.5,
                "peaking sr={sr} f0={f0} gain={gain} q={q}: {got:.3} dB"
            );
        }
    }
}

#[test]
fn shelves_have_half_gain_at_corner_and_full_gain_at_extremes() {
    let sr = 48_000;
    for &gain in &[12.0_f32, -9.0, 24.0] {
        let low = BiquadCoeffs::design(EqBandKind::LowShelf, 1_000.0, gain, 0.707, sr);
        let high = BiquadCoeffs::design(EqBandKind::HighShelf, 1_000.0, gain, 0.707, sr);
        let half = f64::from(gain) / 2.0;
        assert!((low.magnitude_db(1_000.0, sr) - half).abs() <= 0.5);
        assert!((high.magnitude_db(1_000.0, sr) - half).abs() <= 0.5);
        assert!((low.magnitude_db(20.0, sr) - f64::from(gain)).abs() <= 0.5);
        assert!(low.magnitude_db(20_000.0, sr).abs() <= 0.5);
        assert!((high.magnitude_db(20_000.0, sr) - f64::from(gain)).abs() <= 0.5);
        assert!(high.magnitude_db(20.0, sr).abs() <= 0.5);
    }
}

#[test]
fn pass_filters_follow_cookbook_response() {
    let sr = 44_100;
    for &q in &[0.707_f32, 2.0] {
        let lp = BiquadCoeffs::design(EqBandKind::LowPass, 2_000.0, 0.0, q, sr);
        let hp = BiquadCoeffs::design(EqBandKind::HighPass, 2_000.0, 0.0, q, sr);
        // En f0, |H| = Q.
        let expected = 20.0 * f64::from(q).log10();
        assert!((lp.magnitude_db(2_000.0, sr) - expected).abs() <= 0.5);
        assert!((hp.magnitude_db(2_000.0, sr) - expected).abs() <= 0.5);
        assert!(lp.magnitude_db(50.0, sr).abs() <= 0.5);
        assert!(hp.magnitude_db(15_000.0, sr).abs() <= 0.5);
        assert!(lp.magnitude_db(15_000.0, sr) < -30.0);
        assert!(hp.magnitude_db(50.0, sr) < -30.0);
    }
    // La ganancia se ignora en paso bajo/alto.
    let a = compute_eq(
        &eq_state(0.0, vec![band(EqBandKind::LowPass, 5_000.0, 0.0, 0.7)]),
        sr,
    );
    let b = compute_eq(
        &eq_state(0.0, vec![band(EqBandKind::LowPass, 5_000.0, 99.0, 0.7)]),
        sr,
    );
    assert!(matches!((a, b), (Ok(a), Ok(b)) if a.bands == b.bands));
}

#[test]
fn filters_are_stable_with_extreme_q() {
    let kinds = [
        EqBandKind::Peaking,
        EqBandKind::LowShelf,
        EqBandKind::HighShelf,
        EqBandKind::LowPass,
        EqBandKind::HighPass,
    ];
    for &sr in &[22_050_u32, 44_100, 48_000, 192_000] {
        for kind in kinds {
            for &q in &[0.1_f32, 10.0] {
                for &f0 in &[20.0_f32, 1_000.0, 20_000.0] {
                    for &gain in &[-24.0_f32, 24.0] {
                        let c = BiquadCoeffs::design(kind, f0, gain, q, sr);
                        assert!(c.is_stable(), "{kind:?} sr={sr} f0={f0} q={q} g={gain}");
                        // Respuesta al impulso: finita y decreciente.
                        let mut st = BiquadState::default();
                        let mut last = 0.0_f64;
                        for n in 0..(sr as usize * 2) {
                            let x = if n == 0 { 1.0 } else { 0.0 };
                            last = st.process(&c, x);
                            assert!(last.is_finite());
                        }
                        assert!(last.abs() < 1e-2, "{kind:?} no decae: {last}");
                    }
                }
            }
        }
    }
}

#[test]
fn processor_applies_peaking_gain_to_a_sine() -> TestResult {
    let sr = 48_000;
    let coeffs = compute_eq(
        &eq_state(0.0, vec![band(EqBandKind::Peaking, 1_000.0, 6.0, 1.0)]),
        sr,
    )?;
    let input = sine(1_000.0, sr, 2, sr as usize, 0.25);
    let (source, _tx, _controls) = dsp_source(input.clone(), 2, sr, coeffs, true, false);
    let out: Vec<f32> = source.collect();
    let skip = 4_800 * 2; // transitorio inicial
    let gain_db = 20.0 * (rms(&out[skip..]) / rms(&input[skip..])).log10();
    assert!(
        (gain_db - 6.0).abs() <= 0.5,
        "ganancia medida {gain_db:.3} dB"
    );
    Ok(())
}

// ---------------------------------------------------------------------------
// compute_eq y validación
// ---------------------------------------------------------------------------

fn is_invalid_input<T: std::fmt::Debug>(result: Result<T, AppError>) -> bool {
    matches!(result, Err(e) if e.code() == ErrorCode::InvalidInput)
}

#[test]
fn compute_eq_validates_ranges() {
    let ok = band(EqBandKind::Peaking, 1_000.0, 3.0, 1.0);
    assert!(compute_eq(&eq_state(-6.0, vec![ok; 10]), 44_100).is_ok());
    assert!(is_invalid_input(compute_eq(
        &eq_state(0.0, vec![ok; 11]),
        44_100
    )));
    for bad in [
        band(EqBandKind::Peaking, 10.0, 0.0, 1.0),
        band(EqBandKind::Peaking, 20_001.0, 0.0, 1.0),
        band(EqBandKind::Peaking, 1_000.0, 24.5, 1.0),
        band(EqBandKind::Peaking, 1_000.0, 0.0, 0.05),
        band(EqBandKind::HighShelf, 1_000.0, 0.0, 11.0),
        band(EqBandKind::Peaking, f32::NAN, 0.0, 1.0),
    ] {
        assert!(
            is_invalid_input(compute_eq(&eq_state(0.0, vec![bad]), 44_100)),
            "{bad:?}"
        );
    }
    assert!(is_invalid_input(compute_eq(
        &eq_state(12.5, vec![]),
        44_100
    )));
    assert!(is_invalid_input(compute_eq(
        &eq_state(-24.5, vec![]),
        44_100
    )));
    assert!(is_invalid_input(compute_eq(&eq_state(0.0, vec![ok]), 0)));
}

#[test]
fn coefficients_are_recomputed_for_a_new_sample_rate() -> TestResult {
    let state = eq_state(
        -3.0,
        vec![
            band(EqBandKind::LowShelf, 100.0, 4.0, 0.7),
            band(EqBandKind::Peaking, 3_000.0, -2.0, 2.0),
        ],
    );
    let at_44 = compute_eq(&state, 44_100)?;
    let at_96 = compute_eq(&state, 96_000)?;
    assert_ne!(at_44.bands, at_96.bands);
    assert_eq!(at_44.with_sample_rate(96_000), at_96);
    assert_eq!(at_44.with_sample_rate(44_100), at_44);
    assert_eq!(at_44.band_specs(), state.bands.as_slice());

    // La fuente recalcula el juego inicial para su propia frecuencia.
    let (source, _tx, _c) = dsp_source(vec![0.0; 64], 2, 96_000, at_44, true, false);
    assert_eq!(source.dsp().coefficients(), &at_96);
    Ok(())
}

// ---------------------------------------------------------------------------
// AutoEQ
// ---------------------------------------------------------------------------

/// Perfil con el formato real que publica AutoEq (`ParametricEQ.txt`).
const AUTOEQ_SAMPLE: &str = "Preamp: -6.4 dB
Filter 1: ON LSC Fc 105 Hz Gain 6.5 dB Q 0.70
Filter 2: ON PK Fc 2046 Hz Gain -1.8 dB Q 2.11
Filter 3: ON PK Fc 3409 Hz Gain 3.1 dB Q 3.79
Filter 4: ON PK Fc 5470 Hz Gain -4.6 dB Q 3.23
Filter 5: ON PK Fc 7740 Hz Gain 2.9 dB Q 4.17
Filter 6: ON HSC Fc 10000 Hz Gain -2.4 dB Q 0.70
Filter 7: ON PK Fc 35 Hz Gain 1.2 dB Q 0.98
Filter 8: ON PK Fc 152 Hz Gain -1.4 dB Q 0.67
Filter 9: ON PK Fc 1218 Hz Gain 1.1 dB Q 1.40
Filter 10: ON PK Fc 13047 Hz Gain -1.0 dB Q 1.56
Filter 11: OFF PK Fc 16000 Hz Gain 0.0 dB Q 1.00
";

#[test]
fn autoeq_parses_real_profile() -> TestResult {
    let (preamp, bands) = parse_autoeq(AUTOEQ_SAMPLE)?;
    assert!((preamp + 6.4).abs() < 1e-6);
    assert_eq!(bands.len(), 10, "el filtro OFF se ignora");
    assert_eq!(bands[0], band(EqBandKind::LowShelf, 105.0, 6.5, 0.70));
    assert_eq!(bands[1], band(EqBandKind::Peaking, 2_046.0, -1.8, 2.11));
    assert_eq!(bands[5].kind, EqBandKind::HighShelf);
    // Lo importado se puede aplicar directamente.
    assert!(compute_eq(&eq_state(preamp, bands), 48_000).is_ok());

    // CRLF, BOM y paso bajo/alto sin ganancia.
    let crlf = "\u{feff}Preamp: -1 dB\r\nFilter 1: ON LP Fc 18000 Hz Q 0.71\r\nFilter 2: ON HPQ Fc 25 Hz Q 0.5\r\n";
    let (preamp, bands) = parse_autoeq(crlf)?;
    assert!((preamp + 1.0).abs() < 1e-6);
    assert_eq!(bands[0].kind, EqBandKind::LowPass);
    assert_eq!(bands[1].kind, EqBandKind::HighPass);
    Ok(())
}

#[test]
fn autoeq_rejects_invalid_profiles() {
    let eleven = AUTOEQ_SAMPLE.replace("Filter 11: OFF", "Filter 11: ON");
    assert!(is_invalid_input(parse_autoeq(&eleven)));
    assert!(is_invalid_input(parse_autoeq("hola mundo")));
    assert!(is_invalid_input(parse_autoeq(
        "Preamp: -3 dB\nFilter 1: ON XX Fc 100 Hz Gain 1 dB Q 1"
    )));
    assert!(is_invalid_input(parse_autoeq(
        "Preamp: -3 dB\nFilter 1: ON PK Fc abc Hz Gain 1 dB Q 1"
    )));
    assert!(is_invalid_input(parse_autoeq(
        "Preamp: -3 dB\nFilter 1: ON PK Fc 100 Hz Gain 40 dB Q 1"
    )));
}

// ---------------------------------------------------------------------------
// Mono, bypass bit a bit y cambios de coeficientes
// ---------------------------------------------------------------------------

#[test]
fn mono_mixes_left_and_right_into_both_channels() -> TestResult {
    let frames = 256;
    let mut input = Vec::with_capacity(frames * 2);
    for _ in 0..frames {
        input.extend_from_slice(&[0.8_f32, 0.2_f32]);
    }
    let (source, _tx, controls) = dsp_source(
        input.clone(),
        2,
        44_100,
        EqCoefficients::default(),
        false,
        true,
    );
    let out: Vec<f32> = source.collect();
    assert_eq!(out.len(), input.len());
    for pair in out.chunks(2) {
        assert!((pair[0] - 0.5).abs() < 1e-6 && (pair[1] - 0.5).abs() < 1e-6);
    }

    // Al desactivar en caliente, la rampa vuelve a estéreo sin saltos y termina idéntica.
    let (mut source, _tx, controls2) = dsp_source(
        input.clone(),
        2,
        44_100,
        EqCoefficients::default(),
        false,
        true,
    );
    controls2.set_mono(false);
    let out: Vec<f32> = source.by_ref().collect();
    let mut prev = out[0];
    for l in out.iter().step_by(2) {
        assert!((l - prev).abs() < 0.02, "salto en la rampa mono");
        prev = *l;
    }
    let tail = &out[out.len() - 2..];
    assert_eq!(tail, &[0.8_f32, 0.2_f32]);
    drop(controls);
    Ok(())
}

#[test]
fn disabled_eq_is_bit_identical_to_plain_source() -> TestResult {
    let sr = 44_100;
    let mut input = sine(440.0, sr, 2, 4_096, 0.9);
    // Ruido determinista para cubrir todo el rango.
    let mut seed = 0x1234_5678_u32;
    for s in input.iter_mut().skip(1).step_by(3) {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        *s = (seed >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0;
    }
    let plain: Vec<f32> = ControlledSource::new(
        SamplesBuffer::new(2, sr, input.clone()),
        PlaybackControls::new(),
    )
    .collect();
    let expected: Vec<f32> = input.iter().map(|s| s.clamp(-1.0, 1.0)).collect();
    assert_eq!(
        plain.iter().map(|s| s.to_bits()).collect::<Vec<_>>(),
        expected.iter().map(|s| s.to_bits()).collect::<Vec<_>>()
    );

    let coeffs = compute_eq(
        &eq_state(-3.0, vec![band(EqBandKind::Peaking, 1_000.0, 9.0, 1.0); 10]),
        sr,
    )?;
    let (mut source, mut tx, _c) = dsp_source(input.clone(), 2, sr, coeffs, false, false);
    let mut out = Vec::with_capacity(input.len());
    for (i, s) in source.by_ref().enumerate() {
        if i == 1_000 {
            let _ = tx.try_push(coeffs);
        }
        out.push(s);
    }
    assert_eq!(
        out.iter().map(|s| s.to_bits()).collect::<Vec<_>>(),
        plain.iter().map(|s| s.to_bits()).collect::<Vec<_>>()
    );
    Ok(())
}

#[test]
fn coefficient_updates_cross_fade_and_take_effect() -> TestResult {
    let sr = 48_000;
    let flat = compute_eq(&eq_state(0.0, vec![]), sr)?;
    let boosted = compute_eq(
        &eq_state(0.0, vec![band(EqBandKind::Peaking, 1_000.0, 12.0, 1.0)]),
        sr,
    )?;
    let input = sine(1_000.0, sr, 2, 4_800, 0.1);
    let (mut source, mut tx, _c) = dsp_source(input, 2, sr, flat, true, false);
    let mut out = Vec::new();
    for _ in 0..2_000 {
        out.push(source.next().ok_or("muestra")?);
    }
    tx.try_push(boosted).map_err(|_| "cola llena")?;
    out.extend(source.by_ref());
    assert_eq!(source.dsp().coefficients(), &boosted);
    // Sin saltos bruscos entre muestras consecutivas del mismo canal durante el fundido.
    let left: Vec<f32> = out.iter().step_by(2).copied().collect();
    for w in left[900..1_300].windows(2) {
        assert!((w[1] - w[0]).abs() < 0.1, "discontinuidad {w:?}");
    }
    Ok(())
}

#[test]
fn audio_path_has_no_allocations_in_the_sample_loop() -> TestResult {
    let sr = 48_000;
    let bands: Vec<EqBand> = (0..10)
        .map(|i| band(EqBandKind::Peaking, 100.0 * (i + 1) as f32, 3.0, 1.0))
        .collect();
    let a = compute_eq(&eq_state(-4.0, bands.clone()), sr)?;
    let b = compute_eq(&eq_state(-2.0, bands), 44_100)?.with_sample_rate(sr);
    let input = sine(997.0, sr, 2, sr as usize, 0.5);
    let (source, mut tx, controls) = dsp_source(input, 2, sr, a, true, true);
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
            10_000 => {
                let _ = tx.try_push(b);
            }
            20_000 => controls.set_eq_enabled(false),
            30_000 => controls.set_mono(false),
            40_000 => controls.set_eq_enabled(true),
            _ => {}
        }
    }
    let after = allocations();
    assert!(acc.is_finite());
    assert_eq!(after - before, 0, "el bucle de audio asignó memoria");
    Ok(())
}

// ---------------------------------------------------------------------------
// Motor: ruta de audio y dispositivos (backend headless)
// ---------------------------------------------------------------------------

struct TempDir(PathBuf);

impl TempDir {
    fn new(prefix: &str) -> Result<Self, Box<dyn std::error::Error>> {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path =
            std::env::temp_dir().join(format!("cx_wp42_{prefix}_{}_{nanos}", std::process::id()));
        std::fs::create_dir_all(&path)?;
        Ok(Self(path))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn write_wav(path: &Path, sample_rate: u32, channels: u16, ms: u64) -> TestResult {
    let spec = hound::WavSpec {
        channels,
        sample_rate,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(path, spec)?;
    for frame in 0..(u64::from(sample_rate) * ms / 1000) {
        let v = (2.0 * PI * 440.0 * frame as f32 / sample_rate as f32).sin();
        for _ in 0..channels {
            writer.write_sample((v * 8_000.0) as i16)?;
        }
    }
    writer.finalize()?;
    Ok(())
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

fn stage_active(info: &AudioPathInfo, label: &str) -> Option<bool> {
    info.stages
        .iter()
        .find(|s| s.label == label)
        .map(|s| s.active)
}

#[test]
fn engine_audio_path_reflects_processing() -> TestResult {
    let dir = TempDir::new("path")?;
    let wav = dir.0.join("tone.wav");
    write_wav(&wav, 22_050, 2, 3_000)?;

    let (engine, channels) = AudioEngine::spawn(|| Ok(HeadlessBackend::new(1.0)))?;
    engine.send(AudioCommand::Play(wav))?;
    wait_event(&channels.events, Duration::from_secs(2), |e| {
        matches!(
            e,
            EngineEvent::StateChanged {
                status: PlayerStatus::Playing,
                ..
            }
        )
    })
    .ok_or("sin Playing")?;

    // Sin procesado y sin remuestreo (headless): bit-perfect.
    let info = wait_path(&engine, Duration::from_secs(2), |i| {
        i.source_sample_rate == Some(22_050)
    })
    .ok_or("sin ruta de audio")?;
    assert!(info.bit_perfect, "{info:?}");
    assert_eq!(info.source_codec.as_deref(), Some("PCM"));
    assert_eq!(info.source_channels, Some(2));
    assert_eq!(info.output_sample_rate, Some(22_050));
    assert_eq!(stage_active(&info, "Ecualizador"), Some(false));

    // EQ calculado a 48 kHz: el motor lo recalcula para la pista (22.05 kHz).
    let coeffs = compute_eq(
        &eq_state(-3.0, vec![band(EqBandKind::Peaking, 1_000.0, 3.0, 1.0); 4]),
        48_000,
    )?;
    engine.send(AudioCommand::SetEq(coeffs))?;
    engine.send(AudioCommand::SetEqEnabled(true))?;
    engine.send(AudioCommand::SetMono(true))?;
    engine.send(AudioCommand::SetVolume(0.5))?;
    let info = wait_path(&engine, Duration::from_secs(2), |i| {
        stage_active(i, "Volumen") == Some(true)
    })
    .ok_or("ruta sin volumen")?;
    assert!(!info.bit_perfect);
    assert_eq!(stage_active(&info, "Ecualizador"), Some(true));
    assert_eq!(stage_active(&info, "Mono"), Some(true));
    assert!(info
        .stages
        .iter()
        .any(|s| s.label == "Ecualizador" && s.detail.starts_with("4 bandas")));

    engine.send(AudioCommand::Stop)?;
    let info = wait_path(&engine, Duration::from_secs(2), |i| {
        i.source_codec.is_none()
    })
    .ok_or("ruta tras Stop")?;
    assert!(!info.bit_perfect && info.stages.is_empty());
    engine.shutdown()?;
    Ok(())
}

#[test]
fn engine_detects_default_device_change_and_device_loss_headless() -> TestResult {
    let snapshot = Arc::new(Mutex::new(DeviceSnapshot {
        available: vec!["Altavoces".into(), "Auriculares".into()],
        default: Some("Altavoces".into()),
    }));
    let probe_state = Arc::clone(&snapshot);
    let probe: crate::audio::DeviceProbe = Arc::new(move || match probe_state.lock() {
        Ok(s) => Some(s.clone()),
        Err(_) => None,
    });
    let (engine, channels) =
        AudioEngine::spawn(move || Ok(HeadlessBackend::new(1.0).with_device_probe(probe)))?;

    // Primer sondeo: solo registra el predeterminado.
    std::thread::sleep(Duration::from_millis(300));
    if let Ok(mut s) = snapshot.lock() {
        s.default = Some("Auriculares".into());
    }
    let evt = wait_event(&channels.events, Duration::from_secs(3), |e| {
        matches!(e, EngineEvent::DeviceChanged { .. })
    })
    .ok_or("sin DeviceChanged")?;
    assert_eq!(
        evt,
        EngineEvent::DeviceChanged {
            device: Some("Auriculares".into())
        }
    );

    // Dispositivo explícito que desaparece -> DeviceLost (una sola vez), sin seguir al predeterminado.
    engine.send(AudioCommand::SetDevice(Some("Auriculares".into())))?;
    std::thread::sleep(Duration::from_millis(50));
    if let Ok(mut s) = snapshot.lock() {
        s.available = vec!["Altavoces".into()];
        s.default = Some("Altavoces".into());
    }
    let evt = wait_event(&channels.events, Duration::from_secs(3), |e| {
        matches!(
            e,
            EngineEvent::DeviceLost { .. } | EngineEvent::DeviceChanged { .. }
        )
    })
    .ok_or("sin DeviceLost")?;
    assert_eq!(
        evt,
        EngineEvent::DeviceLost {
            device: Some("Auriculares".into())
        }
    );
    assert!(
        wait_event(&channels.events, Duration::from_millis(1_300), |e| {
            matches!(
                e,
                EngineEvent::DeviceLost { .. } | EngineEvent::DeviceChanged { .. }
            )
        })
        .is_none()
    );

    engine.shutdown()?;
    Ok(())
}
