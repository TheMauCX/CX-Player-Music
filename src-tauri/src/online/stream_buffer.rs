//! Buffer progresivo y por bloques paralelos (`StreamBuffer`) con lector `Read + Seek + MediaSource`
//! (`StreamReader`) para streaming HTTP instantáneo y seek inmediato (inspirado en `ytm-rs`).
//!
//! Vive en `crate::online` porque solo corre en las tareas `tokio` de descarga y en el hilo
//! decodificador `cx-stream-decode`, nunca en el callback de audio de `crate::audio`.

use std::io::{self, Read, Seek, SeekFrom};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use symphonia::core::io::MediaSource;

/// Primer bloque pequeño (64 KiB ≈ 4 s de AAC 128k): Symphonia abre al instante tras este bloque.
pub const FIRST_BLOCK_BYTES: u64 = 64 * 1024;
/// Bloques posteriores (256 KiB) descargados en paralelo por 4 workers priorizando `want`.
pub const BLOCK_BYTES: u64 = 256 * 1024;
/// Reserva inicial acotada para modo secuencial.
const MAX_INITIAL_RESERVE: usize = 8 * 1024 * 1024;
/// Tope absoluto en memoria por pista en streaming (96 MiB).
const MAX_STREAM_BYTES: usize = 96 * 1024 * 1024;

pub fn block_start(idx: usize) -> u64 {
    if idx == 0 {
        0
    } else {
        FIRST_BLOCK_BYTES + (idx as u64 - 1) * BLOCK_BYTES
    }
}

pub fn block_of(pos: u64) -> usize {
    if pos < FIRST_BLOCK_BYTES {
        0
    } else {
        1 + ((pos - FIRST_BLOCK_BYTES) / BLOCK_BYTES) as usize
    }
}

pub fn block_count(total: u64) -> usize {
    if total == 0 {
        0
    } else {
        block_of(total - 1) + 1
    }
}

#[derive(Default)]
struct BufferState {
    /// Modo secuencial (legado / respaldo 1 MiB).
    data: Vec<u8>,
    /// Modo bloques paralelos *seek-aware* (cuando `blocks` no está vacío).
    blocks: Vec<Option<Vec<u8>>>,
    in_flight: Vec<bool>,
    /// Bloque prioritario donde está leyendo o buscando el decodificador.
    want: usize,
    total_len: Option<u64>,
    finished: bool,
    failed: bool,
    cancelled: bool,
}

impl BufferState {
    fn is_blocked(&self) -> bool {
        !self.blocks.is_empty()
    }
}

/// Buffer compartido entre los workers HTTP y el lector progresivo del decodificador.
#[derive(Default)]
pub struct StreamBuffer {
    state: Mutex<BufferState>,
    arrived: Condvar,
}

impl std::fmt::Debug for StreamBuffer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StreamBuffer").finish_non_exhaustive()
    }
}

impl PartialEq for StreamBuffer {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}

impl StreamBuffer {
    /// Crea un buffer secuencial (modo respaldo).
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Crea un buffer por bloques paralelos *seek-aware* de `total_len` bytes (`VISIONOS` / `IOS_PRODUCER`).
    pub fn new_blocked(total_len: u64) -> Arc<Self> {
        let clamped = total_len.min(MAX_STREAM_BYTES as u64);
        let count = block_count(clamped);
        Arc::new(Self {
            state: Mutex::new(BufferState {
                data: Vec::new(),
                blocks: vec![None; count],
                in_flight: vec![false; count],
                want: 0,
                total_len: Some(clamped),
                finished: count == 0,
                failed: false,
                cancelled: false,
            }),
            arrived: Condvar::new(),
        })
    }

    pub fn is_seekable(&self) -> bool {
        self.state
            .lock()
            .map(|st| st.is_blocked() && st.total_len.is_some())
            .unwrap_or(false)
    }

    pub fn set_total_len(&self, total: u64) {
        if let Ok(mut st) = self.state.lock() {
            st.total_len = Some(total);
            let reserve = (total as usize).min(MAX_INITIAL_RESERVE);
            if st.data.capacity() < reserve {
                let extra = reserve.saturating_sub(st.data.len());
                st.data.reserve(extra);
            }
        }
        self.arrived.notify_all();
    }

    /// Añade bytes descargados (modo secuencial).
    pub fn push(&self, chunk: &[u8]) -> bool {
        if let Ok(mut st) = self.state.lock() {
            if st.cancelled || st.data.len().saturating_add(chunk.len()) > MAX_STREAM_BYTES {
                return false;
            }
            st.data.extend_from_slice(chunk);
        } else {
            return false;
        }
        self.arrived.notify_all();
        true
    }

