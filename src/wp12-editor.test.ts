import { describe, expect, it } from 'vitest';

import {
  detectLinkPlatform,
  openExternalUrl,
  trackGet,
  trackSetCover,
  trackSetLinks,
  trackUpdate,
} from './lib/ipc';

describe('WP12: Editor de metadatos, links por dominio, portada y apertura de URLs', () => {
  describe('detectLinkPlatform', () => {
    it('detects youtube URLs accurately', () => {
      expect(detectLinkPlatform('https://www.youtube.com/watch?v=dQw4w9WgXcQ')).toBe('youtube');
      expect(detectLinkPlatform('http://youtube.com/watch?v=abc')).toBe('youtube');
      expect(detectLinkPlatform('https://youtu.be/dQw4w9WgXcQ')).toBe('youtube');
      expect(detectLinkPlatform('https://music.youtube.com/watch?v=123')).toBe('youtube');
    });

    it('detects soundcloud URLs accurately', () => {
      expect(detectLinkPlatform('https://soundcloud.com/maucx/track-name')).toBe('soundcloud');
      expect(detectLinkPlatform('http://www.soundcloud.com/artist')).toBe('soundcloud');
    });

    it('detects bandcamp URLs accurately', () => {
      expect(detectLinkPlatform('https://maucx.bandcamp.com/track/synth-wave')).toBe('bandcamp');
      expect(detectLinkPlatform('https://bandcamp.com/tag/electronic')).toBe('bandcamp');
    });

    it('detects spotify URLs accurately', () => {
      expect(detectLinkPlatform('https://open.spotify.com/track/4cOdK2wGLETKBW3PvgPWqT')).toBe(
        'spotify',
      );
      expect(detectLinkPlatform('https://open.spotify.com/album/3RQQmkQEvNCY4prGKE6oc5')).toBe(
        'spotify',
      );
    });

    it('classifies other domains as "other"', () => {
      expect(detectLinkPlatform('https://maucx.com/music')).toBe('other');
      expect(detectLinkPlatform('https://github.com/mau-cx/cx-player')).toBe('other');
      expect(detectLinkPlatform('https://instagram.com/maucx')).toBe('other');
    });

    it('handles malformed or non-http strings gracefully as "other"', () => {
      expect(detectLinkPlatform('not-a-url')).toBe('other');
      expect(detectLinkPlatform('')).toBe('other');
    });
  });

  describe('openExternalUrl', () => {
    it('rejects disallowed schemes such as javascript:, file:, data:, mailto:', async () => {
      await expect(openExternalUrl('javascript:alert(1)')).rejects.toThrow(
        /La URL debe comenzar por https:\/\/ o http:\/\//,
      );
      await expect(openExternalUrl('file:///C:/Windows/System32')).rejects.toThrow(
        /La URL debe comenzar por https:\/\/ o http:\/\//,
      );
      await expect(openExternalUrl('data:text/html,test')).rejects.toThrow(
        /La URL debe comenzar por https:\/\/ o http:\/\//,
      );
      await expect(openExternalUrl('mailto:test@example.com')).rejects.toThrow(
        /La URL debe comenzar por https:\/\/ o http:\/\//,
      );
      await expect(openExternalUrl('not-a-valid-url')).rejects.toThrow(
        /La URL debe comenzar por https:\/\/ o http:\/\//,
      );
    });

    it('accepts valid http and https URLs', async () => {
      await expect(openExternalUrl('https://maucx.com')).resolves.toBeUndefined();
      await expect(openExternalUrl('http://example.com/audio')).resolves.toBeUndefined();
    });
  });

  describe('track metadata, cover and links IPC operations', () => {
    it('reads track detail and updates tags with write_to_file flag', async () => {
      const detail = await trackGet(1);
      expect(detail).toBeDefined();
      expect(detail.id).toBe(1);

      const updated = await trackUpdate(
        1,
        {
          title: 'Updated Title Test',
          artist: 'MauCX Updated',
          album: 'Future Dreams Deluxe',
          year: 2026,
          genre: 'Synthwave',
        },
        false,
      );

      expect(updated.title).toBe('Updated Title Test');
      expect(updated.artist).toBe('MauCX Updated');
      expect(updated.album).toBe('Future Dreams Deluxe');
      expect(updated.year).toBe(2026);
      expect(updated.genre).toBe('Synthwave');
    });

    it('sets external links with platform categorization and write_to_file', async () => {
      const newLinks = [
        { platform: 'youtube' as const, url: 'https://youtube.com/watch?v=demo' },
        { platform: 'bandcamp' as const, url: 'https://maucx.bandcamp.com/album/demo' },
      ];

      const updated = await trackSetLinks(1, newLinks, false);
      expect(updated.links).toHaveLength(2);
      expect(updated.links[0].platform).toBe('youtube');
      expect(updated.links[0].url).toBe('https://youtube.com/watch?v=demo');
      expect(updated.links[1].platform).toBe('bandcamp');
    });

    it('updates track cover image with base64 data and write_to_file', async () => {
      const sampleBase64 =
        'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==';

      const updated = await trackSetCover(1, {
        imageBytesB64: sampleBase64,
        writeToFile: false,
      });

      expect(updated.id).toBe(1);
      expect(updated.artworkPath).toBeDefined();
    });
  });
});
