# Reglas de diseño — app del ecosistema CX

> Copiar este bloque al `AGENTS.md` / `CLAUDE.md` de la app nueva. Referencia completa: `cx-design-kit/DESIGN-SYSTEM.md`.

## Diseño (NO romper)
- **Tokens:** usar solo `var(--token)` de `src/cx-design-kit/styles/tokens.css`. Prohibidos `#hex`, `rgb()` y `hsl()` fuera de ese archivo. No editar valores existentes; las nuevas variables de la app llevan prefijo `--app-*` y van en un CSS aparte.
- **Estilos:** la app soporta `data-style` (`neumorphic` · `retro-jp` · `bw`), `data-theme` (`dark` · `light`) y `data-contrast="high"` en `<html>`. Todo componente nuevo debe verse bien en los 3 estilos × 2 polaridades.
- **Semánticos:** paneles → `--surface-elevated`; estado activo/invertido → `--surface-contrast` + `--text-on-contrast`; borde de controles → `--control-border`; relieve → solo `--neu-raised`, `--neu-raised-sm`, `--neu-inset`, `--neu-flat`.
- **Acento:** único, `--brand-magenta`. Texto de acento con `--text-accent` (nunca `--brand-magenta` en texto).
- **Glow:** `--glow-active` solo en `:focus-visible` y en el indicador principal de actividad.
- **Sombras:** prohibido animar `box-shadow`. Controles con relieve: `::before` = raised, `::after` = inset, animar solo `opacity` (`--dur-press`).
- **Listas:** filas planas (`--neu-flat`), hover `--surface-row-hover`, activa `--surface-row-active`.
- **Estado:** doble codificación (color + icono/indicador); nunca solo sombra. En `bw` los avisos no se distinguen por color: llevar icono/borde.
- **Números:** tiempos, contadores e índices en `--font-mono` con `font-variant-numeric: tabular-nums`.
- **Iconos:** `Icon.svelte` (Phosphor Regular, stroke 16/256). No mezclar pesos.
- **Movimiento:** duraciones con `--dur-*`; respetar `prefers-reduced-motion`. En `bw` sin transiciones.
- **Idioma de la UI:** español.
- **Svelte 5:** solo runes (`$state`, `$derived`, `$effect`, `$props`).
