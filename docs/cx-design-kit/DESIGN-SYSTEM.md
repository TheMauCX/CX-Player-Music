# CX Design System — "CX Ecosystem"

> Especificación extraída del código de **CX Player** (`src/lib/styles/tokens.css`, `src/lib/components/*`, `docs/contracts/design-tokens.md`).
> Objetivo: que cualquier app nueva (CX Notes, CX Tasks, …) se vea y se sienta como parte de la misma familia.
> **Fuente de verdad:** el código. Si este documento y `tokens.css` difieren, gana `tokens.css` (ver §14, discrepancias conocidas).

---

## 1. Principios

1. **Una superficie, un material.** El fondo y los controles comparten el mismo color (`--surface`); el relieve lo da la luz (sombras), no el color.
2. **Un único acento.** Todo el sistema gira alrededor de un color de marca (`--brand-magenta`). Es invariante de nombre, no de valor: cada estilo lo redefine (magenta / terracota / blanco-negro).
3. **Tres estilos × dos polaridades × contraste.** Se cambia la piel completa con atributos en `<html>`, sin tocar componentes.
4. **Estado = doble codificación.** Nunca solo sombra: siempre color, icono o indicador además.
5. **Cero literales.** Los componentes nunca escriben `#hex`, `rgb()` ni `hsl()`: solo `var(--token)`.
6. **Rendimiento visual.** Prohibido animar `box-shadow`; se anima `opacity` de pseudo-elementos. Filas de lista planas.
7. **Accesible por defecto.** WCAG 2.1 AA mínimo en todos los pares texto/superficie; modo de alto contraste y movimiento reducido.

---

## 2. Mecanismo de temas

Tres ejes independientes, todos como atributos de `<html>`:

| Eje | Atributo | Valores | Defecto |
|---|---|---|---|
| Estilo | `data-style` | `neumorphic` · `retro-jp` · `bw` | `neumorphic` (o sin atributo) |
| Polaridad | `data-theme` | `dark` · `light` | `dark` (o sin atributo) |
| Contraste | `data-contrast` | `high` (presente/ausente) | ausente |

```html
<html data-style="retro-jp" data-theme="light" data-contrast="high">
```

Reglas de cascada (orden en `tokens.css`):
1. `:root, [data-theme='dark']` → define **todos** los tokens (neumórfico oscuro). Es la base y el fallback.
2. `[data-theme='light']` → solo lo que cambia en neumórfico claro.
3. `[data-contrast='high']` → `--divider` pasa a `--border-contrast`.
4. `[data-style='retro-jp']` (+ `[data-theme='light']`, + `[data-contrast='high']`) → sobreescribe paleta, relieve, radios, tipografía.
5. `[data-style='bw']` (+ light, + high) → ídem.
6. `@media (prefers-reduced-motion: reduce)` → todas las duraciones a `0ms`.

Aplicación en runtime (patrón a copiar):

```ts
const root = document.documentElement;
root.setAttribute('data-style', style);
root.setAttribute('data-theme', theme);
highContrast ? root.setAttribute('data-contrast', 'high') : root.removeAttribute('data-contrast');
```

El nombre `--brand-magenta` se **mantiene en todos los estilos** aunque el color deje de ser magenta (en `retro-jp` es terracota, en `bw` es blanco/negro). No renombrar: los componentes dependen del nombre.

---

## 3. Marca

### 3.1 Identidad
- **Logo:** círculo neumórfico con un ojo-estrella de 4 puntas (magenta, con resplandor), un ojo-disco, medio aro blanco/medio aro negro y sonrisa. Archivos: `assets/brand/logo.svg`, `logo-mark.png`, `logo-1024.png`.
- **Estrella de marca (`StarIndicator`):** estrella de 4 puntas alargada verticalmente, `viewBox 0 0 24 24`,
  `M12,2 C12.4,8.5 13.5,10.8 21,11.5 C13.5,12.2 12.4,14.5 12,22 C11.6,14.5 10.5,12.2 3,11.5 C10.5,10.8 11.6,8.5 12,2 Z`.
  Inactiva: `--text-muted`. Activa: `--brand-magenta` + `drop-shadow(0 0 6px var(--brand-magenta-glow))` + pulso de escala 0.85 → 1.2 → 1 (`--dur-normal`).
  Es **el** elemento reconocible del ecosistema: toda app CX debe usarla como indicador de "activo/seleccionado" o "ahora".
