# Contrato Congelado: Sistema de Diseño y Tokens (`design-tokens.md`)

> **Estado:** AMPLIADO EN FASE 4 (WP31 — Multi-Estilo: `neumorphic` + `retro-jp` + `bw`). Ningún componente o vista fuera de `src/lib/styles/tokens.css` puede contener colores hexadecimales (`#...`), `rgb()` ni `hsl()` literales.

---

## 1. Selectores de estilo, tema y accesibilidad en `<html>`

- **Estilo visual (`data-style`):**
  - **Neumorfismo CX (por defecto):** `<html data-style="neumorphic">` (o ausencia de atributo `data-style`).
  - **Retro-Futurismo Japonés (`retro-jp`):** `<html data-style="retro-jp">`.
  - **Editorial Brutalista Monocromo (`B&W`, `bw`):** `<html data-style="bw">`.
- **Polaridad (`data-theme`) dentro de cada estilo:**
  - **Tema oscuro (por defecto):** `<html data-theme="dark">` (o ausencia de atributo `:root`).
  - **Tema claro:** `<html data-theme="light">`.
- **Contraste reforzado:** `<html data-contrast="high">` añade borde sutil de `1px solid var(--border-contrast)` en paneles, inputs y controles interactivos.
- **Movimiento reducido:** `@media (prefers-reduced-motion: reduce)` desactiva barridos y destellos y reduce duraciones de transición a `0ms`.

---

## 2. Tokens CSS obligatorios (`src/lib/styles/tokens.css`)

### 2.1 Marca (invariantes entre temas)

| Variable CSS | Valor | Uso |
|---|---|---|
| `--brand-magenta` | `#C42BDD` | Acento único (estrella 4 puntas, iconos activos, progreso, foco) |
| `--brand-magenta-glow` | `rgba(196, 43, 221, 0.45)` | Resplandor del elemento activo (`--glow-active`) |
| `--brand-magenta-subtle` | `rgba(196, 43, 221, 0.12)` | Tintado sutil de fondo en estado seleccionado |
| `--brand-magenta-ink` | `#8E1BA3` | Texto de acento en tema claro (contraste ≥ 4.5:1 sobre `#E3E2E7`) |
| `--brand-magenta-soft` | `#D86BEB` | Texto de acento en tema oscuro (contraste ≥ 4.5:1 sobre `#1F1C24`) |
| `--brand-void` | `#0E0614` | Violeta oscuro de ilustración (splash y halo MauCX en "Ahora suena") |
| `--brand-halo` | `rgba(196, 43, 221, 0.22)` | Halo radial exclusivo cuando `artist` coincide con `MauCX` |
| `--brand-ink` | `#161616` | Trazo oscuro del logo |
| `--brand-paper` | `#F5F5F5` | Trazo claro del logo |

### 2.2 Superficies y texto por tema

| Variable CSS | Tema oscuro (`data-theme="dark"`, defecto) | Tema claro (`data-theme="light"`) | Uso |
|---|---|---|---|
| `--surface` | `#1F1C24` | `#E3E2E7` | Fondo base y superficie de controles neumórficos (MISMO color) |
| `--surface-row-hover` | `#27232D` | `#DAD9DF` | Hover plano (±3 % luminosidad) para filas de listas |
| `--surface-row-active` | `#2B2533` | `#D5D2DD` | Fila activa / pista sonando |
| `--surface-overlay` | `rgba(19, 17, 22, 0.72)` | `rgba(28, 26, 33, 0.42)` | Backdrop de modales / drawers |
| `--shadow-light` | `#2B2731` | `#FFFFFF` | Sombra superior-izquierda neumórfica |
| `--shadow-dark` | `#131116` | `#B8B6C0` | Sombra inferior-derecha neumórfica |
| `--text-primary` | `#ECE8F0` | `#1C1A21` | Texto principal (contraste > 11:1) |
| `--text-secondary` | `#A7A1B0` | `#5D5966` | Texto secundario / metadatos (contraste ≥ 4.5:1) |
| `--text-muted` | `#76707F` | `#86828F` | Solo texto grande (≥ 18px bold) o controles deshabilitados |
| `--text-accent` | `var(--brand-magenta-soft)` | `var(--brand-magenta-ink)` | Texto coloreado accesible (≥ 4.5:1) |
| `--divider` | `rgba(236, 232, 240, 0.06)` | `rgba(28, 26, 33, 0.08)` | Líneas divisorias sutiles |
| `--border-contrast` | `rgba(236, 232, 240, 0.24)` | `rgba(28, 26, 33, 0.22)` | Borde de 1 px en modo `data-contrast="high"` |
| `--status-danger` | `#F06A7A` | `#B82538` | Mensajes de error / pista no disponible |
| `--status-warning` | `#F0B45A` | `#945B00` | Avisos (ej. escritura en unidad Google Drive) |

