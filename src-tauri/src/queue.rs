//! Gestión de la cola de reproducción, shuffle Fisher-Yates reversible, modos de repetición y persistencia de sesión (`docs/contracts/ipc.md`).

use serde::{Deserialize, Serialize};

use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::state::{QueueAddMode, QueueState, RepeatMode};

/// Generador de números pseudoaleatorios SplitMix64 ligero para el algoritmo Fisher-Yates.
///
/// No requiere dependencias externas (`rand`), garantizando portabilidad y velocidad.
#[derive(Debug, Clone)]
pub struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    /// Inicializa el generador a partir de una semilla fija de 64 bits.
    pub const fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    /// Inicializa el generador a partir de la hora del sistema en nanosegundos.
    pub fn from_time() -> Self {
        use std::time::SystemTime;
        let nanos = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x853c_49e6_748f_ea9b);
        Self::new(nanos ^ 0x9e37_79b9_7f4a_7c15)
    }

    /// Genera el siguiente entero pseudoaleatorio `u64`.
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// Genera un índice uniforme en el rango `0..range`.
    pub fn next_bounded(&mut self, range: usize) -> usize {
        if range <= 1 {
            return 0;
        }
        (self.next_u64() % (range as u64)) as usize
    }
}

/// Aplica una permutación Fisher-Yates in-place sobre el slice proporcionado.
pub fn fisher_yates_shuffle<T>(slice: &mut [T], rng: &mut SplitMix64) {
    let len = slice.len();
    if len <= 1 {
        return;
    }
    for i in (1..len).rev() {
        let j = rng.next_bounded(i + 1);
        slice.swap(i, j);
    }
}

/// Acción resultante tras una pulsación manual de "anterior" (`prev_manual`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PrevAction {
    /// Reiniciar la pista actual a 0 ms (cuando posición > 3 s o en índice 0 con repeat off).
    Restart(i64),
    /// Saltar a la pista anterior.
    Previous(i64),
    /// Ninguna pista disponible (cola vacía o índice no seleccionado).
    None,
}

impl PrevAction {
    /// Devuelve el identificador de pista asociado si existe.
    pub const fn track_id(&self) -> Option<i64> {
        match *self {
            Self::Restart(id) | Self::Previous(id) => Some(id),
            Self::None => None,
        }
    }

    /// Indica si la acción es reiniciar la pista actual a 0 ms.
    pub const fn is_restart(&self) -> bool {
        matches!(self, Self::Restart(_))
    }

    /// Indica si la acción es cambiar a la pista previa.
    pub const fn is_previous(&self) -> bool {
        matches!(self, Self::Previous(_))
    }

    /// Indica si no hay acción disponible.
    pub const fn is_none(&self) -> bool {
        matches!(self, Self::None)
    }
}

/// Snapshot serializable del estado de la sesión guardado en la tabla `kv` (`key = "session"`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionSnapshot {
    pub queue: QueueState,
    pub position_ms: u64,
    pub volume: f32,
}

impl Default for SessionSnapshot {
    fn default() -> Self {
        Self {
            queue: QueueState::default(),
            position_ms: 0,
            volume: 1.0,
        }
    }
}

impl SessionSnapshot {
    pub const KV_KEY: &'static str = "session";

    /// Crea un nuevo snapshot de sesión.
    pub fn new(queue: QueueState, position_ms: u64, volume: f32) -> Self {
        Self {
            queue,
            position_ms,
            volume,
        }
    }

    /// Guarda el snapshot serializado como JSON en la tabla `kv`.
    pub fn save_to_db(&self, db: &Db) -> AppResult<()> {
        let json = serde_json::to_string(self).map_err(|e| {
            AppError::Internal(format!("Failed to serialize session snapshot: {e}"))
        })?;
        db.write(|conn| crate::db::repo_tracks::kv_set(conn, Self::KV_KEY, &json))
    }

    /// Carga y deserializa el snapshot desde la tabla `kv`.
    pub fn load_from_db(db: &Db) -> AppResult<Option<Self>> {
        let raw = db.read(|conn| crate::db::repo_tracks::kv_get(conn, Self::KV_KEY))?;
        match raw {
            Some(json) => {
                let snapshot = serde_json::from_str::<Self>(&json).map_err(|e| {
                    AppError::Internal(format!("Failed to deserialize session snapshot: {e}"))
                })?;
                Ok(Some(snapshot))
            }
            None => Ok(None),
        }
    }