- **Idioma de la UI:** español.

### 3.2 Tokens de marca (base neumórfica)

| Token | Valor | Uso |
|---|---|---|
| `--brand-magenta` | `#C42BDD` | Acento UI: progreso, iconos activos, foco |
| `--brand-magenta-glow` | `rgba(196,43,221,.45)` | Resplandor del elemento activo |
| `--brand-magenta-subtle` | `rgba(196,43,221,.12)` | Fondo tintado de seleccionado |
| `--brand-magenta-ink` | `#8E1BA3` | Texto de acento sobre superficie clara |
| `--brand-magenta-soft` | `#D86BEB` | Texto de acento sobre superficie oscura |
| `--brand-void` | `#0E0614` | Violeta oscuro de ilustración / splash |
| `--brand-halo` | `rgba(196,43,221,.22)` | Halo radial de marca |
| `--brand-ink` | `#161616` | Trazo oscuro del logo |
| `--brand-paper` | `#F5F5F5` | Trazo claro del logo / texto sobre acento |

Para una app **hija** del ecosistema: mantén `--brand-magenta` como acento del ecosistema. Si necesitas un acento propio por app, **añade** `--app-accent` y úsalo solo en el logo/identidad de esa app, nunca para reemplazar los estados de UI.

---

## 4. Color por estilo y polaridad

### 4.1 Neumorphic (defecto)

| Token | Oscuro | Claro |
|---|---|---|
| `--surface` | `#1F1C24` | `#E3E2E7` |
| `--surface-row-hover` | `#27232D` | `#DAD9DF` |
| `--surface-row-active` | `#2B2533` | `#D5D2DD` |
| `--surface-overlay` | `rgba(19,17,22,.72)` | `rgba(28,26,33,.42)` |
| `--shadow-light` | `#2B2731` | `#FFFFFF` |
| `--shadow-dark` | `#131116` | `#B8B6C0` |
| `--text-primary` | `#ECE8F0` | `#1C1A21` |
| `--text-secondary` | `#A7A1B0` | `#5D5966` |
| `--text-muted` | `#76707F` | `#86828F` |
| `--text-accent` | `= --brand-magenta-soft` | `= --brand-magenta-ink` |
| `--divider` | `rgba(236,232,240,.06)` | `rgba(28,26,33,.08)` |
| `--border-contrast` | `rgba(236,232,240,.24)` | `rgba(28,26,33,.22)` |
| `--status-danger` | `#F06A7A` | `#B82538` |
| `--status-warning` | `#F0B45A` | `#945B00` |

`--text-muted` solo para texto grande (≥ 18 px bold), placeholders, iconos inactivos o deshabilitados.

### 4.2 Retro-Futurismo Japonés (`retro-jp`) — "consola bento"