### 2.3 Elevaciones neumórficas (SOLO 3 niveles permitidos)

```css
--neu-distance: 6px;
--neu-blur: 14px;

--neu-raised:
  calc(var(--neu-distance) * -1) calc(var(--neu-distance) * -1) var(--neu-blur) var(--shadow-light),
  var(--neu-distance) var(--neu-distance) var(--neu-blur) var(--shadow-dark);

--neu-raised-sm:
  -3px -3px 7px var(--shadow-light),
  3px 3px 7px var(--shadow-dark);

--neu-inset:
  inset -4px -4px 9px var(--shadow-light),
  inset 4px 4px 9px var(--shadow-dark);

--neu-flat: none;

--glow-active:
  0 0 0 1px var(--brand-magenta),
  0 0 16px var(--brand-magenta-glow);
```

### 2.4 Geometría, tipografía, espaciado y movimiento

```css
/* Radios */
--radius-sm: 8px;
--radius-control: 12px;
--radius-panel: 20px;
--radius-round: 50%;

/* Tipografía */
--font-sans: 'Manrope', system-ui, -apple-system, 'Segoe UI', sans-serif;
--font-mono: 'JetBrains Mono', ui-monospace, 'Cascadia Mono', monospace;

--fs-xs: 12px;
--fs-sm: 13px;
--fs-md: 15px;
--fs-lg: 18px;
--fs-xl: 24px;
--fs-2xl: 32px;

--fw-regular: 400;
--fw-medium: 500;
--fw-bold: 700;

/* Escala de espaciado */
--space-1: 4px;
--space-2: 8px;
--space-3: 12px;
--space-4: 16px;
--space-5: 24px;
--space-6: 32px;
--space-7: 48px;

/* Movimiento */
--ease-out: cubic-bezier(0.2, 0.8, 0.2, 1);
--dur-press: 90ms;
--dur-fast: 140ms;
--dur-normal: 220ms;
```

---

## 3. Reglas inquebrantables de implementación UI

1. **Prohibido animar `box-shadow`:** los botones neumórficos que transicionan entre `raised` e `inset` deben usar pseudo-elementos (`::before` para `raised`, `::after` para `inset`) y animar únicamente `opacity` (`--dur-press: 90ms`).
2. **Filas de lista planas (`--neu-flat`):** jamás aplicar sombras a filas de pistas. Usar `--surface-row-hover` en hover y `--surface-row-active` + `StarIndicator` en la pista activa.
3. **Un único glow magenta activo:** `--glow-active` se reserva al foco de teclado (`:focus-visible`) y al indicador principal de reproducción.
4. **Doble codificación de estado:** ningún estado activo/seleccionado depende solo de sombra; debe acompañarse de cambio de icono, color (`--text-accent` / `--brand-magenta`) o indicador explícito.
5. **Números tabulares:** duraciones, tiempos (`1:12 / 3:42`), contadores e índices usan `--font-mono` con `font-variant-numeric: tabular-nums`.
6. **Iconografía:** únicamente **Phosphor Icons** peso *regular* (sin mezclar pesos salvo el icono de estrella de marca `StarIndicator`).

---

## 4. Sistema Visual Secundario: Retro-Futurismo Japonés (`data-style="retro-jp"`)

