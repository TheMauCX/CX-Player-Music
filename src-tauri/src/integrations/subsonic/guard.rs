//! Protección contra fuerza bruta de la autenticación Subsonic.
//!
//! Cuenta los fallos por IP de origen en una tabla acotada ([`GuardConfig::capacity`]). Con
//! [`GuardConfig::max_failures`] fallos dentro de [`GuardConfig::window`], la IP queda bloqueada
//! durante un tiempo que empieza en [`GuardConfig::base_block`] y se duplica en cada bloqueo nuevo
//! hasta [`GuardConfig::max_block`]. Mientras dura, el servidor rechaza sus peticiones sin evaluar
//! credenciales y **sin dormir** el hilo. Un acceso correcto borra el historial de esa IP.
//!
//! El reloj se inyecta (`now`) para poder probarlo sin esperas.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GuardConfig {
    pub max_failures: u32,
    pub window: Duration,
    pub base_block: Duration,
    pub max_block: Duration,
    pub capacity: usize,
}

impl Default for GuardConfig {
    fn default() -> Self {
        Self {
            max_failures: 5,
            window: Duration::from_secs(5 * 60),
            base_block: Duration::from_secs(30),
            max_block: Duration::from_secs(15 * 60),
            capacity: 256,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Entry {
    failures: u32,
    window_start: Instant,
    blocked_until: Option<Instant>,
    /// Bloqueos acumulados (para el *backoff*).
    strikes: u32,
    last_seen: Instant,
}

impl Entry {
    fn is_blocked(&self, now: Instant) -> bool {
        self.blocked_until.is_some_and(|until| now < until)
    }
}

pub struct AuthGuard {
    config: GuardConfig,
    entries: Mutex<HashMap<IpAddr, Entry>>,
}

impl AuthGuard {
    pub fn new(config: GuardConfig) -> Self {
        Self {
            config,
            entries: Mutex::new(HashMap::new()),
        }
    }

    /// `true` si la IP está bloqueada en `now`.
    pub fn is_blocked(&self, ip: IpAddr, now: Instant) -> bool {
        self.entries
            .lock()
            .map(|map| map.get(&ip).is_some_and(|e| e.is_blocked(now)))
            // Tabla envenenada: se falla en cerrado.
            .unwrap_or(true)
    }

    /// Registra un fallo. Devuelve la duración del bloqueo si este fallo lo provoca.
    pub fn record_failure(&self, ip: IpAddr, now: Instant) -> Option<Duration> {
        let Ok(mut map) = self.entries.lock() else {
            return None;
        };
        if !map.contains_key(&ip) && map.len() >= self.config.capacity.max(1) {
            evict_one(&mut map, now);
        }
        let entry = map.entry(ip).or_insert(Entry {
            failures: 0,
            window_start: now,
            blocked_until: None,
            strikes: 0,
            last_seen: now,
        });
        entry.last_seen = now;
        if entry.is_blocked(now) {
            return None;
        }
        if entry.blocked_until.is_some()
            || now.duration_since(entry.window_start) > self.config.window
        {
            // Bloqueo expirado o ventana vencida: se empieza una ventana nueva.
            entry.blocked_until = None;
            entry.failures = 0;
            entry.window_start = now;
        }
        entry.failures += 1;
        if entry.failures < self.config.max_failures {
            return None;
        }
        entry.strikes = entry.strikes.saturating_add(1);
        let factor = 1u32
            .checked_shl(entry.strikes.saturating_sub(1).min(16))
            .unwrap_or(u32::MAX);
        let duration = self
            .config
            .base_block
            .saturating_mul(factor)
            .min(self.config.max_block);
        entry.blocked_until = Some(now + duration);
        entry.failures = 0;
        Some(duration)
    }

    /// Acceso correcto: olvida el historial de la IP.
    pub fn record_success(&self, ip: IpAddr) {
        if let Ok(mut map) = self.entries.lock() {
            map.remove(&ip);
        }
    }

    /// IPs registradas (tests).
    pub fn len(&self) -> usize {
        self.entries.lock().map(|m| m.len()).unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Expulsa la entrada más antigua, preferentemente una que no esté bloqueada.
fn evict_one(map: &mut HashMap<IpAddr, Entry>, now: Instant) {
    let victim = map
        .iter()
        .filter(|(_, e)| !e.is_blocked(now))
        .min_by_key(|(_, e)| e.last_seen)
        .or_else(|| map.iter().min_by_key(|(_, e)| e.last_seen))
        .map(|(ip, _)| *ip);
    if let Some(ip) = victim {
        map.remove(&ip);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;

    fn ip(n: u32) -> IpAddr {
        IpAddr::V4(Ipv4Addr::from(0x0A00_0000 + n))
    }

    #[test]
    fn blocks_after_five_failures_with_backoff() {
        let g = AuthGuard::new(GuardConfig::default());
        let t0 = Instant::now();
        for i in 0..4 {
            assert_eq!(g.record_failure(ip(1), t0 + Duration::from_secs(i)), None);
            assert!(!g.is_blocked(ip(1), t0 + Duration::from_secs(i)));
        }
        assert_eq!(
            g.record_failure(ip(1), t0 + Duration::from_secs(4)),
            Some(Duration::from_secs(30))
        );
        assert!(g.is_blocked(ip(1), t0 + Duration::from_secs(5)));
        assert!(!g.is_blocked(ip(2), t0 + Duration::from_secs(5)));
        // Expira a los 30 s.
        let t1 = t0 + Duration::from_secs(35);
        assert!(!g.is_blocked(ip(1), t1));
        // Segundo bloqueo: 60 s.
        for i in 0..4 {
            assert_eq!(g.record_failure(ip(1), t1 + Duration::from_secs(i)), None);
        }
        assert_eq!(
            g.record_failure(ip(1), t1 + Duration::from_secs(4)),
            Some(Duration::from_secs(60))
        );
        // El máximo es 15 min.
        let mut t = t1 + Duration::from_secs(100);
        let mut last = Duration::ZERO;
        for _ in 0..10 {
            t += Duration::from_secs(20 * 60);
            for _ in 0..4 {
                g.record_failure(ip(1), t);
            }
            last = g.record_failure(ip(1), t).unwrap();
        }
        assert_eq!(last, Duration::from_secs(15 * 60));
    }

    #[test]
    fn window_expiry_and_success_reset() {
        let g = AuthGuard::new(GuardConfig::default());
        let t0 = Instant::now();
        for _ in 0..4 {
            g.record_failure(ip(1), t0);
        }
        // Fuera de la ventana de 5 min, el contador vuelve a empezar.
        let t1 = t0 + Duration::from_secs(301);
        assert_eq!(g.record_failure(ip(1), t1), None);
        for _ in 0..3 {
            g.record_failure(ip(1), t1);
        }
        g.record_success(ip(1));
        for _ in 0..4 {
            assert_eq!(g.record_failure(ip(1), t1), None);
        }
        assert!(!g.is_blocked(ip(1), t1));
    }

    #[test]
    fn table_is_bounded_and_keeps_blocked_ips() {
        let g = AuthGuard::new(GuardConfig {
            capacity: 8,
            ..GuardConfig::default()
        });
        let t0 = Instant::now();
        for _ in 0..5 {
            g.record_failure(ip(0), t0);
        }
        assert!(g.is_blocked(ip(0), t0));
        for n in 1..1000 {
            g.record_failure(ip(n), t0 + Duration::from_millis(u64::from(n)));
            assert!(g.len() <= 8);
        }
        // La IP bloqueada no se expulsa mientras haya otras que no lo estén.
        assert!(g.is_blocked(ip(0), t0 + Duration::from_secs(1)));
    }
}