| Token | Oscuro | Claro |
|---|---|---|
| `--surface` | `#0D0D0F` | `#F7ECE6` |
| `--surface-elevated` | `#171415` | `#EDE0D8` |
| `--surface-contrast` | `#F7ECE6` | `#0D0D0F` |
| `--text-on-contrast` | `#0D0D0F` | `#F7ECE6` |
| `--surface-row-hover` | `#1C181A` | `#E8D8CE` |
| `--surface-row-active` | `#261F1C` | `#E0CBB9` |
| `--surface-overlay` | `rgba(13,13,15,.84)` | `rgba(13,13,15,.56)` |
| `--text-primary` | `#F7ECE6` | `#0D0D0F` |
| `--text-secondary` | `#CAA07D` | `#534942` |
| `--text-muted` | `#A69B8C` | `#6E645B` |
| `--brand-magenta` (acento) | `#E27246` | `#C64D21` |
| `--brand-magenta-glow` | `rgba(226,114,70,.42)` | `rgba(198,77,33,.35)` |
| `--brand-magenta-subtle` | `rgba(226,114,70,.16)` | `rgba(198,77,33,.14)` |
| `--brand-magenta-ink` | `#9E3712` | `#9E3712` |
| `--brand-magenta-soft` | `#F0B85A` | `#9E3712` |
| `--text-accent` | `= soft` | `= ink` |
| `--retro-cream` | `#F7ECE6` | `#F7ECE6` |
| `--retro-champagne` | `#CAA07D` | `#CAA07D` |
| `--retro-amber` | `#F0B85A` | `#D69830` |
| `--retro-coral` | `#EF5462` | `#B92738` |
| `--retro-taupe` | `#A69B8C` | `#7E7469` |
| `--divider` | `rgba(202,160,125,.24)` | `rgba(13,13,15,.18)` |
| `--border-contrast` | `rgba(247,236,230,.55)` | `rgba(13,13,15,.52)` |
| `--status-danger` | `#EF5462` | `#B92738` |
| `--status-warning` | `#F0B85A` | `#8F5700` |
| `--shadow-light` | `#171415` | `#FFFFFF` |
| `--shadow-dark` | `#000000` | `#B8A99D` |
| `--shadow-hard` | `#CAA07D` | `#0D0D0F` |

Carácter: obsidiana ↔ crema cálido, terracota/ámbar, bloques bicolor invertidos (`--surface-contrast`), píldoras, bordes de 1.5 px, sombras **duras** (sin blur).

### 4.3 Editorial Brutalista Monocromo (`bw`) — 100 % acromático

| Token | Oscuro | Claro |
|---|---|---|
| `--surface` | `#080808` | `#F5F5F5` |
| `--surface-elevated` | `#111111` | `#EAEAEA` |
| `--surface-contrast` | `#FFFFFF` | `#0A0A0A` |
| `--text-on-contrast` | `#080808` | `#F5F5F5` |
| `--surface-row-hover` | `#161616` | `#E4E4E4` |
| `--surface-row-active` | `#1F1F1F` | `#DADADA` |
| `--surface-overlay` | `rgba(8,8,8,.88)` | `rgba(10,10,10,.62)` |
| `--text-primary` | `#FFFFFF` | `#0A0A0A` |
| `--text-secondary` | `#B8B8B8` | `#474747` |
| `--text-muted` | `#8A8A8A` | `#636363` |
| `--brand-magenta` (acento) | `#FFFFFF` | `#0A0A0A` |
| `--brand-magenta-glow` | `rgba(255,255,255,.34)` | `rgba(10,10,10,.24)` |
| `--brand-magenta-subtle` | `rgba(255,255,255,.12)` | `rgba(10,10,10,.08)` |
| `--brand-magenta-ink` / `-soft` | `#0A0A0A` / `#FFFFFF` | `#0A0A0A` / `#0A0A0A` |
| `--divider` | `rgba(255,255,255,.22)` | `rgba(10,10,10,.22)` |
| `--border-contrast` | `#FFFFFF` | `#0A0A0A` |
| `--shadow-hard` | `#FFFFFF` | `#0A0A0A` |
| `--shadow-light` / `--shadow-dark` | `#111111` / `#000000` | `#FFFFFF` / `#CFCFCF` |
| `--status-danger` | `#FFFFFF` | `#0A0A0A` |
| `--status-warning` | `#D4D4D4` | `#2E2E2E` |

En `bw` el peligro/aviso **no se distingue por color**: debe llevar icono o borde explícito.

