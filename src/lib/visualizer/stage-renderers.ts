import type { VisualizerThemeColors } from '../components/VisualizerCanvas.svelte';
import { VIZ_BAND_COUNT } from '../components/VisualizerCanvas.svelte';

export type StageVizMode =
  'wired' | 'retro-tv' | 'trip' | 'dimension-glitch' | 'halo' | 'waves' | 'bars';

export const STAGE_MODES: readonly { id: StageVizMode; label: string }[] = [
  { id: 'wired', label: 'Wired' },
  { id: 'retro-tv', label: 'Retro TV' },
  { id: 'trip', label: 'Trip' },
  { id: 'dimension-glitch', label: 'Dimension Glitch' },
  { id: 'halo', label: 'Halo' },
  { id: 'waves', label: 'Ondas' },
  { id: 'bars', label: 'Barras' },
];

export interface StagePalette {
  voidBg: string;
  wiredLine: string;
  wiredGlow: string;
  crtScanline: string;
  crtSignal: string;
  crtRed: string;
  crtCyan: string;
  tripCore: string;
  tripWarm: string;
  tripCool: string;
  tripViolet: string;
  glitchInk: string;
  glitchHead: string;
}

export function readStagePalette(doc?: Document): StagePalette {
  const targetDoc = doc ?? (typeof document !== 'undefined' ? document : undefined);
  if (!targetDoc || typeof getComputedStyle === 'undefined') {
    return {
      voidBg: 'black',
      wiredLine: 'plum',
      wiredGlow: 'purple',
      crtScanline: 'gray',
      crtSignal: 'white',
      crtRed: 'coral',
      crtCyan: 'cyan',
      tripCore: 'white',
      tripWarm: 'coral',
      tripCool: 'deepskyblue',
      tripViolet: 'violet',
      glitchInk: 'lightgray',
      glitchHead: 'white',
    };
  }
  const styles = getComputedStyle(targetDoc.documentElement);
  const read = (token: string, fallback: string) =>
    styles.getPropertyValue(token).trim() || fallback;
  return {
    voidBg: read('--viz-void', 'black'),
    wiredLine: read('--viz-wired-line', 'plum'),
    wiredGlow: read('--viz-wired-glow', 'purple'),
    crtScanline: read('--viz-crt-scanline', 'gray'),
    crtSignal: read('--viz-crt-signal', 'white'),
    crtRed: read('--viz-crt-red', 'coral'),
    crtCyan: read('--viz-crt-cyan', 'cyan'),
    tripCore: read('--viz-trip-core', 'white'),
    tripWarm: read('--viz-trip-warm', 'coral'),
    tripCool: read('--viz-trip-cool', 'deepskyblue'),
    tripViolet: read('--viz-trip-violet', 'violet'),
    glitchInk: read('--viz-glitch-ink', 'lightgray'),
    glitchHead: read('--viz-glitch-head', 'white'),
  };
}

export interface GlitchColumn {
  y: number;
  speed: number;
  length: number;
  seed: number;
}

export interface StageVizState {
  phase: number;
  idlePhase: number;
  /** Factor suavizado de actividad (0 = detenido, 1 = reproduciendo) para frenar sin saltos al pausar. */
  activityFade: number;
  kickAvg: number;
  kickImpulse: number;
  kickBounce: number;
  kickVelocity: number;
  /** Actividad rítmica suavizada derivada del flujo espectral (0 = silencio/piano lento, 1 = beat rápido). */
  tempoActivity: number;
  /** Energía RMS suavizada (0..1). */
  rmsEnergy: number;
  prevBands: Float32Array;
  /** Picos flotantes para Barras clásicas (caída suave por gravedad). */
  barPeaks: Float32Array;
  /** Ángulos y velocidades angulares 3D de Wired (desaceleran suavemente al pausar). */
  wiredRotY: number;
  wiredRotX: number;
  wiredRotZ: number;
  wiredVelY: number;
  wiredVelX: number;
  wiredVelZ: number;
  wiredSpinDir: number;
  wiredFlipCooldown: number;
  /** Velocidad suavizada de caída para Dimension Glitch (frena suavemente al pausar). */
  glitchFallVel: number;
  glitchTimer: number;
  glitchSlices: { y: number; h: number; dx: number }[];
  glitchCols: GlitchColumn[];
  lastGlitchColCount: number;
  /** Bandas de desgarro CRT para Trip (se disipan suavemente al pausar). */
  tripSlices: { y: number; h: number; dx: number; alpha: number }[];
  tripGlitchCooldown: number;
}

export function createStageVizState(): StageVizState {
  return {
    phase: 0,
    idlePhase: 0,
    activityFade: 0,
    kickAvg: 0.08,
    kickImpulse: 0,
    kickBounce: 0,
    kickVelocity: 0,
    tempoActivity: 0,
    rmsEnergy: 0,
    prevBands: new Float32Array(VIZ_BAND_COUNT),
    barPeaks: new Float32Array(64),
    wiredRotY: 0,
    wiredRotX: 0.34,
    wiredRotZ: 0,
    wiredVelY: 0,
    wiredVelX: 0,
    wiredVelZ: 0,
    wiredSpinDir: 1,
    wiredFlipCooldown: 0,
    glitchFallVel: 0,
    glitchTimer: 0,
    glitchSlices: [],
    glitchCols: [],
    lastGlitchColCount: 0,
    tripSlices: [],
    tripGlitchCooldown: 0,
  };
}

