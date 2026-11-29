import { describe, expect, it } from 'vitest';
import { coverSrc, fileStemFromPath } from './lib/ipc';
import { PlayerStore } from './lib/stores/player.svelte';

describe('fixes post-instalación v1.0', () => {
  it('fileStemFromPath devuelve el nombre sin carpeta ni extensión', () => {
    expect(fileStemFromPath(String.raw`C:\Música\CX\Emptiness Master.wav`)).toBe(
      'Emptiness Master',
    );
    expect(fileStemFromPath('/home/mau/Song.Final.mp3')).toBe('Song.Final');
    expect(fileStemFromPath('sin-extension')).toBe('sin-extension');
  });

  it('coverSrc devuelve null sin ruta y respeta URLs ya resolubles', () => {
    expect(coverSrc(null)).toBeNull();
    expect(coverSrc('')).toBeNull();
    expect(coverSrc('https://x.test/a.jpg')).toBe('https://x.test/a.jpg');
    expect(coverSrc('data:image/png;base64,AAA')).toBe('data:image/png;base64,AAA');
  });

  it('reconcileWithQueue actualiza la pista solo si se está reproduciendo', () => {
    const store = new PlayerStore();
    store.reconcileWithQueue(5);
    expect(store.currentTrackId).toBeNull();

    store.status = 'playing';
    store.reconcileWithQueue(5);
    expect(store.currentTrackId).toBe(5);

    store.reconcileWithQueue(null);
    expect(store.currentTrackId).toBe(5);
  });
});