### 4.4 Contraste reforzado (`data-contrast="high"`)
- `--divider` ← `--border-contrast`.
- Paneles, inputs y controles añaden `border: 1px solid var(--border-contrast)`.
- En `retro-jp`/`bw`: `--border-retro` y `--control-border` pasan a `2px solid var(--border-contrast)`; en `bw` además `--outline-stroke-width: 0`.
- El acento dinámico se ignora (`--dyn-accent = --brand-magenta`).

### 4.5 Ratios WCAG medidos (referencia)

| Estilo/tema | text-primary | text-secondary | text-muted | text-accent | acento UI (≥ 3:1) |
|---|---|---|---|---|---|
| Neumorphic oscuro | 13.90 | 6.70 | — | 5.78 | 3.79 |
| Neumorphic claro | 13.37 | 5.28 | — | 5.75 | 3.44 |
| Retro JP oscuro | 16.73 | 8.17 | 7.11 | 10.83 | 6.22 |
| Retro JP claro | 16.73 | 7.54 | 4.98 | 6.01 | 4.04 |
| B&W oscuro | 20.03 | 10.10 | 5.80 | 20.03 | 20.03 |
| B&W claro | 18.16 | 8.52 | 5.51 | 18.16 | 18.16 |

Regla de oro: texto de acento → `--text-accent` (nunca `--brand-magenta` sobre texto); controles/progreso → `--brand-magenta`.

---

## 5. Tokens semánticos multi-estilo

Estos existen en **todos** los estilos para que un mismo componente se adapte solo. En neumórfico tienen valores "neutros":

| Token | Neumorphic | Retro JP | B&W |
|---|---|---|---|
| `--surface-elevated` | `= --surface` | distinto de `--surface` | distinto de `--surface` |
| `--surface-contrast` | `= --surface` | bloque invertido | bloque invertido |
| `--text-on-contrast` | `= --text-primary` | inverso | inverso |
| `--control-border` | `1px solid transparent` | `1.5px solid var(--divider)` | `1px solid var(--divider)` |
| `--border-retro` | `1px solid transparent` | `1.5px solid var(--divider)` | `1px solid var(--divider)` |
| `--shadow-hard` | `= --shadow-dark` | `#CAA07D` / `#0D0D0F` | `#FFFFFF` / `#0A0A0A` |
| `--outline-stroke-width` | `0px` | `0px` | `1.15px` |

**Contrato para apps nuevas:** al construir un componente, usa `--surface-elevated` para paneles, `--surface-contrast`/`--text-on-contrast` para el estado "invertido/activo", y `--control-border` para el borde de controles. Así funciona en los 3 estilos sin ramas.

### 5.1 Acento dinámico y moodbar (opcionales)
- `--dyn-accent-source` (lo fija JS con el color dominante de la portada/imagen) → `--dyn-accent` y `--dyn-accent-soft`.
- Cálculo en OKLCH: luminosidad acotada (`L ∈ [0.68, 0.86]` oscuro, `[0.30, 0.44]` claro, croma ≤ 0.22/0.20), mezclado 80 % con el acento de marca. Sin fuente → cae a `--brand-magenta`. Ignorado en `bw` y alto contraste.
- `--mood-low/mid/high`: tres colores para visualizaciones de energía (neumórfico: magenta / warning / `#5AC8F0` oscuro `#1A6F94` claro; retro: coral / ámbar / crema o taupe; bw: grises).
- Solo cambian `color`, `background-color`, `border-color`, `fill`.

---

## 6. Elevación y relieve

Cuatro niveles. Los componentes **solo** usan estos tokens (nunca `box-shadow` propio, salvo foco/glow).

| Token | Neumorphic | Retro JP | B&W |
|---|---|---|---|
| `--neu-raised` | `-6px -6px 14px light, 6px 6px 14px dark` | `0 0 0 1.5px divider, 3px 3px 0 0 shadow-hard` | `0 0 0 1px divider` |
| `--neu-raised-sm` | `-3px -3px 7px light, 3px 3px 7px dark` | `0 0 0 1.5px divider, 2px 2px 0 0 shadow-hard` | `0 0 0 1px divider` |
| `--neu-inset` | `inset -4px -4px 9px light, inset 4px 4px 9px dark` | `inset 0 0 0 1.5px text-secondary` | `inset 0 0 0 1px text-secondary` |
| `--neu-flat` | `none` | `none` | `none` |
| `--glow-active` | `0 0 0 1px brand, 0 0 16px brand-glow` | `0 0 0 2px brand` | `0 0 0 2px brand` |