El estilo `retro-jp` transforma integralmente la identidad neumórfica en una **consola retro-espacial japonesa / bento modular de alto contraste**: sin sombras difusas blandas, con bloques sólidos bicolores (obsidiana `#0D0D0F` ↔ crema cálido `#F7ECE6`), bordes arquitectónicos nítidos, cápsulas/píldoras y diales circulares segmentados.

### 4.1 Paleta y tokens WCAG 2.1 (`retro-jp`)

| Variable CSS | Retro JP Oscuro (`[data-style='retro-jp']`, `[data-theme='dark']`) | Retro JP Claro (`[data-style='retro-jp'][data-theme='light']`) | Uso |
|---|---|---|---|
| `--surface` | `#0D0D0F` | `#F7ECE6` | Fondo base principal |
| `--surface-elevated` | `#171415` | `#EDE0D8` | Superficie secundaria de paneles/cabeceras |
| `--surface-contrast` | `#F7ECE6` | `#0D0D0F` | Bloques/tarjetas de contraste invertido (bento retro) |
| `--text-on-contrast` | `#0D0D0F` | `#F7ECE6` | Texto dentro de `--surface-contrast` (contraste 16.73:1) |
| `--surface-row-hover` | `#1C181A` | `#E8D8CE` | Hover plano de filas de listas |
| `--surface-row-active` | `#261F1C` | `#E0CBB9` | Fila activa / pista sonando |
| `--surface-overlay` | `rgba(13, 13, 15, 0.84)` | `rgba(13, 13, 15, 0.56)` | Backdrop de modales / drawers |
| `--text-primary` | `#F7ECE6` | `#0D0D0F` | Texto principal (contraste 16.73:1) |
| `--text-secondary` | `#CAA07D` | `#534942` | Texto secundario / metadatos (8.17:1 / 7.54:1) |
| `--text-muted` | `#A69B8C` | `#6E645B` | Texto técnico atenuado / deshabilitado (7.11:1 / 4.98:1) |
| `--brand-magenta` *(acento UI)* | `#E27246` | `#C64D21` | Acento naranja terracota en progreso, foco y visualizador (6.22:1 / 4.04:1) |
| `--brand-magenta-glow` | `rgba(226, 114, 70, 0.42)` | `rgba(198, 77, 33, 0.35)` | Resplandor técnico del acento |
| `--brand-magenta-subtle` | `rgba(226, 114, 70, 0.16)` | `rgba(198, 77, 33, 0.14)` | Tintado sutil seleccionado |
| `--brand-magenta-ink` | `#9E3712` | `#9E3712` | Acento texto en modo claro (6.01:1) |
| `--brand-magenta-soft` | `#F0B85A` | `#9E3712` | Acento texto ámbar/terracota (10.83:1 / 6.01:1) |
| `--text-accent` | `var(--brand-magenta-soft)` | `var(--brand-magenta-ink)` | Texto acentuado accesible |
| `--retro-cream` | `#F7ECE6` | `#F7ECE6` | Cápsula crema cálido |
| `--retro-champagne` | `#CAA07D` | `#CAA07D` | Cápsula champán / arena |
| `--retro-amber` | `#F0B85A` | `#D69830` | Indicador ámbar solar |
| `--retro-coral` | `#EF5462` | `#B92738` | Indicador / alerta rojo coral |
| `--retro-taupe` | `#A69B8C` | `#7E7469` | Módulo topo / inactivo técnico |
| `--divider` | `rgba(202, 160, 125, 0.24)` | `rgba(13, 13, 15, 0.18)` | Líneas divisorias arquitectónicas |
| `--border-contrast` | `rgba(247, 236, 230, 0.55)` | `rgba(13, 13, 15, 0.52)` | Borde reforzado en alto contraste |
| `--status-danger` | `#EF5462` | `#B92738` | Mensajes de error / alerta |
| `--status-warning` | `#F0B85A` | `#8F5700` | Avisos técnicos |

### 4.2 Geometría y relieve en `retro-jp` (sin sombras blandas neumórficas)

En `:root` (estilo `neumorphic`), `--surface-elevated` equivale a `var(--surface)`, `--surface-contrast` equivale a `var(--surface)`, `--text-on-contrast` equivale a `var(--text-primary)` y `--control-border` equivale a `1px solid transparent`.

