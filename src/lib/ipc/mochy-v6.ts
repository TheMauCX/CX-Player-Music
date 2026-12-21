/**
 * Wrappers IPC v6 (Híbrido Mochy): letras enriquecidas palabra por palabra,
 * portadas animadas y Explorar Online (InnerTube + yt-dlp).
 */

import { convertFileSrc, invoke } from '@tauri-apps/api/core';
import { isTauri } from './client';
import type {
  AnimatedCoverResult,
  DownloadItem,
  OnlineSearchResult,
  OnlineStreamEngine,
  OnlineStreamPlayResult,
  OnlineTrack,
  RichLyricsData,
} from './types';

/** Convierte una ruta/URI `cxvideo://` de portada animada o videoclip en URL reproducible por WebView2. */
export function videoSrc(path: string | null | undefined): string | null {
  if (!path) return null;
  if (/^(https?:|data:|blob:|asset:)/i.test(path)) return path;
  if (!isTauri()) return path;
  if (path.startsWith('cxvideo://')) {
    const token = path.slice('cxvideo://'.length);
    return convertFileSrc(token, 'cxvideo');
  }
  return convertFileSrc(path);
}

export async function lyricsFetchRich(
  id: number,
  fetchOnline = false,
  provider?: string | null,
): Promise<RichLyricsData> {
  if (!isTauri()) {
    return {
      trackId: id,
      provider: 'none',
      wordSynced: false,
      lines: [],
      plainText: null,
    };
  }
  return invoke<RichLyricsData>('lyrics_fetch_rich', {
    id,
    fetchOnline,
    provider: provider ?? null,
  });
}

export async function artworkGetAnimated(
  id: number,
  fetchOnline = false,
): Promise<AnimatedCoverResult> {
  if (!isTauri()) {
    return {
      trackId: id,
      source: 'none',
      videoPath: null,
      mime: null,
    };
  }
  return invoke<AnimatedCoverResult>('artwork_get_animated', { id, fetchOnline });
}

export async function onlineSearch(
  query: string,
  filter: 'all' | 'songs' | 'albums' | 'artists' | 'explore' | 'suggest' | null = 'all',
): Promise<OnlineSearchResult> {
  if (!isTauri()) {
    return { query, songs: [], albums: [], artists: [] };
  }
  return invoke<OnlineSearchResult>('online_search', { query, filter });
}

export async function onlineGetArtist(browseId: string): Promise<OnlineSearchResult> {
  if (!isTauri()) {
    return { query: browseId, songs: [], albums: [], artists: [] };
  }
  return invoke<OnlineSearchResult>('online_get_artist', { browseId });
}

export async function onlineGetAlbum(browseId: string): Promise<OnlineTrack[]> {
  if (!isTauri()) {
    return [];
  }
  return invoke<OnlineTrack[]>('online_get_album', { browseId });
}

export async function onlinePlayStream(
  track: OnlineTrack,
  engineOverride: OnlineStreamEngine | null = null,
): Promise<OnlineStreamPlayResult> {
  if (!isTauri()) {
    return {
      videoId: track.videoId,
      title: track.title,
      artist: track.artist,
      album: track.album,
      durationMs: track.durationMs,
      thumbnailUrl: track.thumbnailUrl,
      engine: engineOverride ?? 'ytdlp',
    };
  }
  return invoke<OnlineStreamPlayResult>('online_play_stream', { track, engineOverride });
}

export async function onlineDownloadTrack(
  track: OnlineTrack,
  destDir: string | null = null,
): Promise<DownloadItem[]> {
  if (!isTauri()) {
    return [];
  }
  return invoke<DownloadItem[]>('online_download_track', { track, destDir });
}

export async function trackDeleteFile(id: number): Promise<boolean> {
  if (!isTauri()) {
    return true;
  }
  return invoke<boolean>('track_delete_file', { id });
}