    /// Elimina el snapshot de sesión de la tabla `kv`.
    pub fn delete_from_db(db: &Db) -> AppResult<()> {
        db.write(|conn| crate::db::repo_tracks::kv_delete(conn, Self::KV_KEY))
    }
}

/// Gestor integral de la cola de reproducción sobre `QueueState`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct QueueManager {
    pub state: QueueState,
}

impl QueueManager {
    /// Crea una nueva cola vacía.
    pub fn new() -> Self {
        Self::default()
    }

    /// Inicializa el gestor envolviendo un `QueueState` existente.
    pub fn from_state(state: QueueState) -> Self {
        Self { state }
    }

    /// Referencia inmutable al estado de la cola.
    pub fn state(&self) -> &QueueState {
        &self.state
    }

    /// Referencia mutable al estado de la cola.
    pub fn state_mut(&mut self) -> &mut QueueState {
        &mut self.state
    }

    /// Devuelve el `track_id` actualmente activo, si existe.
    pub fn current_track_id(&self) -> Option<i64> {
        self.state
            .current_index
            .and_then(|idx| self.state.track_ids.get(idx).copied())
    }

    /// Longitud de la cola de reproducción actual.
    pub fn len(&self) -> usize {
        self.state.track_ids.len()
    }

    /// Indica si la cola de reproducción está vacía.
    pub fn is_empty(&self) -> bool {
        self.state.track_ids.is_empty()
    }

    /// Vacía por completo la cola de reproducción.
    pub fn clear(&mut self) {
        self.state.track_ids.clear();
        self.state.original_track_ids.clear();
        self.state.current_index = None;
    }

    /// Establece la cola a partir de una lista de identificadores y un índice inicial.
    ///
    /// Si `shuffle` estaba activo, mantiene la pista `start_index` en la posición `0`
    /// y baraja el resto preservando `original_track_ids`.
    pub fn set_queue(&mut self, track_ids: Vec<i64>, start_index: usize) {
        let mut rng = SplitMix64::from_time();
        self.set_queue_with_rng(track_ids, start_index, &mut rng);
    }

    /// Versión determinista de `set_queue` que recibe una semilla para pruebas unitarias.
    pub fn set_queue_with_seed(&mut self, track_ids: Vec<i64>, start_index: usize, seed: u64) {
        let mut rng = SplitMix64::new(seed);
        self.set_queue_with_rng(track_ids, start_index, &mut rng);
    }

    /// Lógica interna de `set_queue` parametrizada por el generador pseudoaleatorio.
    pub fn set_queue_with_rng(
        &mut self,
        track_ids: Vec<i64>,
        start_index: usize,
        rng: &mut SplitMix64,
    ) {
        if track_ids.is_empty() {
            self.state.track_ids.clear();
            self.state.original_track_ids.clear();
            self.state.current_index = None;
            return;
        }

        let clamped_start = start_index.min(track_ids.len() - 1);
        self.state.original_track_ids = track_ids.clone();

        if self.state.shuffle {
            let mut remaining = track_ids;
            let start_track = remaining.remove(clamped_start);
            fisher_yates_shuffle(&mut remaining, rng);

            let mut final_tracks = Vec::with_capacity(remaining.len() + 1);
            final_tracks.push(start_track);
            final_tracks.extend(remaining);

            self.state.track_ids = final_tracks;
            self.state.current_index = Some(0);
        } else {
            self.state.track_ids = track_ids;
            self.state.current_index = Some(clamped_start);
        }
    }

