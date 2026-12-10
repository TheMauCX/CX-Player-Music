import { describe, expect, it } from 'vitest';

import {
  DEFAULT_SETTINGS,
  IPC_EVENTS,
  METADATA_AUTOFILL_MIN_SCORE,
  listenMetadataProgress,
  trackMetadataSearch,
  tracksMetadataAutofill,
  type MetadataProgressEvent,
} from './lib/ipc';

describe('metadatos en línea (v5)', () => {
  it('el autocompletado al descargar viene desactivado y el evento tiene nombre de contrato', () => {
    expect(DEFAULT_SETTINGS.metadataAutoFetch).toBe(false);
    expect(IPC_EVENTS.METADATA_PROGRESS).toBe('metadata://progress');
    expect(METADATA_AUTOFILL_MIN_SCORE).toBe(0.8);
  });

  it('la búsqueda mock devuelve candidatos ordenados y respeta la búsqueda manual', async () => {
    const list = await trackMetadataSearch(1, 'Otra canción');
    expect(list.length).toBeGreaterThan(0);
    expect(list[0].title).toBe('Otra canción');
    for (let i = 1; i < list.length; i++) {
      expect(list[i - 1].score).toBeGreaterThanOrEqual(list[i].score);
    }
  });

  it('el autocompletado emite un progreso por pista', async () => {
    const events: MetadataProgressEvent[] = [];
    const unlisten = await listenMetadataProgress((e) => events.push(e));
    const result = await tracksMetadataAutofill([4, 5, 6], {
      overwrite: false,
      includeCover: true,
      writeToFile: false,
    });
    unlisten();
    expect(events.map((e) => e.done)).toEqual([1, 2, 3]);
    expect(events.every((e) => e.total === 3)).toBe(true);
    expect(result.updated + result.unchanged + result.notFound + result.failed).toBe(3);
  });
});