/**
 * Física musical unificada con inercia de frenado:
 * - Detecta ataques de sub-grave (kick) y flujo espectral (tempoActivity).
 * - Al pausar (`active = false`), `activityFade`, energía y rebote desaceleran suavemente a 0
 *   sin ningún salto ni reinicio brusco.
 */
export function updateKickPhysics(
  state: StageVizState,
  bands: Float32Array,
  active: boolean,
): number {
  let subBass = 0;
  for (let i = 0; i < 6; i += 1) {
    subBass += bands[i] ?? 0;
  }
  subBass /= 6;

  let flux = 0;
  let energySq = 0;
  for (let i = 0; i < VIZ_BAND_COUNT; i += 1) {
    const v = bands[i] ?? 0;
    const diff = v - state.prevBands[i];
    if (diff > 0) flux += diff;
    energySq += v * v;
    state.prevBands[i] = v;
  }
  const instantRms = Math.sqrt(energySq / VIZ_BAND_COUNT);
  const instantFlux = Math.min(1, flux * 0.45);

  if (!active) {
    state.activityFade *= 0.91;
    if (state.activityFade < 0.002) state.activityFade = 0;
    state.kickAvg += (0.04 - state.kickAvg) * 0.06;
    state.kickImpulse *= 0.86;
    state.rmsEnergy *= 0.88;
    state.tempoActivity *= 0.88;
  } else {
    state.activityFade += (1 - state.activityFade) * 0.14;
    state.rmsEnergy += (instantRms - state.rmsEnergy) * 0.18;
    state.tempoActivity +=
      (instantFlux - state.tempoActivity) * (instantFlux > state.tempoActivity ? 0.28 : 0.08);

    const delta = subBass - state.kickAvg;
    state.kickAvg += (subBass - state.kickAvg) * 0.1;
    if (delta > 0.048 && subBass > 0.12) {
      const hit = Math.min(1, delta * 3.4);
      state.kickImpulse = Math.max(state.kickImpulse, hit);
      state.kickVelocity += hit * 0.22;
    } else {
      state.kickImpulse *= 0.85;
    }
  }

  // Resorte reactivo y suave que se apaga limpiamente al pausar
  const springForce = -state.kickBounce * 0.16;
  state.kickVelocity = (state.kickVelocity + springForce) * (active ? 0.76 : 0.82);
  state.kickBounce = Math.max(0, Math.min(1, state.kickBounce + state.kickVelocity));
  return state.kickBounce;
}

export interface StageFrameParams {
  ctx: CanvasRenderingContext2D;
  w: number;
  h: number;
  dpr: number;
  bands: Float32Array;
  bass: number;
  mid: number;
  high: number;
  energy: number;
  active: boolean;
  reducedMotion: boolean;
  colors: VisualizerThemeColors;
  palette: StagePalette;
  state: StageVizState;
}

