# Ratios de Contraste WCAG 2.1 — CX Player

Medición automatizada de luminancia relativa según especificación WCAG 2.1 (§1.4.3 Contraste mínimo 4.5:1 para texto normal, §1.4.11 Contraste no textual 3:1 para componentes de interfaz de usuario).

## 1. Tema Oscuro (`data-theme="dark"`, por defecto)

Superficie base: `--surface` (`#1F1C24`)

| Elemento / Token | Color Hex | Luminancia Relativa | Ratio vs Superficie | Criterio WCAG 2.1 | Estado |
|---|---|---|---|---|---|
| `--text-primary` | `#ECE8F0` | 0.8143 | **13.90 : 1** | ≥ 4.5:1 (Texto normal) | Cumple (AAA) |
| `--text-secondary` | `#A7A1B0` | 0.3664 | **6.70 : 1** | ≥ 4.5:1 (Texto normal) | Cumple (AA) |
| `--text-accent` (`--brand-magenta-soft`) | `#D86BEB` | 0.3093 | **5.78 : 1** | ≥ 4.5:1 (Texto normal) | Cumple (AA) |
| `--brand-magenta` (UI / controles) | `#C42BDD` | 0.1852 | **3.79 : 1** | ≥ 3.0:1 (Componentes UI) | Cumple (UI) |

---

## 2. Tema Claro (`data-theme="light"`)

Superficie base: `--surface` (`#E3E2E7`)

| Elemento / Token | Color Hex | Luminancia Relativa | Ratio vs Superficie | Criterio WCAG 2.1 | Estado |
|---|---|---|---|---|---|
| `--text-primary` | `#1C1A21` | 0.0135 | **13.37 : 1** | ≥ 4.5:1 (Texto normal) | Cumple (AAA) |
| `--text-secondary` | `#5D5966` | 0.1018 | **5.28 : 1** | ≥ 4.5:1 (Texto normal) | Cumple (AA) |
| `--text-accent` (`--brand-magenta-ink`) | `#8E1BA3` | 0.0890 | **5.75 : 1** | ≥ 4.5:1 (Texto normal) | Cumple (AA) |
| `--brand-magenta` (UI / controles) | `#C42BDD` | 0.1852 | **3.44 : 1** | ≥ 3.0:1 (Componentes UI) | Cumple (UI) |

---

## 3. Retro JP Oscuro (`data-style="retro-jp"`, `data-theme="dark"`)

Superficie base: `--surface` (`#0D0D0F`). Verificado en `src/design-tokens.test.ts`.

| Par | Ratio | Criterio |
|---|---|---|
| `--text-primary` `#F7ECE6` / `--surface` | 16.73 : 1 | ≥ 4.5:1 |
| `--text-secondary` `#CAA07D` / `--surface` (y `--surface-elevated`) | 8.17 : 1 | ≥ 4.5:1 |
| `--text-muted` `#A69B8C` / `--surface` | 7.11 : 1 | ≥ 4.5:1 |
| `--text-accent` (`--brand-magenta-soft`) `#F0B85A` / `--surface` | 10.83 : 1 | ≥ 4.5:1 |
| `--brand-magenta` (UI) `#E27246` / `--surface` | 6.22 : 1 | ≥ 3.0:1 |
| `--text-on-contrast` `#0D0D0F` / `--surface-contrast` `#F7ECE6` | 16.73 : 1 | ≥ 4.5:1 |

---

## 4. Retro JP Claro (`data-style="retro-jp"`, `data-theme="light"`)

Superficie base: `--surface` (`#F7ECE6`).

| Par | Ratio | Criterio |
|---|---|---|
| `--text-primary` `#0D0D0F` / `--surface` | 16.73 : 1 | ≥ 4.5:1 |
| `--text-secondary` `#534942` / `--surface` (y `--surface-elevated`) | 7.54 : 1 | ≥ 4.5:1 |
| `--text-muted` `#6E645B` / `--surface` | 4.98 : 1 | ≥ 4.5:1 |
| `--text-accent` (`--brand-magenta-ink`) `#9E3712` / `--surface` | 6.01 : 1 | ≥ 4.5:1 |
| `--brand-magenta` (UI) `#C64D21` / `--surface` | 4.04 : 1 | ≥ 3.0:1 |
| `--text-on-contrast` `#F7ECE6` / `--surface-contrast` `#0D0D0F` | 16.73 : 1 | ≥ 4.5:1 |

---

## 5. Verificación de ausencia de colores literales
Todos los componentes Svelte, módulos TypeScript y hojas de estilo dentro de `src/` consumen exclusivamente tokens definidos en `src/lib/styles/tokens.css`. Cero ocurrencias de `#...`, `rgb()` o `hsl()` fuera de `tokens.css` y `assets/brand/logo.svg`.

## B&W (data-style='bw') - WCAG 2.1

Paleta 100 % acromática. Razones calculadas con la luminancia relativa WCAG 2.1 y verificadas en `src/design-tokens.test.ts`.

| Par | Oscuro | Claro | Requisito |
|---|---|---|---|
| `--text-primary` / `--surface` | #FFFFFF / #080808 = 20.03:1 | #0A0A0A / #F5F5F5 = 18.16:1 | AAA (> 11:1) |
| `--text-secondary` / `--surface` | #B8B8B8 / #080808 = 10.10:1 | #474747 / #F5F5F5 = 8.52:1 | AA (>= 4.5:1) |
| `--text-muted` / `--surface` | #8A8A8A / #080808 = 5.80:1 | #636363 / #F5F5F5 = 5.51:1 | AA (>= 4.5:1) |
| `--text-accent` / `--surface` | #FFFFFF = 20.03:1 | #0A0A0A = 18.16:1 | AA (>= 4.5:1) |
| `--brand-magenta` (UI) / `--surface` | #FFFFFF = 20.03:1 | #0A0A0A = 18.16:1 | UI (>= 3.0:1) |
| `--text-on-contrast` / `--surface-contrast` | #080808 / #FFFFFF = 20.03:1 | #F5F5F5 / #0A0A0A = 18.16:1 | AA (>= 4.5:1) |