    /// Inserta pistas inmediatamente después de `current_index` (`Next`) o al final (`End`),
    /// actualizando también `original_track_ids`.
    pub fn add(&mut self, track_ids: Vec<i64>, mode: QueueAddMode) {
        if track_ids.is_empty() {
            return;
        }

        match mode {
            QueueAddMode::End => {
                self.state.track_ids.extend(track_ids.iter().copied());
                self.state.original_track_ids.extend(track_ids);
            }
            QueueAddMode::Next => {
                if let Some(curr) = self.state.current_index {
                    let curr_id = self.state.track_ids.get(curr).copied();

                    let insert_pos = (curr + 1).min(self.state.track_ids.len());
                    for (offset, &id) in track_ids.iter().enumerate() {
                        self.state.track_ids.insert(insert_pos + offset, id);
                    }

                    if let Some(curr_track_id) = curr_id {
                        if let Some(orig_pos) = self
                            .state
                            .original_track_ids
                            .iter()
                            .position(|&id| id == curr_track_id)
                        {
                            for (offset, &id) in track_ids.iter().enumerate() {
                                self.state
                                    .original_track_ids
                                    .insert(orig_pos + 1 + offset, id);
                            }
                        } else {
                            self.state.original_track_ids.extend(track_ids);
                        }
                    } else {
                        self.state.original_track_ids.extend(track_ids);
                    }
                } else {
                    for (offset, &id) in track_ids.iter().enumerate() {
                        self.state.track_ids.insert(offset, id);
                        self.state.original_track_ids.insert(offset, id);
                    }
                }
            }
        }
    }

    /// Elimina la pista en `index`, ajustando `current_index` si se borra antes, en o después de la actual.
    pub fn remove(&mut self, index: usize) -> Option<i64> {
        if index >= self.state.track_ids.len() {
            return None;
        }

        let removed = self.state.track_ids.remove(index);

        if let Some(pos) = self
            .state
            .original_track_ids
            .iter()
            .position(|&id| id == removed)
        {
            self.state.original_track_ids.remove(pos);
        }

        if let Some(curr) = self.state.current_index {
            if self.state.track_ids.is_empty() {
                self.state.current_index = None;
            } else if index < curr {
                self.state.current_index = Some(curr - 1);
            } else if index > curr {
                self.state.current_index = Some(curr);
            } else {
                // index == curr
                self.state.current_index = Some(curr.min(self.state.track_ids.len() - 1));
            }
        }

        Some(removed)
    }

    /// Mueve una pista de `from` a `to`, ajustando `current_index` adecuadamente.
    pub fn move_item(&mut self, from: usize, to: usize) -> bool {
        let len = self.state.track_ids.len();
        if from >= len || to >= len {
            return false;
        }
        if from == to {
            return true;
        }

        let item = self.state.track_ids.remove(from);
        self.state.track_ids.insert(to, item);

        if !self.state.shuffle
            && from < self.state.original_track_ids.len()
            && to < self.state.original_track_ids.len()
        {
            let orig_item = self.state.original_track_ids.remove(from);
            self.state.original_track_ids.insert(to, orig_item);
        }

        if let Some(curr) = self.state.current_index {
            let new_curr = if curr == from {
                to
            } else if from < curr && to >= curr {
                curr - 1
            } else if from > curr && to <= curr {
                curr + 1
            } else {
                curr
            };
            self.state.current_index = Some(new_curr);
        }

        true
    }

    /// Modifica el modo de repetición (`Off`, `One`, `All`).
    pub fn set_repeat(&mut self, mode: RepeatMode) {
        self.state.repeat = mode;
    }

    /// Activa o desactiva el modo aleatorio (`shuffle`).
    ///
    /// - Al activar: aplica Fisher-Yates dejando la pista actual en `0` (`current_index = Some(0)`)
    ///   sin duplicados y preservando `original_track_ids`.
    /// - Al desactivar: restaura `original_track_ids` y reubica `current_index` en la pista actual.
    pub fn set_shuffle(&mut self, enabled: bool) {
        let mut rng = SplitMix64::from_time();
        self.set_shuffle_with_rng(enabled, &mut rng);
    }

    /// Versión determinista de `set_shuffle` recibiendo una semilla.
    pub fn set_shuffle_with_seed(&mut self, enabled: bool, seed: u64) {
        let mut rng = SplitMix64::new(seed);
        self.set_shuffle_with_rng(enabled, &mut rng);
    }