Parámetros: `--neu-distance: 6px`, `--neu-blur: 14px`.

Reglas:
- `--glow-active` se reserva a **foco de teclado** (`:focus-visible`) y al indicador principal de reproducción/actividad.
- Un control "pulsado" pasa de `raised` a `inset`.
- Las filas de lista usan `--neu-flat`; nunca sombras.
- `retro-jp`: relieve = borde nítido + sombra dura desplazada. Nunca difuso.
- `bw`: relieve = marco de 1 px. Cero sombras.

---

## 7. Geometría

| Token | Neumorphic | Retro JP | B&W |
|---|---|---|---|
| `--radius-sm` | 8px | 6px | 0px |
| `--radius-control` | 12px | 999px (píldora) | 2px |
| `--radius-panel` | 20px | 18px | 0px |
| `--radius-round` | 50% | 50% | 50% |

Espaciado (escala única, todos los estilos): `--space-1…7` = **4, 8, 12, 16, 24, 32, 48 px**.

Medidas de layout de referencia (CX Player):

| Elemento | Medida |
|---|---|
| Sidebar | 220 px de ancho, padding `16/12`, borde derecho `1px --divider` |
| TopBar | 64 px de alto |
| Player bar | ≥ 120 px, padding `12/16`, borde superior `1px --divider` |
| Drawer lateral | 360 px (cola) / 440 px (detalle), `max-width: 90vw`, borde izquierdo |
| Fila de lista | 44 px de alto, padding horizontal `--space-5` |
| Cabecera de drawer | 64 px (detalle 56 px) |
| Botón sm / md / lg | 32 / 40 / 48 px de alto |
| Icono-botón sm / md / lg | 32 / 42 / 52 px |
| Input | 40 px de alto |
| Toggle | 48 × 26 px (thumb 20 px) |
| Slider | contenedor 32 px, pista 8 px, thumb 20 px |
| Menú contextual | 230 px |
| Toast | 300–440 px, `bottom: 84px; right: --space-5` |

Estructura del shell: `app-shell` (columna) → `app-body` (fila: Sidebar + contenido `flex:1`) + barra inferior. Todo con `overflow: hidden` y scroll interno por panel. Escala de UI global mediante `--ui-scale` (aplicada con zoom nativo del webview, no con `zoom` CSS).

---

## 8. Tipografía

| Rol | Neumorphic | Retro JP | B&W |
|---|---|---|---|
| `--font-sans` | Manrope | Manrope | **Space Grotesk** |
| `--font-display` | = sans | **Jersey 25** (pixel, OFL) | Space Grotesk |
| `--font-mono` | JetBrains Mono | JetBrains Mono | JetBrains Mono |

Pilas completas:
```css
--font-sans: 'Manrope', system-ui, -apple-system, 'Segoe UI', sans-serif;      /* bw: 'Space Grotesk', … */
--font-mono: 'JetBrains Mono', ui-monospace, 'Cascadia Mono', monospace;
--font-display: var(--font-sans);                                               /* retro-jp: 'Jersey 25', var(--font-sans) */
```

Carga (npm `@fontsource/*`, pesos mínimos): Manrope 400/500/700 · Space Grotesk 400/500/700 · JetBrains Mono 400/500 · Jersey 25 vía `@font-face` local (`font-display: swap`, licencia `OFL-Jersey25.txt`).

Escala: `--fs-xs 12` · `--fs-sm 13` · `--fs-md 15` · `--fs-lg 18` · `--fs-xl 24` · `--fs-2xl 32` px. Pesos: `--fw-regular 400` · `--fw-medium 500` · `--fw-bold 700`.