// ---------------------------------------------------------------------------
// 1. WIRED — Esfera geodésica 3D con inercia suave al pausar
// ---------------------------------------------------------------------------
export function drawWired(p: StageFrameParams): void {
  const { ctx, w, h, dpr, bands, bass, mid, high, active, reducedMotion, state, palette, colors } =
    p;
  ctx.fillStyle = palette.voidBg;
  ctx.fillRect(0, 0, w, h);

  const fade = state.activityFade;
  const cx = w * 0.5;
  const cy = h * 0.5;
  const beatScale = 1 + (bass * 0.15 + state.kickBounce * 0.1) * fade;
  const baseRadius = Math.min(w, h) * 0.3 * beatScale;

  if (!reducedMotion) {
    if (state.wiredFlipCooldown > 0) state.wiredFlipCooldown -= 1;
    if (active && state.kickImpulse > 0.55 && state.wiredFlipCooldown === 0) {
      state.wiredSpinDir = -state.wiredSpinDir;
      state.wiredFlipCooldown = 48;
    }
    const targetVelY = active
      ? (0.002 +
          state.rmsEnergy * 0.022 +
          state.tempoActivity * 0.028 +
          state.kickImpulse * 0.024) *
        state.wiredSpinDir
      : 0;
    const targetVelX = active
      ? (0.0012 + mid * 0.018 + state.tempoActivity * 0.016) * Math.cos(state.phase * 0.45)
      : 0;
    const targetVelZ = active ? (high * 0.016 - bass * 0.01) * state.wiredSpinDir : 0;

    // Frenado suave por inercia cuando se pausa (cero salto ni reinicio)
    const lerp = active ? 0.16 : 0.08;
    state.wiredVelY += (targetVelY - state.wiredVelY) * lerp;
    state.wiredVelX += (targetVelX - state.wiredVelX) * lerp;
    state.wiredVelZ += (targetVelZ - state.wiredVelZ) * lerp;
    state.wiredRotY += state.wiredVelY;
    state.wiredRotX += state.wiredVelX;
    state.wiredRotZ += state.wiredVelZ;
  }

  const glow = ctx.createRadialGradient(cx, cy, baseRadius * 0.12, cx, cy, baseRadius * 1.48);
  glow.addColorStop(0, palette.wiredGlow);
  glow.addColorStop(0.65, colors.brandMagentaSubtle);
  glow.addColorStop(1, 'transparent');
  ctx.globalAlpha = 0.24 + (0.18 + bass * 0.48) * fade;
  ctx.fillStyle = glow;
  ctx.beginPath();
  ctx.arc(cx, cy, baseRadius * 1.48, 0, Math.PI * 2);
  ctx.fill();
  ctx.globalAlpha = 1;

  const latRings = 10;
  const lonSegs = 16;
  const rotY = state.wiredRotY;
  const rotX = state.wiredRotX;
  const rotZ = state.wiredRotZ;
  const twistStrength = 0.02 + (mid * 1.35 + bass * 0.75 + state.kickImpulse * 0.65) * fade;
  const fov = baseRadius * 3.4;

  const cosX = Math.cos(rotX);
  const sinX = Math.sin(rotX);
  const cosZ = Math.cos(rotZ);
  const sinZ = Math.sin(rotZ);

  const px: number[][] = [];
  const py: number[][] = [];
  const pz: number[][] = [];

  for (let i = 0; i <= latRings; i += 1) {
    const v = i / latRings;
    const phi = v * Math.PI;
    const sinPhi = Math.sin(phi);
    const cosPhi = Math.cos(phi);
    const rowX: number[] = [];
    const rowY: number[] = [];
    const rowZ: number[] = [];

    const bandLat = (bands[Math.floor(v * (VIZ_BAND_COUNT - 1))] ?? 0) * fade;
    const latTwist = Math.sin(phi * 2 + state.phase * 1.35) * twistStrength * 0.48;

    for (let j = 0; j < lonSegs; j += 1) {
      const u = j / lonSegs;
      const bandLon = (bands[(i * 4 + j * 3) % VIZ_BAND_COUNT] ?? 0) * fade;
      const theta = u * Math.PI * 2 + rotY + latTwist;
      const radialDisp =
        1 +
        (bandLat * 0.18 + bandLon * 0.14) * sinPhi +
        Math.sin(theta * 3 + phi * 2 - state.phase * 1.8) * 0.04 * (bass + high) * fade;

      const r = baseRadius * radialDisp;
      const x0 = r * sinPhi * Math.cos(theta);
      const y0 = r * cosPhi;
      const z0 = r * sinPhi * Math.sin(theta);

      const y1 = y0 * cosX - z0 * sinX;
      const z1 = y0 * sinX + z0 * cosX;
      const x2 = x0 * cosZ - y1 * sinZ;
      const y2 = x0 * sinZ + y1 * cosZ;

      const scale = fov / (fov + z1 + baseRadius * 0.6);
      rowX.push(cx + x2 * scale);
      rowY.push(cy + y2 * scale);
      rowZ.push(z1 / baseRadius);
    }
    px.push(rowX);
    py.push(rowY);
    pz.push(rowZ);
  }

  const strokeColor = colors.isRetroJp
    ? colors.retroAmber
    : colors.isBw
      ? colors.textPrimary
      : palette.wiredLine;

  ctx.strokeStyle = strokeColor;
  ctx.lineJoin = 'round';
  ctx.lineCap = 'round';

  const drawSegment = (ax: number, ay: number, az: number, bx: number, by: number, bz: number) => {
    const depth = (az + bz) * 0.5;
    const frontFactor = Math.max(0, Math.min(1, 0.55 - depth * 0.5));
    ctx.globalAlpha = 0.16 + frontFactor * (0.55 + 0.25 * fade);
    ctx.lineWidth = (0.75 + frontFactor * 0.9) * dpr;
    ctx.beginPath();
    ctx.moveTo(ax, ay);
    ctx.lineTo(bx, by);
    ctx.stroke();
  };

  for (let i = 0; i < latRings; i += 1) {
    for (let j = 0; j < lonSegs; j += 1) {
      const jNext = (j + 1) % lonSegs;
      const xA = px[i][j];
      const yA = py[i][j];
      const zA = pz[i][j];
      const xB = px[i][jNext];
      const yB = py[i][jNext];
      const zB = pz[i][jNext];
      const xC = px[i + 1][j];
      const yC = py[i + 1][j];
      const zC = pz[i + 1][j];
      const xD = px[i + 1][jNext];
      const yD = py[i + 1][jNext];
      const zD = pz[i + 1][jNext];

      if (i > 0) drawSegment(xA, yA, zA, xB, yB, zB);
      drawSegment(xA, yA, zA, xC, yC, zC);
      if ((i + j) % 2 === 0) {
        drawSegment(xA, yA, zA, xD, yD, zD);
      } else {
        drawSegment(xB, yB, zB, xC, yC, zC);
      }
    }
  }
  ctx.globalAlpha = 1;
}