    /// Re-baraja la cola manteniendo la pista actual en el índice 0 con semilla fija (útil para tests).
    pub fn shuffle_with_seed(&mut self, seed: u64) {
        let mut rng = SplitMix64::new(seed);
        if !self.state.shuffle {
            self.set_shuffle_with_rng(true, &mut rng);
        } else if !self.state.track_ids.is_empty() {
            if let Some(curr) = self.state.current_index {
                if curr < self.state.track_ids.len() {
                    let active = self.state.track_ids.remove(curr);
                    fisher_yates_shuffle(&mut self.state.track_ids, &mut rng);
                    self.state.track_ids.insert(0, active);
                    self.state.current_index = Some(0);
                } else {
                    fisher_yates_shuffle(&mut self.state.track_ids, &mut rng);
                    self.state.current_index = Some(0);
                }
            } else {
                fisher_yates_shuffle(&mut self.state.track_ids, &mut rng);
            }
        }
    }

    /// Lógica interna de activación/desactivación de shuffle con RNG inyectado.
    pub fn set_shuffle_with_rng(&mut self, enabled: bool, rng: &mut SplitMix64) {
        if enabled == self.state.shuffle {
            return;
        }

        if enabled {
            self.state.shuffle = true;
            if self.state.track_ids.is_empty() {
                self.state.current_index = None;
                return;
            }

            if self.state.original_track_ids.is_empty() {
                self.state.original_track_ids = self.state.track_ids.clone();
            }

            if let Some(curr) = self.state.current_index {
                if curr < self.state.track_ids.len() {
                    let active = self.state.track_ids.remove(curr);
                    fisher_yates_shuffle(&mut self.state.track_ids, rng);
                    self.state.track_ids.insert(0, active);
                    self.state.current_index = Some(0);
                } else {
                    fisher_yates_shuffle(&mut self.state.track_ids, rng);
                    self.state.current_index = Some(0);
                }
            } else {
                fisher_yates_shuffle(&mut self.state.track_ids, rng);
                self.state.current_index = None;
            }
        } else {
            self.state.shuffle = false;
            if self.state.track_ids.is_empty() {
                self.state.current_index = None;
                return;
            }

            let current_track = self
                .state
                .current_index
                .and_then(|idx| self.state.track_ids.get(idx).copied());

            self.state.track_ids = self.state.original_track_ids.clone();

            if let Some(track_id) = current_track {
                self.state.current_index =
                    self.state.track_ids.iter().position(|&id| id == track_id);
            } else {
                self.state.current_index = None;
            }
        }
    }

    /// Pista que `advance_on_ended` elegiría ahora, sin modificar la cola.
    ///
    /// Se usa para precargar la siguiente pista (gapless) respetando `repeat` y el orden actual.
    pub fn peek_next_on_ended(&self) -> Option<i64> {
        let curr = self.state.current_index?;
        let ids = &self.state.track_ids;
        if curr >= ids.len() {
            return None;
        }
        match self.state.repeat {
            RepeatMode::One => Some(ids[curr]),
            RepeatMode::All => Some(ids[if curr + 1 < ids.len() { curr + 1 } else { 0 }]),
            RepeatMode::Off => ids.get(curr + 1).copied(),
        }
    }

    /// Avanza automáticamente al finalizar la pista actual:
    /// - `RepeatMode::One`: repite la actual.
    /// - `RepeatMode::All`: vuelve a `0` al terminar la última.
    /// - `RepeatMode::Off`: devuelve `None` al llegar al final de la cola.
    pub fn advance_on_ended(&mut self) -> Option<i64> {
        if self.state.track_ids.is_empty() {
            self.state.current_index = None;
            return None;
        }

        let curr = match self.state.current_index {
            Some(idx) if idx < self.state.track_ids.len() => idx,
            _ => {
                self.state.current_index = None;
                return None;
            }
        };

        match self.state.repeat {
            RepeatMode::One => {
                self.state.current_index = Some(curr);
                Some(self.state.track_ids[curr])
            }
            RepeatMode::All => {
                let next_idx = if curr + 1 < self.state.track_ids.len() {
                    curr + 1
                } else {
                    0
                };
                self.state.current_index = Some(next_idx);
                Some(self.state.track_ids[next_idx])
            }
            RepeatMode::Off => {
                if curr + 1 < self.state.track_ids.len() {
                    let next_idx = curr + 1;
                    self.state.current_index = Some(next_idx);
                    Some(self.state.track_ids[next_idx])
                } else {
                    None
                }
            }
        }
    }