    /// Reclama el siguiente bloque faltante priorizando desde `want` hacia adelante (con wrap-around).
    pub fn claim_next_block(&self) -> Option<(usize, u64, u64)> {
        let mut st = self.state.lock().ok()?;
        if st.cancelled || st.failed || !st.is_blocked() {
            return None;
        }
        let total = st.total_len?;
        let n = st.blocks.len();
        if n == 0 {
            return None;
        }
        let start_idx = st.want.min(n - 1);
        for offset in 0..n {
            let idx = (start_idx + offset) % n;
            if st.blocks[idx].is_none() && !st.in_flight[idx] {
                st.in_flight[idx] = true;
                let s = block_start(idx);
                let next_s = block_start(idx + 1).min(total);
                let e = next_s.saturating_sub(1);
                return Some((idx, s, e));
            }
        }
        None
    }

    /// Inserta un bloque descargado y despierta al lector decodificador.
    pub fn put_block(&self, idx: usize, bytes: Vec<u8>) {
        if let Ok(mut st) = self.state.lock() {
            if idx < st.blocks.len() {
                st.blocks[idx] = Some(bytes);
                st.in_flight[idx] = false;
                if st.blocks.iter().all(Option::is_some) {
                    st.finished = true;
                }
            }
        }
        self.arrived.notify_all();
    }

    /// Libera un bloque si un worker falló transitoriamente y reintentará.
    pub fn release_block(&self, idx: usize) {
        if let Ok(mut st) = self.state.lock() {
            if idx < st.in_flight.len() {
                st.in_flight[idx] = false;
            }
        }
        self.arrived.notify_all();
    }

    /// Si todos los bloques llegaron, ensambla el archivo completo para guardarlo en caché LRU.
    pub fn assemble_complete(&self) -> Option<Vec<u8>> {
        let st = self.state.lock().ok()?;
        if !st.is_blocked() || !st.blocks.iter().all(Option::is_some) {
            return None;
        }
        let total = st.total_len.unwrap_or(0) as usize;
        let mut out = Vec::with_capacity(total);
        for b in st.blocks.iter().flatten() {
            out.extend_from_slice(b);
        }
        Some(out)
    }

    pub fn finish(&self, ok: bool) {
        if let Ok(mut st) = self.state.lock() {
            st.finished = true;
            if !ok {
                st.failed = true;
            }
        }
        self.arrived.notify_all();
    }

    pub fn cancel(&self) {
        if let Ok(mut st) = self.state.lock() {
            st.cancelled = true;
            st.finished = true;
        }
        self.arrived.notify_all();
    }

    pub fn is_cancelled(&self) -> bool {
        self.state.lock().map(|st| st.cancelled).unwrap_or(true)
    }
}

/// Lector `Read + Seek + MediaSource` sobre [`StreamBuffer`] para Symphonia.
pub struct StreamReader {
    buffer: Arc<StreamBuffer>,
    pos: u64,
}

impl StreamReader {
    pub fn new(buffer: Arc<StreamBuffer>) -> Self {
        Self { buffer, pos: 0 }
    }
}

impl Read for StreamReader {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        let mut st = self
            .buffer
            .state
            .lock()
            .map_err(|_| io::Error::other("StreamBuffer lock poisoned"))?;

        if st.is_blocked() {
            let total = st.total_len.unwrap_or(0);
            loop {
                if st.cancelled {
                    return Ok(0);
                }
                if self.pos >= total {
                    return Ok(0);
                }
                let idx = block_of(self.pos);
                st.want = idx;
                if let Some(Some(blk)) = st.blocks.get(idx) {
                    let offset = (self.pos - block_start(idx)) as usize;
                    if offset < blk.len() {
                        let avail = &blk[offset..];
                        let to_copy = avail.len().min(out.len());
                        out[..to_copy].copy_from_slice(&avail[..to_copy]);
                        self.pos = self.pos.saturating_add(to_copy as u64);
                        return Ok(to_copy);
                    }
                    // Bloque más corto de lo esperado (EOF real).
                    return Ok(0);
                }
                if st.failed || st.finished {
                    return Err(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "Blocked stream failed or ended early",
                    ));
                }
                let (next_st, _) = self
                    .buffer
                    .arrived
                    .wait_timeout(st, Duration::from_millis(80))
                    .map_err(|_| io::Error::other("StreamBuffer condvar poisoned"))?;
                st = next_st;
            }
        }

        // Modo secuencial legado.
        loop {
            if st.cancelled {
                return Ok(0);
            }
            let pos_usize = usize::try_from(self.pos).unwrap_or(usize::MAX);
            if pos_usize < st.data.len() {
                let avail = &st.data[pos_usize..];
                let to_copy = avail.len().min(out.len());
                out[..to_copy].copy_from_slice(&avail[..to_copy]);
                self.pos = self.pos.saturating_add(to_copy as u64);
                return Ok(to_copy);
            }
            if st.finished {
                if st.failed && st.data.is_empty() {
                    return Err(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "Stream download failed",
                    ));
                }
                return Ok(0);
            }
            let (next_st, _) = self
                .buffer
                .arrived
                .wait_timeout(st, Duration::from_millis(120))
                .map_err(|_| io::Error::other("StreamBuffer condvar poisoned"))?;
            st = next_st;
        }
    }
}

