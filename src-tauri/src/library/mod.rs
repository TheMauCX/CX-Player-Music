//! Módulo de biblioteca local y en la nube.

pub mod catalog;
pub mod covers;
pub mod lyrics;
pub mod pack;
pub mod scanner;
pub mod tags;
pub mod waveform;

#[cfg(test)]
mod tests;

pub use covers::{find_external_cover, process_cover_image, ProcessedCover};
pub use lyrics::{parse_lrc_lines, resolve_track_lyrics};
pub use scanner::{normalize_path, scan_all_roots, scan_root, ScanProgressEmitter, ScanSummary};
pub use tags::{
    is_supported_audio, read_audio_metadata, AudioMetadata, SUPPORTED_AUDIO_EXTENSIONS,
};
pub use waveform::{compute_waveform_peaks, waveform_bytes_to_f32, DEFAULT_WAVEFORM_BUCKETS};
