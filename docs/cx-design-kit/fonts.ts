/**
 * Importar UNA vez, al arrancar la app (p. ej. al inicio de main.ts), antes de montar la UI.
 * Requiere: pnpm add @fontsource/manrope @fontsource/space-grotesk @fontsource/jetbrains-mono
 * Jersey 25 (retro-jp) ya se declara con @font-face dentro de styles/tokens.css.
 */
import '@fontsource/manrope/400.css';
import '@fontsource/manrope/500.css';
import '@fontsource/manrope/700.css';
import '@fontsource/space-grotesk/400.css';
import '@fontsource/space-grotesk/500.css';
import '@fontsource/space-grotesk/700.css';
import '@fontsource/jetbrains-mono/400.css';
import '@fontsource/jetbrains-mono/500.css';
import './styles/tokens.css';
