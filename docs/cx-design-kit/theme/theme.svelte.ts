/**
 * Tema del ecosistema CX: estilo (data-style), polaridad (data-theme) y contraste (data-contrast).
 * Sin dependencias de Tauri ni de stores de CX Player. Persistencia en localStorage.
 */

export type CxStyle = 'neumorphic' | 'retro-jp' | 'bw';
export type CxTheme = 'dark' | 'light';

export const CX_STYLES: readonly CxStyle[] = ['neumorphic', 'retro-jp', 'bw'];
export const CX_STYLE_LABELS: Record<CxStyle, string> = {
  neumorphic: 'Neumorfismo',
  'retro-jp': 'Retro JP',
  bw: 'B&W',
};

interface Persisted {
  style: CxStyle;
  theme: CxTheme;
  highContrast: boolean;
}

const DEFAULTS: Persisted = { style: 'neumorphic', theme: 'dark', highContrast: false };

function read(storageKey: string): Persisted {
  try {
    const raw = typeof localStorage === 'undefined' ? null : localStorage.getItem(storageKey);
    if (!raw) return { ...DEFAULTS };
    const parsed = JSON.parse(raw) as Partial<Persisted>;
    return {
      style: CX_STYLES.includes(parsed.style as CxStyle) ? (parsed.style as CxStyle) : DEFAULTS.style,
      theme: parsed.theme === 'light' ? 'light' : 'dark',
      highContrast: parsed.highContrast === true,
    };
  } catch {
    return { ...DEFAULTS };
  }
}

export class CxThemeStore {
  style = $state<CxStyle>(DEFAULTS.style);
  theme = $state<CxTheme>(DEFAULTS.theme);
  highContrast = $state(false);

  readonly #storageKey: string;

  /** @param appId prefijo único por app (p. ej. 'cx-notes') para no pisar el tema de otras apps. */
  constructor(appId: string) {
    this.#storageKey = `${appId}:cx-theme`;
    const saved = read(this.#storageKey);
    this.style = saved.style;
    this.theme = saved.theme;
    this.highContrast = saved.highContrast;
    this.apply();
  }

  setStyle(style: CxStyle): void {
    this.style = style;
    this.commit();
  }

  setTheme(theme: CxTheme): void {
    this.theme = theme;
    this.commit();
  }

  toggleTheme(): void {
    this.setTheme(this.theme === 'dark' ? 'light' : 'dark');
  }

  setHighContrast(on: boolean): void {
    this.highContrast = on;
    this.commit();
  }

  /** Escribe los atributos en <html>. Es lo único que los tokens necesitan. */
  apply(): void {
    if (typeof document === 'undefined') return;
    const root = document.documentElement;
    root.setAttribute('data-style', this.style);
    root.setAttribute('data-theme', this.theme);
    if (this.highContrast) root.setAttribute('data-contrast', 'high');
    else root.removeAttribute('data-contrast');
  }

  private commit(): void {
    this.apply();
    try {
      localStorage.setItem(
        this.#storageKey,
        JSON.stringify({
          style: this.style,
          theme: this.theme,
          highContrast: this.highContrast,
        } satisfies Persisted),
      );
    } catch {
      // Almacenamiento no disponible: el tema sigue aplicado en memoria.
    }
  }
}
