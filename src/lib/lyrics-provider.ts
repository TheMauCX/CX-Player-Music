/**
 * Preferencia persistente del proveedor por defecto de letras enriquecidas.
 */

export type LyricsProviderId = 'auto' | 'lrclib' | 'better-lyrics' | 'lyricsplus' | 'lrcred';

export const LYRICS_PROVIDERS: ReadonlyArray<{ id: LyricsProviderId; label: string }> = [
  { id: 'auto', label: 'Automático' },
  { id: 'lrclib', label: 'LRCLIB' },
  { id: 'better-lyrics', label: 'Better Lyrics' },
  { id: 'lyricsplus', label: 'LyricsPlus' },
  { id: 'lrcred', label: 'lrc.red' },
];

const STORAGE_KEY = 'cx-preferred-lyrics-provider';

export function getPreferredLyricsProvider(): LyricsProviderId {
  try {
    if (typeof localStorage === 'undefined') return 'auto';
    const raw = localStorage.getItem(STORAGE_KEY);
    if (raw && LYRICS_PROVIDERS.some((p) => p.id === raw)) {
      return raw as LyricsProviderId;
    }
  } catch {
    // Entornos sin almacenamiento local
  }
  return 'auto';
}

export function setPreferredLyricsProvider(provider: LyricsProviderId): void {
  try {
    if (typeof localStorage === 'undefined') return;
    localStorage.setItem(STORAGE_KEY, provider);
  } catch {
    // Ignorar errores de cuota/permiso
  }
}