impl Seek for StreamReader {
    fn seek(&mut self, style: SeekFrom) -> io::Result<u64> {
        let mut st = self
            .buffer
            .state
            .lock()
            .map_err(|_| io::Error::other("StreamBuffer lock poisoned"))?;

        let target: i64 = match style {
            SeekFrom::Start(offset) => offset as i64,
            SeekFrom::Current(delta) => (self.pos as i64).saturating_add(delta),
            SeekFrom::End(delta) => {
                let base = st.total_len.unwrap_or(st.data.len() as u64) as i64;
                base.saturating_add(delta)
            }
        };
        if target < 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Seek before start of stream",
            ));
        }
        let target_u64 = target as u64;

        if st.is_blocked() {
            let total = st.total_len.unwrap_or(0);
            self.pos = target_u64.min(total);
            if self.pos < total {
                st.want = block_of(self.pos);
            }
            return Ok(self.pos);
        }

        while !st.cancelled && !st.finished && (target_u64 as usize) > st.data.len() {
            let (next_st, _) = self
                .buffer
                .arrived
                .wait_timeout(st, Duration::from_millis(120))
                .map_err(|_| io::Error::other("StreamBuffer condvar poisoned"))?;
            st = next_st;
        }
        self.pos = target_u64.min(st.data.len() as u64);
        Ok(self.pos)
    }
}

impl MediaSource for StreamReader {
    /// `true` en modo bloques paralelos (seek instantáneo con `sidx`), `false` en modo secuencial 1 MiB.
    fn is_seekable(&self) -> bool {
        self.buffer.is_seekable()
    }

    fn byte_len(&self) -> Option<u64> {
        self.buffer.state.lock().ok().and_then(|st| {
            st.total_len
                .or_else(|| st.finished.then_some(st.data.len() as u64))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    #[test]
    fn test_stream_buffer_progressive_read_and_cancel() {
        let buf = StreamBuffer::new();
        buf.set_total_len(12);
        assert!(buf.push(b"hello "));

        let mut reader = StreamReader::new(Arc::clone(&buf));
        let mut part = [0u8; 6];
        assert_eq!(reader.read(&mut part).unwrap(), 6);
        assert_eq!(&part, b"hello ");

        let writer_buf = Arc::clone(&buf);
        let handle = thread::spawn(move || {
            thread::sleep(Duration::from_millis(20));
            writer_buf.push(b"world!");
            writer_buf.finish(true);
        });

        let mut rest = [0u8; 6];
        assert_eq!(reader.read(&mut rest).unwrap(), 6);
        assert_eq!(&rest, b"world!");
        assert_eq!(reader.read(&mut rest).unwrap(), 0);
        handle.join().unwrap();
    }

    #[test]
    fn test_blocked_buffer_prioritizes_seek_target_and_assembles() {
        let total = FIRST_BLOCK_BYTES + BLOCK_BYTES + 100;
        let buf = StreamBuffer::new_blocked(total);
        assert!(buf.is_seekable());

        // Seek al bloque 2 antes de descargar nada -> `claim_next_block` debe priorizar bloque 2!
        let mut reader = StreamReader::new(Arc::clone(&buf));
        let seek_pos = FIRST_BLOCK_BYTES + BLOCK_BYTES + 10;
        assert_eq!(reader.seek(SeekFrom::Start(seek_pos)).unwrap(), seek_pos);

        let (idx, s, e) = buf.claim_next_block().unwrap();
        assert_eq!(idx, 2);
        assert_eq!(s, FIRST_BLOCK_BYTES + BLOCK_BYTES);
        assert_eq!(e, total - 1);

        buf.put_block(2, vec![42u8; 100]);
        let mut out = [0u8; 10];
        assert_eq!(reader.read(&mut out).unwrap(), 10);
        assert_eq!(out, [42u8; 10]);

        // Rellenar bloques 0 y 1 y verificar ensamblado completo.
        let (i0, _, _) = buf.claim_next_block().unwrap();
        assert_eq!(i0, 0);
        buf.put_block(0, vec![1u8; FIRST_BLOCK_BYTES as usize]);
        let (i1, _, _) = buf.claim_next_block().unwrap();
        assert_eq!(i1, 1);
        buf.put_block(1, vec![2u8; BLOCK_BYTES as usize]);

        let assembled = buf.assemble_complete().unwrap();
        assert_eq!(assembled.len(), total as usize);
    }
}
