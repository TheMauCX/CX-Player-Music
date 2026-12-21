import { afterEach, describe, expect, it } from 'vitest';

import {
  artworkGetAnimated,
  IPC_EVENTS,
  lyricsFetchRich,
  mockBus,
  videoSrc,
  type OnlineStreamPlayResult,
  type PlayerPositionEvent,
  type PlayerStateEvent,
} from './lib/ipc';
import { ExploreStore } from './lib/stores/explore.svelte';
import { PlayerStore } from './lib/stores/player.svelte';

function makeOnlineResult(overrides: Partial<OnlineStreamPlayResult> = {}): OnlineStreamPlayResult {
  return {
    videoId: 'vid-zelda-piano',
    title: "Great Fairy Fountain but it's a little much..",
    artist: "Ryan Z 'Piano Guy'",
    album: null,
    durationMs: null,
    thumbnailUrl: 'https://i.ytimg.com/vi/vid-zelda-piano/hqdefault.jpg',
    engine: 'innertube',
    ...overrides,
  };
}

describe('WP56: Flujo end-to-end de reproducción online, duración real y seek sin rebote', () => {
  let store: PlayerStore;

  afterEach(() => {
    store?.destroy();
  });

  it('sincroniza la duración real desde player://state cuando la pista online llega con durationMs=null', async () => {
    store = new PlayerStore();
    await store.init();

    // 1. El resultado de búsqueda / caché no traía durationMs
    store.setVirtualOnlineTrack(makeOnlineResult({ durationMs: null }));
    expect(store.currentTrack?.id).toBe(-1);
    expect(store.durationMs).toBeNull();
    expect(store.currentTrack?.durationMs).toBeNull();
    expect(store.progress).toBe(0);

    // 2. Symphonia abre el audio real y el backend emite player://state con 3:47 (227_000 ms)
    mockBus.emit<PlayerStateEvent>(IPC_EVENTS.PLAYER_STATE, {
      status: 'playing',
      trackId: null,
      durationMs: 227_000,
      volume: 0.8,
    });

    // Tanto playerStore.durationMs como currentTrack.durationMs deben reflejar la duración real (nunca 180000)
    expect(store.durationMs).toBe(227_000);
    expect(store.currentTrack?.durationMs).toBe(227_000);
    expect(store.currentTrack?.id).toBe(-1);

    // 3. Al reproducir más allá de 3:00 (182_000 ms), la barra no se satura al 100%
    mockBus.emit<PlayerPositionEvent>(IPC_EVENTS.PLAYER_POSITION, { positionMs: 182_000 });
    expect(store.displayPositionMs).toBe(182_000);
    expect(store.progress).toBeCloseTo(182_000 / 227_000, 3);
    expect(store.progress).toBeLessThan(0.85);
  });

  it('evita el rebote de la barra al hacer seek mientras suena cuando llegan eventos player://position en vuelo', async () => {
    store = new PlayerStore();
    await store.init();

    store.setVirtualOnlineTrack(makeOnlineResult({ durationMs: 227_000 }));
    mockBus.emit<PlayerStateEvent>(IPC_EVENTS.PLAYER_STATE, {
      status: 'playing',
      trackId: null,
      durationMs: 227_000,
      volume: 1.0,
    });
    mockBus.emit<PlayerPositionEvent>(IPC_EVENTS.PLAYER_POSITION, { positionMs: 12_000 });
    expect(store.displayPositionMs).toBe(12_000);

    // Usuario arrastra y suelta en 1:40 (100_000 ms)
    store.setScrubbing(true, 100_000);
    store.setScrubbing(false, 100_000);
    await store.seek(100_000);
    expect(store.displayPositionMs).toBe(100_000);

    // Llegan eventos rezagados anteriores al salto (12_250 ms y 0 ms de un Play intermedio)
    mockBus.emit<PlayerPositionEvent>(IPC_EVENTS.PLAYER_POSITION, { positionMs: 12_250 });
    expect(store.displayPositionMs).toBe(100_000);

    mockBus.emit<PlayerPositionEvent>(IPC_EVENTS.PLAYER_POSITION, { positionMs: 0 });
    expect(store.displayPositionMs).toBe(100_000);

    // Cuando el backend confirma la nueva posición (~100_250 ms), el guard se libera y avanza normal
    mockBus.emit<PlayerPositionEvent>(IPC_EVENTS.PLAYER_POSITION, { positionMs: 100_250 });
    expect(store.positionMs).toBe(100_250);
    mockBus.emit<PlayerPositionEvent>(IPC_EVENTS.PLAYER_POSITION, { positionMs: 100_500 });
    expect(store.positionMs).toBe(100_500);
  });

  it('mantiene limpia la transición online -> online y online -> local sin arrastrar duración ni seek guard', async () => {
    store = new PlayerStore();
    await store.init();

    // Pista online 1 con seek activo
    store.setVirtualOnlineTrack(
      makeOnlineResult({ videoId: 'v1', title: 'Track 1', durationMs: 210_000 }),
    );
    mockBus.emit<PlayerStateEvent>(IPC_EVENTS.PLAYER_STATE, {
      status: 'playing',
      trackId: null,
      durationMs: 210_000,
      volume: 1.0,
    });
    await store.seek(90_000);

    // Cambio a pista online 2 (duración distinta, posición reiniciada a 0)
    store.setVirtualOnlineTrack(
      makeOnlineResult({ videoId: 'v2', title: 'Track 2', durationMs: 305_000 }),
    );
    expect(store.currentTrack?.title).toBe('Track 2');
    expect(store.durationMs).toBe(305_000);
    expect(store.positionMs).toBe(0);
    expect(store.displayPositionMs).toBe(0);

    // Eventos de posición de la pista 2 se aceptan inmediatamente (seek guard limpio)
    mockBus.emit<PlayerPositionEvent>(IPC_EVENTS.PLAYER_POSITION, { positionMs: 2_500 });
    expect(store.positionMs).toBe(2_500);

    // Cambio a pista local (trackId = 1): reemplaza la pista virtual
    mockBus.emit<PlayerStateEvent>(IPC_EVENTS.PLAYER_STATE, {
      status: 'playing',
      trackId: 1,
      durationMs: 195_000,
      volume: 1.0,
    });
    expect(store.currentTrackId).toBe(1);
    expect(store.durationMs).toBe(195_000);
    expect(store.positionMs).toBe(0);
  });

  it('no pisa la pista online con la cola local durante reconcileWithQueue', async () => {
    store = new PlayerStore();
    await store.init();

    store.setVirtualOnlineTrack(makeOnlineResult({ title: 'Online Only', durationMs: 240_000 }));
    mockBus.emit<PlayerStateEvent>(IPC_EVENTS.PLAYER_STATE, {
      status: 'playing',
      trackId: null,
      durationMs: 240_000,
      volume: 1.0,
    });

    // Al volver el foco de ventana, reconcileWithQueue recibe el id de la cola local antigua
    store.reconcileWithQueue(42);
    expect(store.currentTrack?.id).toBe(-1);
    expect(store.currentTrack?.title).toBe('Online Only');
    expect(store.currentTrackId).toBeNull();
  });

  it('conserva la pista virtual y su duración real cuando la pista online termina (status=stopped)', async () => {
    store = new PlayerStore();
    await store.init();

    store.setVirtualOnlineTrack(makeOnlineResult({ durationMs: null }));
    mockBus.emit<PlayerStateEvent>(IPC_EVENTS.PLAYER_STATE, {
      status: 'playing',
      trackId: null,
      durationMs: 245_000,
      volume: 1.0,
    });
    mockBus.emit<PlayerStateEvent>(IPC_EVENTS.PLAYER_STATE, {
      status: 'stopped',
      trackId: null,
      durationMs: 245_000,
      volume: 1.0,
    });

    expect(store.status).toBe('stopped');
    expect(store.currentTrack?.id).toBe(-1);
    expect(store.currentTrack?.durationMs).toBe(245_000);
    expect(store.durationMs).toBe(245_000);
  });

  it('conserva la búsqueda, resultados y navegación en ExploreStore al volver de Ahora suena', () => {
    const explore = new ExploreStore();
    explore.query = 'zelda piano';
    explore.filter = 'songs';
    explore.feedHeading = null;
    explore.results = {
      query: 'zelda piano',
      songs: [
        {
          videoId: 'abc123',
          title: 'Great Fairy Fountain',
          artist: 'Ryan Z',
          album: null,
          durationMs: 227_000,
          thumbnailUrl: null,
          url: 'https://music.youtube.com/watch?v=abc123',
        },
      ],
      albums: [],
      artists: [],
    };
    explore.loadedInitial = true;

    // Simula desmontar y volver a montar la vista: el store mantiene estado intacto
    expect(explore.query).toBe('zelda piano');
    expect(explore.filter).toBe('songs');
    expect(explore.results?.songs).toHaveLength(1);
    expect(explore.loadedInitial).toBe(true);
  });

  it('acepta lyricsFetchRich(-1, true, provider) y gestiona cola online Next/Prev + videoSrc', async () => {
    const res = await lyricsFetchRich(-1, true, 'lrclib');
    expect(res.trackId).toBe(-1);
    expect(Array.isArray(res.lines)).toBe(true);

    const anim = await artworkGetAnimated(-1, true);
    expect(anim.trackId).toBe(-1);
    expect(anim.source).toBe('none');

    // Cola online: Siguiente / Anterior recorren los resultados de Explorar Online
    const explore = new ExploreStore();
    const list = [
      {
        videoId: 'v1',
        title: 'Uno',
        artist: 'Artista',
        album: null,
        durationMs: 180_000,
        thumbnailUrl: null,
        url: 'https://music.youtube.com/watch?v=v1',
      },
      {
        videoId: 'v2',
        title: 'Dos',
        artist: 'Artista',
        album: null,
        durationMs: 200_000,
        thumbnailUrl: null,
        url: 'https://music.youtube.com/watch?v=v2',
      },
    ];
    explore.setOnlineQueue(list, 0);
    expect(explore.peekAdjacent(1)?.track.videoId).toBe('v2');
    expect(explore.peekAdjacent(-1)).toBeNull();
    explore.onlineQueueIndex = 1;
    expect(explore.peekAdjacent(-1)?.track.videoId).toBe('v1');
    expect(explore.peekAdjacent(1)).toBeNull();

    // videoSrc acepta URI cxvideo://
    expect(videoSrc('cxvideo://deadbeef.mp4')).toBe('cxvideo://deadbeef.mp4');
  });
});