    /// Salto manual a la siguiente pista:
    /// - Con `RepeatMode::All`: al llegar al final vuelve al inicio (`0`).
    /// - Con `RepeatMode::Off` o `RepeatMode::One`: se detiene al final (`None`).
    pub fn next_manual(&mut self) -> Option<i64> {
        if self.state.track_ids.is_empty() {
            self.state.current_index = None;
            return None;
        }

        let curr = match self.state.current_index {
            Some(idx) if idx < self.state.track_ids.len() => idx,
            _ => {
                self.state.current_index = Some(0);
                return Some(self.state.track_ids[0]);
            }
        };

        if curr + 1 < self.state.track_ids.len() {
            let next_idx = curr + 1;
            self.state.current_index = Some(next_idx);
            Some(self.state.track_ids[next_idx])
        } else {
            match self.state.repeat {
                RepeatMode::All => {
                    self.state.current_index = Some(0);
                    Some(self.state.track_ids[0])
                }
                RepeatMode::Off | RepeatMode::One => None,
            }
        }
    }

    /// Retroceso manual a la pista previa:
    /// - Si `position_ms > 3000`: reinicia la pista actual a 0 ms (`PrevAction::Restart`).
    /// - Si `<= 3000`: retrocede a la pista anterior, o reinicia si está en índice `0` con `RepeatMode::Off`.
    pub fn prev_manual(&mut self, position_ms: u64) -> PrevAction {
        if self.state.track_ids.is_empty() {
            self.state.current_index = None;
            return PrevAction::None;
        }

        let curr = match self.state.current_index {
            Some(idx) if idx < self.state.track_ids.len() => idx,
            _ => {
                self.state.current_index = None;
                return PrevAction::None;
            }
        };

        let current_track = self.state.track_ids[curr];

        if position_ms > 3000 {
            PrevAction::Restart(current_track)
        } else if curr > 0 {
            let prev_idx = curr - 1;
            self.state.current_index = Some(prev_idx);
            PrevAction::Previous(self.state.track_ids[prev_idx])
        } else {
            // curr == 0
            match self.state.repeat {
                RepeatMode::All if self.state.track_ids.len() > 1 => {
                    let last_idx = self.state.track_ids.len() - 1;
                    self.state.current_index = Some(last_idx);
                    PrevAction::Previous(self.state.track_ids[last_idx])
                }
                _ => PrevAction::Restart(current_track),
            }
        }
    }

    /// Genera un snapshot de la sesión con la posición y volumen actuales.
    pub fn snapshot(&self, position_ms: u64, volume: f32) -> SessionSnapshot {
        SessionSnapshot::new(self.state.clone(), position_ms, volume)
    }

    /// Restaura la cola de reproducción a partir de un snapshot de sesión.
    pub fn restore_snapshot(&mut self, snapshot: &SessionSnapshot) {
        self.state = snapshot.queue.clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_set_queue_unshuffled() {
        let mut qm = QueueManager::new();
        qm.set_queue(vec![101, 102, 103, 104], 2);

        assert_eq!(qm.state.track_ids, vec![101, 102, 103, 104]);
        assert_eq!(qm.state.original_track_ids, vec![101, 102, 103, 104]);
        assert_eq!(qm.state.current_index, Some(2));
        assert_eq!(qm.current_track_id(), Some(103));
        assert!(!qm.state.shuffle);
    }

    #[test]
    fn test_set_queue_shuffled_keeps_start_track_at_front() {
        let mut qm = QueueManager::new();
        qm.set_repeat(RepeatMode::Off);
        qm.state.shuffle = true;

        qm.set_queue_with_seed(vec![10, 20, 30, 40, 50], 2, 42);

        // La pista en start_index = 2 era la 30
        assert_eq!(qm.state.current_index, Some(0));
        assert_eq!(qm.state.track_ids[0], 30);
        assert_eq!(qm.current_track_id(), Some(30));

        // Longitud intacta y sin duplicados
        assert_eq!(qm.state.track_ids.len(), 5);
        let mut sorted = qm.state.track_ids.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, vec![10, 20, 30, 40, 50]);

        // original_track_ids preservado exactamente
        assert_eq!(qm.state.original_track_ids, vec![10, 20, 30, 40, 50]);
    }