// ---------------------------------------------------------------------------
// 2. RETRO TV — Mayor cantidad de barras CRT bien definidas con aberración RGB
// ---------------------------------------------------------------------------
export function drawRetroTv(p: StageFrameParams): void {
  const { ctx, w, h, dpr, bands, bass, mid, high, state, palette } = p;
  ctx.fillStyle = palette.voidBg;
  ctx.fillRect(0, 0, w, h);

  const fade = state.activityFade;
  const lineStep = Math.max(2, Math.round(3 * dpr));
  const cy = h * 0.5;
  // Más cantidad de barras nítidas (104 columnas) con separación limpia entre cada barra
  const cols = 104;
  const padX = w * 0.04;
  const usableW = w - padX * 2;
  const slotW = usableW / cols;
  const barW = Math.max(1.5 * dpr, slotW * 0.68);
  const baseBandH =
    h * (0.068 + (0.032 + bass * 0.13 + mid * 0.065 + state.kickBounce * 0.05) * fade);

  // 1) Scanlines horizontales CRT sobre todo el escenario
  ctx.fillStyle = palette.crtScanline;
  for (let y = 0; y < h; y += lineStep) {
    ctx.fillRect(0, y, w, Math.max(1, Math.floor(dpr)));
  }

  // 2) Barras verticales CRT con aberración cromática RGB que desaceleran suavemente al pausar
  const chromaShift =
    (1.1 + (1.4 + bass * 5.2 + high * 4.4 + state.kickImpulse * 3.4) * fade) * dpr;
  const frameSeed = Math.floor(state.phase * 40);

  const drawSignalPass = (color: string, dx: number, dy: number, alpha: number) => {
    ctx.fillStyle = color;
    ctx.globalAlpha = alpha;
    for (let c = 0; c < cols; c += 1) {
      const nx = c / (cols - 1);
      const distCenter = Math.abs(nx - 0.5) * 2;
      const bandIdx = Math.min(
        VIZ_BAND_COUNT - 1,
        Math.floor((1 - distCenter * 0.78) * (VIZ_BAND_COUNT - 1)),
      );
      const spec = Math.pow(bands[bandIdx] ?? 0, 0.85) * fade;
      const ripple =
        (Math.sin(c * 0.42 + state.phase * 5.0) * 0.14 +
          Math.cos(c * 1.12 - state.phase * 3.6) * 0.1) *
        fade;
      const halfH = Math.max(
        h * 0.032,
        baseBandH * (0.58 + spec * 1.25 + ripple * (0.35 + bass + state.tempoActivity * 0.45)),
      );

      const topY = Math.floor((cy - halfH + dy) / lineStep) * lineStep;
      const botY = Math.ceil((cy + halfH + dy) / lineStep) * lineStep;
      const x = padX + c * slotW + dx;

      // Huecos rítmicos sutiles solo cuando hay actividad para mantener textura de TV analógica
      if (fade > 0.15) {
        const carrier = 0.54 + 0.46 * Math.sin(c * 1.35 + state.phase * 6.2);
        const grain = Math.sin((c * 19.7 + frameSeed * 13.1) * 1.7) * 0.5 + 0.5;
        if (distCenter < 0.82 && carrier * (0.6 + grain * 0.6) < (0.28 - spec * 0.14) * fade) {
          continue;
        }
      }

      for (let y = topY; y < botY; y += lineStep) {
        if (fade > 0.15) {
          const lineNoise = Math.sin(y * 0.27 + c * 4.3 + frameSeed * 2.9) * 0.5 + 0.5;
          if (lineNoise < 0.16 * fade && distCenter < 0.78) continue;
        }
        const barH = Math.max(1, Math.round(lineStep * 0.56));
        ctx.fillRect(x, y, barW, barH);
      }
    }
  };

  ctx.save();
  ctx.globalCompositeOperation = 'lighter';
  drawSignalPass(palette.crtRed, -chromaShift, -0.6 * dpr, 0.28 + 0.28 * fade);
  drawSignalPass(palette.crtCyan, chromaShift, 0.6 * dpr, 0.28 + 0.28 * fade);
  drawSignalPass(palette.crtSignal, 0, 0, 0.48 + 0.34 * fade);
  ctx.restore();

  if (fade > 0.02) {
    const sweepY = ((state.phase * 68 * dpr) % (h + 70 * dpr)) - 35 * dpr;
    const sweepGrad = ctx.createLinearGradient(0, sweepY - 22 * dpr, 0, sweepY + 22 * dpr);
    sweepGrad.addColorStop(0, 'transparent');
    sweepGrad.addColorStop(0.5, palette.crtScanline);
    sweepGrad.addColorStop(1, 'transparent');
    ctx.globalAlpha = fade;
    ctx.fillStyle = sweepGrad;
    ctx.fillRect(0, sweepY - 22 * dpr, w, 44 * dpr);
  }
  ctx.globalAlpha = 1;
}