Base del `body`: `--fs-md`, `--text-primary`, `--font-sans`, `-webkit-font-smoothing: antialiased`, `user-select: none` (app de escritorio; reactivar en campos y texto copiable).

Encabezados `h1–h3`:
- Neumorphic: sans normal.
- Retro JP: `--font-display`, peso 400, `letter-spacing: .02em`.
- B&W: `--font-display`, peso 700, `letter-spacing: -.03em`, **MAYÚSCULAS**.

Texto de controles:
- Neumorphic: sans, `--fw-medium`.
- Retro JP: MAYÚSCULAS, `letter-spacing: .06em`.
- B&W: **mono**, bold, MAYÚSCULAS, `letter-spacing: .08em`.

**Números, tiempos, contadores e índices:** siempre `--font-mono` + `font-variant-numeric: tabular-nums` (p. ej. `1:12 / 3:42`).

---

## 9. Movimiento

```css
--ease-out: cubic-bezier(0.2, 0.8, 0.2, 1);
--dur-press: 90ms;     /* feedback de pulsación */
--dur-fast: 140ms;     /* hover, color, fondo */
--dur-normal: 220ms;   /* entrada de drawers/toasts, slider thumb, estrella */
--dur-slow: 400ms;
```

- Transiciones: solo `opacity`, `transform`, `color`, `background-color`, `border-color`, `stroke-dashoffset`. **Nunca `box-shadow`.**
- Entrada de vista: fade `--dur-fast`. Drawer: `translateX(100%) → 0` en `--dur-normal`. Toast: `translateY(12px) scale(.97) → 0 / 1`.
- `retro-jp`: pulsación = `transform: translate(1px, 1px)`.
- `bw`: **sin transiciones** (`transition: none`), inversión binaria instantánea.
- `prefers-reduced-motion`: duraciones a 0 y animaciones a `0.01ms`.

Capas (`z-index`): `--z-playerbar 10` < `--z-drawer 500` < `--z-modal 1000` < `--z-toast 1100`.

---

## 10. Patrón de botón neumórfico (sin animar sombras)

Receta canónica; todo control con relieve la sigue:

```css
.neu-control { position: relative; background-color: var(--surface); border: none; }
.neu-control::before, .neu-control::after {
  content: ''; position: absolute; inset: 0; border-radius: inherit; pointer-events: none;
  transition: opacity var(--dur-press) var(--ease-out);
}
.neu-control::before { box-shadow: var(--neu-raised); opacity: 1; }   /* reposo  */
.neu-control::after  { box-shadow: var(--neu-inset);  opacity: 0; }   /* pulsado */
.neu-control:active:not(:disabled)::before { opacity: 0; }
.neu-control:active:not(:disabled)::after  { opacity: 1; }
.neu-control:focus-visible { box-shadow: var(--glow-active); }
.neu-control:disabled { cursor: not-allowed; color: var(--text-muted); opacity: .6; }
.neu-control:disabled::before { opacity: .4; }
.size-sm::before { box-shadow: var(--neu-raised-sm); }
```
Contenido interno con `position: relative; z-index: 1`.

---

## 11. Catálogo de componentes (comportamiento por estilo)