    #[test]
    fn test_set_shuffle_reversible_and_no_duplicates() {
        let mut qm = QueueManager::new();
        qm.set_queue(vec![1, 2, 3, 4, 5], 3); // Pista 4 activa en índice 3

        // Activar shuffle con semilla
        qm.set_shuffle_with_seed(true, 999);
        assert!(qm.state.shuffle);
        assert_eq!(qm.state.current_index, Some(0));
        assert_eq!(qm.state.track_ids[0], 4);
        assert_eq!(qm.state.track_ids.len(), 5);

        // Sin duplicados
        let mut sorted = qm.state.track_ids.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, vec![1, 2, 3, 4, 5]);

        // Desactivar shuffle: debe restaurar original_track_ids y reubicar current_index en la pista 4
        qm.set_shuffle(false);
        assert!(!qm.state.shuffle);
        assert_eq!(qm.state.track_ids, vec![1, 2, 3, 4, 5]);
        assert_eq!(qm.state.current_index, Some(3));
        assert_eq!(qm.current_track_id(), Some(4));
    }

    #[test]
    fn test_set_shuffle_advance_then_unshuffle() {
        let mut qm = QueueManager::new();
        qm.set_queue(vec![10, 20, 30, 40, 50], 1); // Pista 20 activa

        qm.set_shuffle_with_seed(true, 12345);
        assert_eq!(qm.state.current_index, Some(0));
        assert_eq!(qm.state.track_ids[0], 20);

        // Avanzar a la siguiente pista en la cola barajada
        let next_id = qm.next_manual().expect("debe haber siguiente pista");
        assert_eq!(qm.state.current_index, Some(1));
        assert_eq!(qm.current_track_id(), Some(next_id));

        // Desactivar shuffle: debe restaurar el orden original y el índice debe coincidir con `next_id`
        qm.set_shuffle(false);
        assert_eq!(qm.state.track_ids, vec![10, 20, 30, 40, 50]);
        let expected_index = qm
            .state
            .track_ids
            .iter()
            .position(|&id| id == next_id)
            .unwrap();
        assert_eq!(qm.state.current_index, Some(expected_index));
        assert_eq!(qm.current_track_id(), Some(next_id));
    }

    #[test]
    fn test_shuffle_with_seed_determinism() {
        let mut qm1 = QueueManager::new();
        qm1.set_queue(vec![1, 2, 3, 4, 5, 6, 7, 8], 0);
        qm1.shuffle_with_seed(777);

        let mut qm2 = QueueManager::new();
        qm2.set_queue(vec![1, 2, 3, 4, 5, 6, 7, 8], 0);
        qm2.shuffle_with_seed(777);

        assert_eq!(qm1.state.track_ids, qm2.state.track_ids);
        assert_eq!(qm1.state.current_index, qm2.state.current_index);
    }

    #[test]
    fn test_advance_on_ended_repeat_off() {
        let mut qm = QueueManager::new();
        qm.set_queue(vec![1, 2, 3], 0);
        qm.set_repeat(RepeatMode::Off);

        assert_eq!(qm.advance_on_ended(), Some(2));
        assert_eq!(qm.state.current_index, Some(1));

        assert_eq!(qm.advance_on_ended(), Some(3));
        assert_eq!(qm.state.current_index, Some(2));

        // Al terminar, se detiene
        assert_eq!(qm.advance_on_ended(), None);
    }

    #[test]
    fn test_advance_on_ended_repeat_one() {
        let mut qm = QueueManager::new();
        qm.set_queue(vec![1, 2, 3], 1);
        qm.set_repeat(RepeatMode::One);

        for _ in 0..5 {
            assert_eq!(qm.advance_on_ended(), Some(2));
            assert_eq!(qm.state.current_index, Some(1));
        }
    }

    #[test]
    fn test_peek_next_matches_advance_for_every_repeat_mode() {
        for mode in [RepeatMode::Off, RepeatMode::All, RepeatMode::One] {
            for start in 0..3 {
                let mut qm = QueueManager::new();
                qm.set_queue(vec![1, 2, 3], start);
                qm.set_repeat(mode);
                let peeked = qm.peek_next_on_ended();
                // `peek` no muta la cola y coincide con lo que `advance_on_ended` elegirá.
                assert_eq!(qm.state.current_index, Some(start));
                assert_eq!(
                    peeked,
                    qm.advance_on_ended(),
                    "modo {mode:?}, inicio {start}"
                );
            }
        }
    }

    #[test]
    fn test_advance_on_ended_repeat_all() {
        let mut qm = QueueManager::new();
        qm.set_queue(vec![1, 2, 3], 1);
        qm.set_repeat(RepeatMode::All);

        assert_eq!(qm.advance_on_ended(), Some(3));
        assert_eq!(qm.state.current_index, Some(2));

        // Vuelve a 0
        assert_eq!(qm.advance_on_ended(), Some(1));
        assert_eq!(qm.state.current_index, Some(0));

        assert_eq!(qm.advance_on_ended(), Some(2));
        assert_eq!(qm.state.current_index, Some(1));
    }

    #[test]
    fn test_next_manual() {
        let mut qm = QueueManager::new();
        qm.set_queue(vec![10, 20, 30], 1);
        qm.set_repeat(RepeatMode::Off);

        assert_eq!(qm.next_manual(), Some(30));
        assert_eq!(qm.state.current_index, Some(2));

        // En el final con RepeatMode::Off no avanza
        assert_eq!(qm.next_manual(), None);

        // Con RepeatMode::All vuelve a 0
        qm.set_repeat(RepeatMode::All);
        assert_eq!(qm.next_manual(), Some(10));
        assert_eq!(qm.state.current_index, Some(0));
    }

    #[test]
    fn test_prev_manual_3s_rule() {
        let mut qm = QueueManager::new();
        qm.set_queue(vec![10, 20, 30], 1); // Pista 20 activa
        qm.set_repeat(RepeatMode::Off);

        // Si position_ms > 3000: reinicia la pista actual a 0 ms
        let action = qm.prev_manual(3500);
        assert_eq!(action, PrevAction::Restart(20));
        assert_eq!(qm.state.current_index, Some(1));

        // Si position_ms <= 3000: retrocede a la pista anterior
        let action2 = qm.prev_manual(2500);
        assert_eq!(action2, PrevAction::Previous(10));
        assert_eq!(qm.state.current_index, Some(0));

        // Estando en índice 0 con posición <= 3000 y RepeatMode::Off: reinicia la actual
        let action3 = qm.prev_manual(1000);
        assert_eq!(action3, PrevAction::Restart(10));
        assert_eq!(qm.state.current_index, Some(0));

        // Estando en índice 0 con posición <= 3000 y RepeatMode::All: salta a la última
        qm.set_repeat(RepeatMode::All);
        let action4 = qm.prev_manual(500);
        assert_eq!(action4, PrevAction::Previous(30));
        assert_eq!(qm.state.current_index, Some(2));
    }

    #[test]
    fn test_add_tracks_next_and_end() {
        let mut qm = QueueManager::new();
        qm.set_queue(vec![10, 20, 30], 1); // Pista 20 activa (índice 1)

        // Insertar a continuación (Next)
        qm.add(vec![21, 22], QueueAddMode::Next);
        assert_eq!(qm.state.track_ids, vec![10, 20, 21, 22, 30]);
        assert_eq!(qm.state.original_track_ids, vec![10, 20, 21, 22, 30]);
        assert_eq!(qm.state.current_index, Some(1)); // Sigue apuntando a la pista 20

        // Insertar al final (End)
        qm.add(vec![40], QueueAddMode::End);
        assert_eq!(qm.state.track_ids, vec![10, 20, 21, 22, 30, 40]);
        assert_eq!(qm.state.original_track_ids, vec![10, 20, 21, 22, 30, 40]);
        assert_eq!(qm.state.current_index, Some(1));
    }

    #[test]
    fn test_remove_adjusts_current_index() {
        let mut qm = QueueManager::new();
        qm.set_queue(vec![10, 20, 30, 40, 50], 2); // Pista 30 activa en índice 2

        // 1. Borrar pista DESPUÉS de la actual (índice 4): índice actual no cambia
        let removed = qm.remove(4);
        assert_eq!(removed, Some(50));
        assert_eq!(qm.state.track_ids, vec![10, 20, 30, 40]);
        assert_eq!(qm.state.current_index, Some(2));
        assert_eq!(qm.current_track_id(), Some(30));

        // 2. Borrar pista ANTES de la actual (índice 0): índice actual decrementa
        let removed2 = qm.remove(0);
        assert_eq!(removed2, Some(10));
        assert_eq!(qm.state.track_ids, vec![20, 30, 40]);
        assert_eq!(qm.state.current_index, Some(1));
        assert_eq!(qm.current_track_id(), Some(30));

        // 3. Borrar la pista ACTUAL (índice 1): la siguiente pasa a ser la actual
        let removed3 = qm.remove(1);
        assert_eq!(removed3, Some(30));
        assert_eq!(qm.state.track_ids, vec![20, 40]);
        assert_eq!(qm.state.current_index, Some(1)); // Ahora pista 40
        assert_eq!(qm.current_track_id(), Some(40));

        // 4. Borrar la última pista siendo la actual: retrocede al nuevo final
        let removed4 = qm.remove(1);
        assert_eq!(removed4, Some(40));
        assert_eq!(qm.state.track_ids, vec![20]);
        assert_eq!(qm.state.current_index, Some(0));
        assert_eq!(qm.current_track_id(), Some(20));

        // 5. Borrar la única pista restante: current_index pasa a None
        let removed5 = qm.remove(0);
        assert_eq!(removed5, Some(20));
        assert!(qm.state.track_ids.is_empty());
        assert_eq!(qm.state.current_index, None);
    }

    #[test]
    fn test_move_item_adjusts_current_index() {
        let mut qm = QueueManager::new();
        qm.set_queue(vec![10, 20, 30, 40, 50], 2); // Pista 30 en índice 2

        // 1. Mover la pista ACTUAL de 2 a 4
        assert!(qm.move_item(2, 4));
        assert_eq!(qm.state.track_ids, vec![10, 20, 40, 50, 30]);
        assert_eq!(qm.state.current_index, Some(4));
        assert_eq!(qm.current_track_id(), Some(30));

        // 2. Mover pista ANTES de la actual hacia DESPUÉS de la actual
        // from = 0 (10), to = 3 -> curr pasa de 4 a 3
        assert!(qm.move_item(0, 3));
        assert_eq!(qm.state.track_ids, vec![20, 40, 50, 10, 30]);
        assert_eq!(qm.state.current_index, Some(4));
        // Mover pista antes a después del índice 4
        assert!(qm.move_item(0, 4));
        assert_eq!(qm.state.current_index, Some(3));
        assert_eq!(qm.current_track_id(), Some(30));

        // 3. Mover pista DESPUÉS de la actual hacia ANTES de la actual
        // curr está en 3 (30). Mover de 4 a 1 -> curr debe incrementar a 4
        assert!(qm.move_item(4, 1));
        assert_eq!(qm.state.current_index, Some(4));
        assert_eq!(qm.current_track_id(), Some(30));
    }

    #[test]
    fn test_session_snapshot_save_and_load_db() {
        let db = Db::open_in_memory().expect("open in memory db");

        let mut qm = QueueManager::new();
        qm.set_queue(vec![100, 200, 300], 1);
        qm.set_repeat(RepeatMode::All);

        let snapshot = qm.snapshot(15500, 0.85);
        snapshot.save_to_db(&db).expect("save snapshot to db");

        let loaded = SessionSnapshot::load_from_db(&db)
            .expect("load from db")
            .expect("snapshot exists");

        assert_eq!(loaded.queue.track_ids, vec![100, 200, 300]);
        assert_eq!(loaded.queue.current_index, Some(1));
        assert_eq!(loaded.queue.repeat, RepeatMode::All);
        assert_eq!(loaded.position_ms, 15500);
        assert!((loaded.volume - 0.85).abs() < f32::EPSILON);

        // Borrar snapshot
        SessionSnapshot::delete_from_db(&db).expect("delete snapshot");
        let after_delete = SessionSnapshot::load_from_db(&db).expect("load after delete");
        assert!(after_delete.is_none());
    }
}