En `[data-style='retro-jp']`:
- `--neu-raised`: `0 0 0 1.5px var(--divider), 3px 3px 0 0 var(--shadow-hard)` (borde nítido + desplazamiento sólido duro, nunca difuso).
- `--neu-raised-sm`: `0 0 0 1.5px var(--divider), 2px 2px 0 0 var(--shadow-hard)`.
- `--neu-inset`: `inset 0 0 0 1.5px var(--text-secondary)` (contorno técnico nítido, sin sombra interior blanda).
- `--glow-active`: `0 0 0 2px var(--brand-magenta)`.
- `--radius-sm`: `6px`, `--radius-control`: `999px` (píldoras para botones/badges) o `14px` según el componente, `--radius-panel`: `18px`.
- Los componentes base y las vistas pueden aplicar variantes de diseño específicas bajo `:global([data-style='retro-jp'])` (manteniendo cero hex/rgb literales fuera de `src/lib/styles/tokens.css`, sin animar `box-shadow`, y preservando intacto el estilo `neumorphic`).

---

## 5. Sistema Visual Terciario: Editorial Brutalista Monocromo (`B&W` — `data-style="bw"`)

El estilo `bw` (**B&W**) adopta una estética **Acid Graphics / Brutalismo Editorial Monocromo** 100 % acromática: rejilla wireframe suiza de `1px`, esquinas afiladas (`0px–2px`), tipografía cinética de alto contraste (`Manrope` bold + `JetBrains Mono`), inversión binaria instantánea (blanco ↔ negro) en estados hover/activos, glifos `//` y `>>`, y visualizador de ondas espectrales monocromas en crestas (*ridgeline*).

### 5.1 Paleta y tokens WCAG 2.1 (`bw`)

| Variable CSS | B&W Oscuro (`[data-style='bw']`, `[data-theme='dark']`) | B&W Claro (`[data-style='bw'][data-theme='light']`) | Uso |
|---|---|---|---|
| `--surface` | `#080808` | `#F5F5F5` | Fondo base principal |
| `--surface-elevated` | `#111111` | `#EAEAEA` | Superficie secundaria de paneles/cabeceras |
| `--surface-contrast` | `#FFFFFF` | `#0A0A0A` | Bloques/controles de inversión binaria pura |
| `--text-on-contrast` | `#080808` | `#F5F5F5` | Texto dentro de `--surface-contrast` (20.03:1 / 18.16:1) |
| `--surface-row-hover` | `#161616` | `#E4E4E4` | Hover plano de filas de listas |
| `--surface-row-active` | `#1F1F1F` | `#DADADA` | Fila activa / pista sonando |
| `--surface-overlay` | `rgba(8, 8, 8, 0.88)` | `rgba(10, 10, 10, 0.62)` | Backdrop de modales / drawers |
| `--text-primary` | `#FFFFFF` | `#0A0A0A` | Texto principal (20.03:1 / 18.16:1) |
| `--text-secondary` | `#B8B8B8` | `#474747` | Texto secundario / metadatos (10.10:1 / 8.52:1) |
| `--text-muted` | `#8A8A8A` | `#636363` | Texto técnico atenuado / deshabilitado (5.80:1 / 5.51:1) |
| `--brand-magenta` *(acento UI monocromo)* | `#FFFFFF` | `#0A0A0A` | Acento puro en progreso, foco y visualizador (20.03:1 / 18.16:1) |
| `--brand-magenta-glow` | `rgba(255, 255, 255, 0.34)` | `rgba(10, 10, 10, 0.24)` | Resplandor monocromo sutil |
| `--brand-magenta-subtle` | `rgba(255, 255, 255, 0.12)` | `rgba(10, 10, 10, 0.08)` | Tintado sutil seleccionado |
| `--brand-magenta-ink` | `#0A0A0A` | `#0A0A0A` | Acento texto claro (18.16:1) |
| `--brand-magenta-soft` | `#FFFFFF` | `#0A0A0A` | Acento texto oscuro (20.03:1 / 18.16:1) |
| `--text-accent` | `var(--brand-magenta-soft)` | `var(--brand-magenta-ink)` | Texto acentuado accesible |
| `--divider` | `rgba(255, 255, 255, 0.22)` | `rgba(10, 10, 10, 0.22)` | Líneas wireframe de rejilla `1px` |
| `--border-contrast` | `#FFFFFF` | `#0A0A0A` | Borde reforzado en alto contraste |
| `--shadow-hard` | `#FFFFFF` | `#0A0A0A` | Desplazamiento gráfico duro de 2px opcional |
| `--status-danger` | `#FFFFFF` | `#0A0A0A` | Avisos críticos en monocromo con borde/icono explícito |
| `--status-warning` | `#D4D4D4` | `#2E2E2E` | Avisos secundarios monocromos |