| Componente | Neumorphic | Retro JP | B&W |
|---|---|---|---|
| **Botón** (`default/accent/ghost`, `sm/md/lg`) | Raised → inset al pulsar. `accent` = texto `--text-accent`. `ghost` = transparente, hover `--surface-row-hover` | Cápsula, borde `--control-border`, fondo `--surface-elevated`, MAYÚSC. `accent` = bloque `--surface-contrast`, hover → `--brand-magenta` | Rectángulo afilado, transparente, mono bold MAYÚSC. Hover/active = **inversión** a `--surface-contrast`. Deshabilitado: borde discontinuo |
| **Icono-botón** (círculo) | Raised → inset. Activo: color acento + inset | Aro fino; activo = fondo `--surface-contrast` + icono acento + aro acento | Cuadrado con borde; hover/activo = inversión |
| **Panel** (`raised/inset/flat`, padding `none/sm/md/lg` = 0/12/24/32) | Fondo `--surface` + `--neu-raised/inset` | Fondo `--surface-elevated` + `--border-retro` (tarjeta bento) | Fondo `--surface-elevated` + borde 1 px, sin sombra |
| **Input** | Campo hundido (`--neu-inset`), foco = inset + glow | Plano, borde `--text-secondary`; foco = borde acento + glow | Rectangular, transparente, texto mono; foco = borde acento + glow |
| **Toggle** | Pista hundida, thumb elevado, punto de estado (acento / muted) | Mecánico bicolor; ON = `--surface-contrast` + thumb ámbar | Rectangular; ON = bloque invertido |
| **Slider** | Pista inset 8 px, relleno acento, thumb "ojo" con pupila acento | Pista píldora, thumb cápsula vertical 12×24 con aro acento | Riel de 2 px, thumb rectangular 8×22 |
| **Botón Play** (anillo de progreso) | Anillo SVG acento + botón central neumórfico; reproduciendo = icono acento | Anillo segmentado (dash `1.6 3.2`), núcleo `--surface-contrast`; reproduciendo = núcleo acento | Anillo 1 px + progreso 3 px, núcleo invertido |
| **Item de navegación** | Hover `--surface-row-hover`; activo `--surface-row-active` + texto `--brand-magenta-soft` bold | Borde 1.5 px; activo = bloque `--surface-contrast` + borde acento | MAYÚSC. xs bold; activo = bloque invertido |
| **Fila de lista** (44 px) | Plana. Hover `--surface-row-hover`; activa `--surface-row-active`; seleccionada = `outline: 1px solid var(--brand-magenta)` + offset −1 | ídem | ídem |
| **Toast** | `--neu-raised`, borde divider; progreso acento | Ficha `--surface-contrast`, sombra dura `3px 3px 0 shadow-hard` | Ficha invertida 1 px, mono MAYÚSC, barra de progreso 4 px |
| **Drawer** | `--surface` + `--neu-raised`, borde izquierdo divider | `--surface-elevated` + bordes nítidos | Borde 1 px, sin sombra |
| **Modal / overlay** | Backdrop `--surface-overlay`, panel raised | Panel bento con borde | Panel con borde 1 px |
| **StarIndicator** | Brillo magenta + pulso | Acento terracota sin resplandor | Estrella afilada monocroma, sin brillo |

Atributos accesibles obligatorios: `aria-label` en icono-botones, `role="switch"` + `aria-checked` en toggles, `role="slider"` + `aria-value*` + teclado (←/→/↑/↓, PageUp/PageDown ×10, Home/End) en sliders, `role="alert"` en toasts, `aria-pressed` en botones de conmutación.

---

## 12. Iconografía

- Set propio (`Icon.svelte`) con estética **Phosphor Regular**: `viewBox="0 0 256 256"`, `fill="none"`, `stroke="currentColor"`, `stroke-width="16"`, `stroke-linecap/linejoin="round"`, `aria-hidden="true"`. Los glifos "rellenos" (play, volumen) usan `fill="currentColor"` y `stroke="none"`.
- Tamaño por defecto 20 px; 14 px en cierres/chips; `0.38 × tamaño` dentro del botón Play.
- Color por herencia (`currentColor`); inactivo `--text-muted`, hover/activo `--brand-magenta`.
- No mezclar pesos (única excepción: la estrella de marca). Para una app nueva: reutilizar el componente `Icon` y ampliar su lista de nombres, o usar Phosphor *Regular* directamente.

---

## 13. Checklist para crear una app del ecosistema CX