// ---------------------------------------------------------------------------
// 3. TRIP — Señal TV Glitch + aberración cromática RGB (estética CRT coherente con Retro TV)
// ---------------------------------------------------------------------------
export function drawTrip(p: StageFrameParams): void {
  const { ctx, w, h, dpr, bands, bass, mid, high, active, reducedMotion, state, palette } = p;
  ctx.fillStyle = palette.voidBg;
  ctx.fillRect(0, 0, w, h);

  const fade = state.activityFade;
  const cx = w * 0.5;
  const cy = h * 0.5;
  const lineStep = Math.max(2, Math.round(3 * dpr));

  // 1) Scanlines CRT finas de fondo
  ctx.fillStyle = palette.crtScanline;
  for (let y = 0; y < h; y += lineStep) {
    ctx.fillRect(0, y, w, Math.max(1, Math.floor(dpr)));
  }

  // 2) Generación / disipación suave de desgarros horizontales TV-glitch al beat
  if (state.tripGlitchCooldown > 0) state.tripGlitchCooldown -= 1;
  if (
    active &&
    !reducedMotion &&
    (state.kickImpulse > 0.24 || high > 0.32 || state.tempoActivity > 0.45) &&
    state.tripGlitchCooldown === 0
  ) {
    state.tripGlitchCooldown = 5;
    const count = 3 + Math.floor((state.kickImpulse + high) * 4);
    state.tripSlices = Array.from({ length: count }, (_, idx) => {
      const seed = Math.sin(state.phase * 31.7 + idx * 19.3);
      return {
        y: h * (0.14 + Math.abs(Math.sin(state.phase * 11.3 + idx * 4.7)) * 0.72),
        h: (4 + Math.abs(seed) * 18) * dpr,
        dx: seed * (18 + bass * 58 + state.kickImpulse * 42) * dpr,
        alpha: 0.75 + Math.min(0.25, high * 0.3),
      };
    });
  } else {
    for (let i = state.tripSlices.length - 1; i >= 0; i -= 1) {
      state.tripSlices[i].alpha *= active ? 0.84 : 0.86;
      state.tripSlices[i].dx *= 0.9;
      if (state.tripSlices[i].alpha < 0.03) {
        state.tripSlices.splice(i, 1);
      }
    }
  }

  // 3) Punto focal CRT cortado en líneas de barrido con separación cromática RGB viva
  const minDim = Math.min(w, h);
  const orbR = minDim * (0.105 + (bass * 0.035 + state.kickBounce * 0.028) * fade);
  const chromaX = (2.2 + (5.5 + bass * 14 + high * 12 + state.kickImpulse * 12) * fade) * dpr;
  const chromaY = (0.6 + (mid * 3.5 + state.kickImpulse * 3.0) * fade) * dpr;
  const frameSeed = Math.floor(state.phase * 36);

  const drawCrtFocalPass = (color: string, ox: number, oy: number, alpha: number) => {
    ctx.fillStyle = color;
    ctx.globalAlpha = alpha;
    const startY = Math.floor((cy - orbR * 1.15) / lineStep) * lineStep;
    const endY = Math.ceil((cy + orbR * 1.15) / lineStep) * lineStep;
    const sliceH = Math.max(1, Math.round(lineStep * 0.62));

    for (let y = startY; y <= endY; y += lineStep) {
      const dy = y - cy;
      const norm = dy / orbR;
      if (Math.abs(norm) >= 1) continue;
      const halfW = orbR * Math.sqrt(1 - norm * norm);

      // Jitter horizontal CRT por línea + desgarros activos sincronizados al espectro
      const bandIdx = Math.min(
        VIZ_BAND_COUNT - 1,
        Math.floor((norm + 1) * 0.5 * (VIZ_BAND_COUNT - 1)),
      );
      const bandVal = (bands[bandIdx] ?? 0) * fade;
      const jitter =
        Math.sin(y * 0.31 + frameSeed * 2.7) *
        (1.2 + bandVal * 16 + state.kickImpulse * 12) *
        fade *
        dpr;
      let tearDx = 0;
      for (let s = 0; s < state.tripSlices.length; s += 1) {
        const sl = state.tripSlices[s];
        if (y >= sl.y && y <= sl.y + sl.h) {
          tearDx = sl.dx * sl.alpha;
          break;
        }
      }
      const stretch = 1 + bandVal * 0.34;
      const wLine = halfW * 2 * stretch;
      ctx.fillRect(cx - wLine * 0.5 + ox + jitter + tearDx, y + oy, wLine, sliceH);
    }
  };

  // 4) Eje de señal horizontal TV-glitch cruzando el foco central (se calma suavemente al pausar)
  const drawGlitchSignalAxis = (color: string, ox: number, oy: number, alpha: number) => {
    ctx.strokeStyle = color;
    ctx.globalAlpha = alpha;
    ctx.lineWidth = (1.6 + bass * 1.4 * fade) * dpr;
    ctx.beginPath();
    const steps = 96;
    for (let i = 0; i <= steps; i += 1) {
      const nx = i / steps;
      const x = nx * w + ox;
      const distCenter = Math.abs(nx - 0.5) * 2;
      const envelope = Math.pow(Math.max(0, 1 - distCenter), 1.35);
      const bIdx = Math.min(VIZ_BAND_COUNT - 1, Math.floor(nx * VIZ_BAND_COUNT));
      const spec = (bands[bIdx] ?? 0) * fade;
      const spike =
        Math.sin(i * 1.7 + state.phase * 14) * spec * h * 0.16 * envelope +
        (Math.sin(i * 5.3 + frameSeed * 3.1) > 0.82 ? spec * 18 * dpr * envelope : 0);
      const y = cy + oy + spike;
      if (i === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    }
    ctx.stroke();
  };

  ctx.save();
  ctx.globalCompositeOperation = 'lighter';

  // Halo prismático sutil detrás del foco
  const halo = ctx.createRadialGradient(cx, cy, orbR * 0.2, cx, cy, orbR * 2.1);
  halo.addColorStop(0, palette.tripViolet);
  halo.addColorStop(0.55, palette.tripCool);
  halo.addColorStop(1, 'transparent');
  ctx.globalAlpha = 0.14 + (0.22 + bass * 0.25) * fade;
  ctx.fillStyle = halo;
  ctx.beginPath();
  ctx.arc(cx, cy, orbR * 2.1, 0, Math.PI * 2);
  ctx.fill();

  // Eje de señal CRT RGB
  drawGlitchSignalAxis(palette.crtRed, -chromaX * 0.7, -chromaY, 0.16 + 0.42 * fade);
  drawGlitchSignalAxis(palette.crtCyan, chromaX * 0.7, chromaY, 0.16 + 0.42 * fade);
  drawGlitchSignalAxis(palette.tripCore, 0, 0, 0.22 + 0.56 * fade);

  // Punto focal CRT RGB con aberración cromática
  drawCrtFocalPass(palette.tripWarm, -chromaX, -chromaY, 0.42 + 0.42 * fade);
  drawCrtFocalPass(palette.tripCool, chromaX, chromaY, 0.44 + 0.42 * fade);
  drawCrtFocalPass(palette.tripViolet, -chromaY * 1.5, chromaX * 0.35, 0.12 + 0.38 * fade);
  drawCrtFocalPass(palette.tripCore, 0, 0, 0.88);

  // Franjas de interferencia TV-glitch horizontales en toda la pantalla al beat
  for (let s = 0; s < state.tripSlices.length; s += 1) {
    const sl = state.tripSlices[s];
    const barW = w * (0.22 + (s % 3) * 0.18);
    const barX = (Math.sin(s * 11.7 + frameSeed) * 0.5 + 0.5) * (w - barW);
    const hLine = Math.max(1.5 * dpr, sl.h * 0.22);
    ctx.globalAlpha = sl.alpha * 0.42;
    ctx.fillStyle = palette.crtRed;
    ctx.fillRect(barX - chromaX * 0.6, sl.y, barW, hLine);
    ctx.fillStyle = palette.crtCyan;
    ctx.fillRect(barX + chromaX * 0.6, sl.y + 1.5 * dpr, barW, hLine);
    ctx.fillStyle = palette.crtSignal;
    ctx.fillRect(barX + sl.dx * 0.15, sl.y + 0.5 * dpr, barW * 0.65, hLine);
  }

  ctx.restore();
  ctx.globalAlpha = 1;
}

// ---------------------------------------------------------------------------
// 4. DIMENSION GLITCH — Lluvia kana con desaceleración suave al pausar
// ---------------------------------------------------------------------------
const KANA_CHARS =
  'あいうえおかきくけこさしすせそたちつてとアイウエオカキクケコサシスセソタチツテトナニヌネノハヒフヘホマミムメモヤユヨラリルレロワヲン';

export function drawDimensionGlitch(p: StageFrameParams): void {
  const { ctx, w, h, dpr, bands, bass, active, reducedMotion, state, palette } = p;
  ctx.fillStyle = palette.voidBg;
  ctx.fillRect(0, 0, w, h);

  const fade = state.activityFade;
  const fontSize = Math.max(12, Math.round(16 * dpr));
  const colSpacing = Math.round(fontSize * 1.52);
  const colCount = Math.max(10, Math.ceil(w / colSpacing));

  if (state.lastGlitchColCount !== colCount || state.glitchCols.length !== colCount) {
    state.glitchCols = Array.from({ length: colCount }, (_, i) => ({
      y: ((i * 73) % Math.max(1, Math.floor(h / fontSize))) * fontSize - h * 0.25,
      speed: 0.65 + ((i * 37) % 10) * 0.09,
      length: 9 + ((i * 19) % 13),
      seed: i * 131 + 17,
    }));
    state.lastGlitchColCount = colCount;
  }

  if (
    active &&
    !reducedMotion &&
    (state.kickImpulse > 0.28 || state.tempoActivity > 0.55) &&
    state.glitchTimer <= 0
  ) {
    state.glitchTimer = 7;
    const sliceCount = 2 + Math.floor((state.kickImpulse + state.tempoActivity * 0.5) * 3.5);
    state.glitchSlices = Array.from({ length: sliceCount }, (_, idx) => {
      const hash = Math.sin(state.phase * 29 + idx * 17.3);
      return {
        y: Math.abs(Math.sin(state.phase * 13.3 + idx * 5.9)) * h * 0.85,
        h: (18 + Math.abs(hash) * 56) * dpr,
        dx: hash * (16 + bass * 46 + state.kickImpulse * 28) * dpr,
      };
    });
  } else if (state.glitchTimer > 0) {
    state.glitchTimer -= 1;
    if (state.glitchTimer === 0) state.glitchSlices = [];
  } else if (!active && state.glitchSlices.length > 0) {
    state.glitchSlices = [];
  }

  ctx.font = `${fontSize}px monospace`;
  ctx.textBaseline = 'top';
  ctx.textAlign = 'center';

  const targetFallSpeed = active
    ? 0.72 + state.rmsEnergy * 2.6 + state.tempoActivity * 2.5 + state.kickImpulse * 1.4
    : 0;
  // Desacelera suavemente hasta detenerse al pausar (sin saltos)
  state.glitchFallVel += (targetFallSpeed - state.glitchFallVel) * (active ? 0.16 : 0.08);
  if (!active && state.glitchFallVel < 0.005) state.glitchFallVel = 0;

  const charFlicker = Math.floor(state.phase * 3.2);

  for (let c = 0; c < colCount; c += 1) {
    const col = state.glitchCols[c];
    const band = (bands[(c * 3) % VIZ_BAND_COUNT] ?? 0) * fade;

    if (!reducedMotion && state.glitchFallVel > 0) {
      col.y += col.speed * (state.glitchFallVel + band * 1.55) * dpr;
      if (col.y - col.length * fontSize > h + fontSize * 2) {
        col.y = -fontSize * (2 + (col.seed % 5));
        col.seed = (col.seed + 29) % 997;
      }
    }

    const baseX = c * colSpacing + colSpacing * 0.5;
    for (let k = 0; k < col.length; k += 1) {
      const charY = col.y - k * fontSize * 1.14;
      if (charY < -fontSize || charY > h + fontSize) continue;

      let offsetX = 0;
      let isTorn = false;
      for (let s = 0; s < state.glitchSlices.length; s += 1) {
        const sl = state.glitchSlices[s];
        if (charY >= sl.y && charY <= sl.y + sl.h) {
          offsetX = sl.dx;
          isTorn = true;
          break;
        }
      }

      const charIdx =
        Math.abs(col.seed + k * 7 + (k === 0 || isTorn ? charFlicker : 0)) % KANA_CHARS.length;
      const ch = KANA_CHARS[charIdx];
      const fadeTrail = 1 - k / col.length;

      if (isTorn || (band > 0.58 && k < 3)) {
        const shift = isTorn ? 2.8 * dpr : 1.5 * dpr;
        ctx.globalAlpha = fadeTrail * (isTorn ? 0.65 : 0.35 * fade);
        ctx.fillStyle = palette.crtCyan;
        ctx.fillText(ch, baseX + offsetX + shift, charY);
        ctx.fillStyle = palette.crtRed;
        ctx.fillText(ch, baseX + offsetX - shift, charY);
      }

      ctx.globalAlpha =
        k === 0 ? 0.65 + 0.31 * fade : Math.max(0.08, fadeTrail * (0.48 + band * 0.48));
      ctx.fillStyle = k === 0 || (band > 0.68 && k < 2) ? palette.glitchHead : palette.glitchInk;
      ctx.fillText(ch, baseX + offsetX, charY);
    }
  }

  if (state.glitchSlices.length > 0) {
    ctx.globalAlpha = 0.22 * fade;
    ctx.fillStyle = palette.glitchHead;
    for (const sl of state.glitchSlices) {
      ctx.fillRect(0, sl.y, w, Math.max(1, dpr));
    }
  }
  ctx.globalAlpha = 1;
}

// ---------------------------------------------------------------------------
// Modos clásicos potenciados: Halo, Ondas y Barras (rebote vivo + parada suave)
// ---------------------------------------------------------------------------
export function drawClassicStageMode(mode: 'halo' | 'waves' | 'bars', p: StageFrameParams): void {
  const { ctx, w, h, dpr, bands, bass, mid, energy, state, colors } = p;
  const primary = colors.isRetroJp ? colors.retroAmber : colors.brandMagenta;
  const secondary = colors.isRetroJp ? colors.retroChampagne : colors.textSecondary;
  const fade = state.activityFade;
  const kickPunch = state.kickBounce * fade;

  if (mode === 'halo') {
    const cx = w / 2;
    const cy = h / 2;
    const baseR = Math.min(w, h) * 0.21 * (1 + bass * 0.28 * fade + kickPunch * 0.22);

    // Resplandor reactivo en el núcleo del halo
    const coreGlow = ctx.createRadialGradient(cx, cy, baseR * 0.15, cx, cy, baseR * 1.45);
    coreGlow.addColorStop(0, colors.brandMagentaGlow);
    coreGlow.addColorStop(0.55, colors.brandMagentaSubtle);
    coreGlow.addColorStop(1, 'transparent');
    ctx.globalAlpha = 0.15 + (0.25 + bass * 0.45 + kickPunch * 0.25) * fade;
    ctx.fillStyle = coreGlow;
    ctx.beginPath();
    ctx.arc(cx, cy, baseR * 1.45, 0, Math.PI * 2);
    ctx.fill();

    for (let ring = 0; ring < 3; ring += 1) {
      ctx.beginPath();
      const steps = 64;
      for (let s = 0; s <= steps; s += 1) {
        const idx = s % VIZ_BAND_COUNT;
        const a = (s / steps) * Math.PI * 2;
        const rawBand = Math.pow(bands[idx] ?? 0, 0.78);
        const bandAmp = rawBand * (62 - ring * 14) * dpr * (1 + kickPunch * 0.35);
        const wave =
          Math.sin(a * (3 + ring * 2) + state.phase * (2.2 + ring * 0.6)) *
          (12 + kickPunch * 10) *
          dpr *
          Math.max(0.08 * fade, energy);
        const r = baseR + ring * (28 + kickPunch * 12) * dpr + bandAmp + wave;
        const x = cx + Math.cos(a) * r;
        const y = cy + Math.sin(a) * r;
        if (s === 0) ctx.moveTo(x, y);
        else ctx.lineTo(x, y);
      }
      ctx.closePath();
      ctx.strokeStyle = ring === 0 ? primary : ring === 1 ? secondary : colors.textMuted;
      ctx.globalAlpha = ring === 0 ? 0.94 : ring === 1 ? 0.56 : 0.3;
      ctx.lineWidth = (ring === 0 ? 3.8 + kickPunch * 1.8 : 2.0 + kickPunch * 0.6) * dpr;
      ctx.stroke();
    }
    ctx.globalAlpha = 1;
    return;
  }

  if (mode === 'waves') {
    for (let l = 0; l < 4; l += 1) {
      ctx.beginPath();
      const segments = 64;
      const bounceOffset = (l % 2 === 0 ? -1 : 1) * kickPunch * 18 * dpr;
      for (let s = 0; s <= segments; s += 1) {
        const nx = s / segments;
        const x = nx * w;
        const band = Math.pow(bands[Math.min(VIZ_BAND_COUNT - 1, s)] ?? 0, 0.8);
        const envelope = Math.sin(nx * Math.PI);
        const waveMotion =
          Math.sin(nx * (6 + l * 1.5) + state.phase * (2.0 + l * 0.45) + l) *
          (28 + l * 8 + kickPunch * 24) *
          dpr *
          Math.max(0.1 * fade, energy);
        const specKick = band * (112 - l * 18) * dpr * (0.45 + 0.55 * envelope);
        const y =
          h * (0.38 + l * 0.085) +
          bounceOffset +
          waveMotion * envelope -
          specKick +
          mid * 14 * dpr * fade;
        if (s === 0) ctx.moveTo(x, y);
        else ctx.lineTo(x, y);
      }
      ctx.strokeStyle = l % 2 === 0 ? primary : secondary;
      ctx.globalAlpha = 0.9 - l * 0.14;
      ctx.lineWidth = (3.4 - l * 0.45 + kickPunch * 1.1) * dpr;
      ctx.lineCap = 'round';
      ctx.lineJoin = 'round';
      ctx.stroke();
    }
    ctx.globalAlpha = 1;
    return;
  }

  // Barras: 56 columnas responsivas con rebote al kick y picos con gravedad suave
  const count = 56;
  const padX = 32 * dpr;
  const gap = 4 * dpr;
  const barW = Math.max(2, (w - padX * 2 - gap * (count - 1)) / count);
  const baseY = h * 0.8;
  const maxBarH = h * 0.62;

  for (let i = 0; i < count; i += 1) {
    const bandIdx = Math.min(VIZ_BAND_COUNT - 1, Math.floor((i / count) * VIZ_BAND_COUNT));
    const boosted = Math.min(1, Math.pow(bands[bandIdx] ?? 0, 0.76) * (1.12 + kickPunch * 0.34));
    const idleWave = (Math.sin(state.phase * 1.4 + i * 0.28) * 0.5 + 0.5) * 0.035;
    const level = Math.max(idleWave, boosted);

    // Picos flotantes con caída suave por gravedad (también descienden suavemente al pausar)
    if (level > state.barPeaks[i]) {
      state.barPeaks[i] = level;
    } else {
      state.barPeaks[i] = Math.max(level, state.barPeaks[i] - 0.014);
    }

    const bh = Math.max(5 * dpr, level * maxBarH);
    const x = padX + i * (barW + gap);
    const y = baseY - bh;
    ctx.fillStyle = i % 3 === 0 ? primary : secondary;
    ctx.globalAlpha = 0.88;
    ctx.fillRect(x, y, barW, bh);

    // Tapa de pico superior que cae suavemente
    if (state.barPeaks[i] > 0.06) {
      const peakY = baseY - Math.max(5 * dpr, state.barPeaks[i] * maxBarH) - 4 * dpr;
      ctx.fillStyle = primary;
      ctx.globalAlpha = 0.72 * Math.min(1, state.barPeaks[i] * 2.5);
      ctx.fillRect(x, peakY, barW, Math.max(2 * dpr, 2.5 * dpr));
    }
  }
  ctx.globalAlpha = 1;
}

export function renderStageMode(mode: StageVizMode, params: StageFrameParams): void {
  switch (mode) {
    case 'wired':
      drawWired(params);
      return;
    case 'retro-tv':
      drawRetroTv(params);
      return;
    case 'trip':
      drawTrip(params);
      return;
    case 'dimension-glitch':
      drawDimensionGlitch(params);
      return;
    case 'halo':
    case 'waves':
    case 'bars':
      drawClassicStageMode(mode, params);
      return;
  }
}
