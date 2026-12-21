# CX Design Kit

Kit portable extraído de **CX Player** para que otras apps se vean parte del mismo ecosistema CX.
Svelte 5 (runes) · CSS puro con tokens · sin dependencia de Tauri.

```
cx-design-kit/
├─ DESIGN-SYSTEM.md        Especificación completa (leer primero)
├─ design-contrast.md      Ratios WCAG medidos
├─ AGENTS.template.md      Reglas para pegar en el AGENTS.md/CLAUDE.md de la app nueva
├─ preview.html            Vista rápida de tokens (abrir en el navegador, sin build)
├─ styles/
│  ├─ tokens.css           ÚNICA fuente de color/relieve/tipografía (3 estilos × 2 temas × contraste)
│  └─ fonts/               Jersey 25 (OFL) para el estilo retro-jp
├─ components/             Icon, NeuButton, NeuIconButton, NeuPanel, NeuInput, NeuToggle,
│                          NeuSlider, PlayButton, StarIndicator, Toast
├─ theme/                  CxThemeStore (runes + localStorage) y ThemeControls.svelte
├─ brand/                  logo.svg, logo-mark.png, logo-1024.png
├─ fonts.ts                Importa fuentes y tokens (una vez, al arrancar)
└─ index.ts                Barrel de exportaciones
```

## Instalación en una app nueva (Svelte 5 + Vite + TS)

1. **Copiar** la carpeta a `src/cx-design-kit/` (sin `preview.html` si no la quieres).
2. **Dependencias:**
   ```powershell
   pnpm add @fontsource/manrope @fontsource/space-grotesk @fontsource/jetbrains-mono
   ```
3. **Arranque** (`src/main.ts`):
   ```ts
   import './cx-design-kit/fonts';           // fuentes + tokens.css
   import { CxThemeStore } from './cx-design-kit';

   export const theme = new CxThemeStore('cx-miapp'); // prefijo único por app
   ```
   Esto escribe `data-style`, `data-theme` y `data-contrast` en `<html>`.
4. **Sin parpadeo al cargar** (opcional, en `<head>` de `index.html`, antes del bundle; usa el mismo prefijo):
   ```html
   <script>
     try {
       const s = JSON.parse(localStorage.getItem('cx-miapp:cx-theme') || '{}');
       const r = document.documentElement;
       r.setAttribute('data-style', s.style || 'neumorphic');
       r.setAttribute('data-theme', s.theme || 'dark');
       if (s.highContrast) r.setAttribute('data-contrast', 'high');
     } catch {}
   </script>
   ```
5. **Usar los componentes:**
   ```svelte
   <script lang="ts">
     import { NeuPanel, NeuButton, NeuInput, ThemeControls, StarIndicator } from './cx-design-kit';
     import { theme } from './main';
   </script>

   <NeuPanel><NeuInput placeholder="Buscar…" /><NeuButton variant="accent">Guardar</NeuButton></NeuPanel>
   <ThemeControls store={theme} />
   ```
6. **Reglas:** pegar `AGENTS.template.md` en el `AGENTS.md` de la app. Crear tests equivalentes a `src/design-tokens.test.ts` de CX Player (contraste ≥ 4.5:1 y cero hex fuera de `tokens.css`).

## Convenciones del kit
- **No editar** `tokens.css`. Los tokens propios de la app van en otro archivo con prefijo `--app-*`.
- Los componentes dependen solo de tokens y entre sí (`Icon`); no importan stores ni `@tauri-apps/*`.
- Para añadir iconos: ampliar `IconName` y la lista de `{#if}` de `Icon.svelte` (viewBox 256, trazo 16, redondeado).
- Si el kit evoluciona en CX Player, volver a copiar `styles/` y `components/` (el origen es `src/lib/styles` y `src/lib/components`).

## Pendiente conocido
- `fonts.ts` carga las 3 familias siempre. Una app que solo use `neumorphic` puede quitar Space Grotesk.
- Hay 7 discrepancias entre el contrato de CX Player y el CSS (ver §14 de `DESIGN-SYSTEM.md`); el kit sigue el CSS.