1. **Copiar** `src/lib/styles/tokens.css` y `src/lib/styles/fonts/` tal cual (no editar valores; solo añadir tokens nuevos al final, con prefijo de la app, p. ej. `--app-*`).
2. **Instalar** `@fontsource/manrope`, `@fontsource/space-grotesk`, `@fontsource/jetbrains-mono` e importar los pesos listados en §8.
3. **Aplicar** `data-style`, `data-theme`, `data-contrast` en `<html>` (§2) y exponer en Ajustes: estilo (3), tema (2), alto contraste.
4. **Copiar** los componentes base: `NeuButton`, `NeuIconButton`, `NeuPanel`, `NeuInput`, `NeuToggle`, `NeuSlider`, `Toast`, `StarIndicator`, `Icon`. Con ellos ya se obtienen los tres estilos.
5. **Shell:** sidebar 220 px + contenido + barra inferior/superior, bordes `1px --divider`, scroll interno.
6. **Logo:** conservar el lenguaje (círculo neumórfico + estrella de 4 puntas + ojo + sonrisa). Para una app nueva, cambia el elemento central pero mantén la estrella magenta y el halo.
7. **Reglas duras** (copiar a `AGENTS.md`/`CLAUDE.md` de la app): solo `var(--token)`; no animar `box-shadow`; filas planas; glow solo en foco/estado principal; doble codificación de estado; números en mono tabulares; respeto a `prefers-reduced-motion`.
8. **Validar** cada estilo × polaridad × alto contraste con el test de contraste (`src/design-tokens.test.ts`: ≥ 4.5:1 texto, ≥ 3:1 controles) y con un test que prohíba `#`, `rgb(`, `hsl(` fuera de `tokens.css`.
9. **Pantalla `Showcase`:** mantener una vista que renderice todos los componentes en los 3 estilos para revisión visual rápida.

### Prompt breve para agentes (pegar en el contexto de una app nueva)

> Esta app pertenece al ecosistema CX. Sigue `DESIGN-SYSTEM.md`. Usa exclusivamente variables de `tokens.css` (cero hex/rgb/hsl). Soporta `data-style` (neumorphic / retro-jp / bw), `data-theme` (dark / light) y `data-contrast="high"`. Controles con relieve usan el patrón `::before` (raised) / `::after` (inset) y animan solo `opacity`. Filas planas. Un único acento `--brand-magenta`; texto de acento con `--text-accent`. Estados con doble codificación. Números en `--font-mono` tabulares. Iconos Phosphor Regular (stroke 16/256). UI en español.

---

## 14. Discrepancias conocidas (revisar antes de congelar)

| # | Dónde | Detalle | Decisión adoptada aquí |
|---|---|---|---|
| 1 | `design-tokens.md` §5 vs `tokens.css` | El contrato dice que `bw` usa Manrope; el CSS usa **Space Grotesk** | Gana el CSS: Space Grotesk |
| 2 | `design-tokens.md` §4.2 | `--radius-control` de `retro-jp` figura como "999px o 14px"; el CSS fija 999px | 999px |
| 3 | `design-tokens.md` §1 | Dice "borde sutil de `1px`" en alto contraste; en `retro-jp`/`bw` el CSS usa 2px | 1 px (neumórfico), 2 px (retro/bw) |
| 4 | `design-tokens.md` §6.1 | Menciona `--dur-med`, que no existe | Usar `--dur-normal` |
| 5 | Contrato vs `Icon.svelte` | Se pide "Phosphor Icons"; el set es propio con estilo Phosphor | Set propio, mismas reglas de trazo |
| 6 | `tokens.css` | `--brand-magenta` cambia de color en retro/bw (el nombre se conserva) | Mantener nombre; documentado en §2 |
| 7 | `Toast.svelte` | Usa `z-index: 1100` literal (= `--z-toast`) y `bottom: 84px` fijo (altura de la barra inferior + margen) | Preferir `var(--z-toast)` en apps nuevas |

Los contratos en `docs/contracts/*` están congelados: este archivo **no** los modifica; si se decide corregir alguna discrepancia, hay que pedir la actualización del contrato.