### 5.2 Geometría y reglas en `bw` (wireframe afilado + inversión binaria)

En `[data-style='bw']`:
- `--neu-raised`: `0 0 0 1px var(--divider)` (marco wireframe limpio de 1px, cero sombra difusa).
- `--neu-raised-sm`: `0 0 0 1px var(--divider)`.
- `--neu-inset`: `inset 0 0 0 1px var(--text-secondary)` (contorno técnico nítido).
- `--glow-active`: `0 0 0 2px var(--brand-magenta)`.
- `--radius-sm`: `0px`, `--radius-control`: `2px`, `--radius-panel`: `0px`, `--radius-round`: `50%`.
- `--font-display`: `var(--font-sans)` (Manrope bold/tight-tracking editorial suizo).
- Todas las variaciones estructurales de `bw` usan `:global([data-style='bw'])`, respetan cero hex/rgb/hsl literales fuera de `src/lib/styles/tokens.css`, prohíben animar `box-shadow` y mantienen intactos `neumorphic` y `retro-jp`.

## 6. Colores dinámicos y moodbar (v3, Fase 7 — WP39)

### 6.1 Acento dinámico desde la portada (`Settings.dynamicColors`)
- Fuente: `TrackRow.dominantColor` (hex calculado en Rust al procesar la portada). Es un **dato**, no un literal de estilo: el único punto donde se convierte en CSS es `src/lib/stores/` (o una acción de `src/lib/actions/`), que fija en `<html>` la variable `--dyn-accent-source` mediante `style.setProperty`.
- `tokens.css` define, por estilo y polaridad, el token derivado que usan los componentes:
  - `--dyn-accent`: `color-mix(in oklch, var(--dyn-accent-source, var(--brand-magenta)) <peso>%, var(--brand-magenta))`, con el peso y la luminosidad acotados para mantener contraste WCAG 2.1 AA (≥ 4.5:1 en texto y ≥ 3:1 en controles) sobre `--surface` en cada tema.
  - `--dyn-accent-soft`: variante para fondos y halos (≤ 24 % de opacidad mediante `color-mix` con `transparent`).
- En `[data-style='bw']` y en alto contraste, `--dyn-accent` **= `--brand-magenta` del propio estilo** (el acento dinámico se ignora para conservar la paleta acromática y el contraste).
- Con `dynamicColors: false` o sin `dominantColor`, `--dyn-accent-source` se elimina y `--dyn-accent` cae al acento de marca.
- Solo cambian `color`, `background-color`, `border-color` y `fill`. Las transiciones de color duran `--dur-med` y se desactivan con `prefers-reduced-motion` / `data-reduced-motion`. Se mantiene la prohibición de animar `box-shadow`.

### 6.2 Moodbar (`MoodbarData`, `Settings.showMoodbar`)
- Se dibuja en `<canvas>` leyendo los colores con `getComputedStyle` de tres tokens nuevos por estilo y polaridad: `--mood-low`, `--mood-mid` y `--mood-high`. Cada segmento mezcla los tres según su energía `[graves, medios, agudos]`.
- En `bw` los tres tokens son grises de la escala §5.1; en `retro-jp` se toman de la paleta §4.1.
- Ningún componente define colores propios para la moodbar: solo lee los tokens.
