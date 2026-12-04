//! Almacén de credenciales de usuario (WP48, `docs/contracts/ipc.md` §2.7 y §2.13).
//!
//! Los tokens y sesiones de ListenBrainz y Last.fm viven **solo** en el almacén seguro del
//! sistema (Windows Credential Manager) bajo el servicio [`SERVICE`]. Nunca se escriben en
//! SQLite, en `Settings`, en logs ni en el repositorio.
//!
//! El acceso va detrás del trait [`SecretStore`] para poder sustituirlo en los tests por un
//! almacén en memoria (los tests no deben tocar el almacén real del sistema).

use std::collections::HashMap;
use std::sync::Mutex;

use crate::error::{AppError, AppResult};

/// Nombre de servicio bajo el que se guardan todas las credenciales de CX Player.
pub const SERVICE: &str = "com.maucx.cxplayer";
/// Cuenta de `keyring` del token de ListenBrainz.
pub const ACCOUNT_LISTENBRAINZ: &str = "listenbrainz";
/// Cuenta de `keyring` de la sesión de Last.fm.
pub const ACCOUNT_LASTFM: &str = "lastfm";

/// Almacén clave-valor de secretos. Todas las operaciones pueden fallar con `AUTH_ERROR`.
pub trait SecretStore: Send + Sync {
    /// Devuelve el secreto de `account` o `None` si no existe.
    fn get(&self, account: &str) -> AppResult<Option<String>>;
    /// Guarda (o reemplaza) el secreto de `account`.
    fn set(&self, account: &str, value: &str) -> AppResult<()>;
    /// Borra el secreto de `account` (no falla si no existía).
    fn delete(&self, account: &str) -> AppResult<()>;
}

fn store_error(action: &str, err: &keyring::Error) -> AppError {
    AppError::Auth(format!(
        "No se pudo {action} en el almacén de credenciales del sistema: {err}"
    ))
}

/// Implementación real sobre `keyring` (Windows Credential Manager).
#[derive(Debug, Default, Clone, Copy)]
pub struct KeyringStore;

impl KeyringStore {
    fn entry(account: &str) -> AppResult<keyring::Entry> {
        keyring::Entry::new(SERVICE, account).map_err(|e| store_error("abrir la credencial", &e))
    }
}

impl SecretStore for KeyringStore {
    fn get(&self, account: &str) -> AppResult<Option<String>> {
        match Self::entry(account)?.get_password() {
            Ok(value) => Ok(Some(value)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(store_error("leer la credencial", &e)),
        }
    }

    fn set(&self, account: &str, value: &str) -> AppResult<()> {
        Self::entry(account)?
            .set_password(value)
            .map_err(|e| store_error("guardar la credencial", &e))
    }

    fn delete(&self, account: &str) -> AppResult<()> {
        match Self::entry(account)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(store_error("borrar la credencial", &e)),
        }
    }
}

/// Almacén en memoria para tests (no persiste nada).
#[derive(Debug, Default)]
pub struct MemoryStore {
    items: Mutex<HashMap<String, String>>,
    fail: Mutex<bool>,
}

impl MemoryStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Fuerza que todas las operaciones fallen (simula un almacén no disponible).
    pub fn set_failing(&self, failing: bool) {
        if let Ok(mut f) = self.fail.lock() {
            *f = failing;
        }
    }

    fn check(&self) -> AppResult<()> {
        if self.fail.lock().map(|f| *f).unwrap_or(false) {
            Err(AppError::Auth(
                "No se pudo acceder al almacén de credenciales del sistema: no disponible"
                    .to_string(),
            ))
        } else {
            Ok(())
        }
    }
}

impl SecretStore for MemoryStore {
    fn get(&self, account: &str) -> AppResult<Option<String>> {
        self.check()?;
        let items = self
            .items
            .lock()
            .map_err(|_| AppError::Internal("Almacén en memoria envenenado".to_string()))?;
        Ok(items.get(account).cloned())
    }

    fn set(&self, account: &str, value: &str) -> AppResult<()> {
        self.check()?;
        let mut items = self
            .items
            .lock()
            .map_err(|_| AppError::Internal("Almacén en memoria envenenado".to_string()))?;
        items.insert(account.to_string(), value.to_string());
        Ok(())
    }

    fn delete(&self, account: &str) -> AppResult<()> {
        self.check()?;
        let mut items = self
            .items
            .lock()
            .map_err(|_| AppError::Internal("Almacén en memoria envenenado".to_string()))?;
        items.remove(account);
        Ok(())
    }
}

/// Credencial de un servicio de scrobbling tal como se guarda en el almacén (JSON).
///
/// `secret` es el token de ListenBrainz o la clave de sesión de Last.fm; `username` solo
/// se usa para mostrarlo en la interfaz.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct StoredCredential {
    pub username: String,
    pub secret: String,
}

/// Lee y decodifica la credencial de `account`. Un valor ilegible se trata como ausente.
pub fn load_credential(
    store: &dyn SecretStore,
    account: &str,
) -> AppResult<Option<StoredCredential>> {
    Ok(store
        .get(account)?
        .and_then(|raw| serde_json::from_str::<StoredCredential>(&raw).ok()))
}

/// Codifica y guarda la credencial de `account`.
pub fn save_credential(
    store: &dyn SecretStore,
    account: &str,
    credential: &StoredCredential,
) -> AppResult<()> {
    let raw = serde_json::to_string(credential)
        .map_err(|e| AppError::Internal(format!("No se pudo serializar la credencial: {e}")))?;
    store.set(account, &raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_store_roundtrip() {
        let store = MemoryStore::new();
        assert_eq!(store.get("a").unwrap(), None);
        store.set("a", "x").unwrap();
        assert_eq!(store.get("a").unwrap().as_deref(), Some("x"));
        store.delete("a").unwrap();
        assert_eq!(store.get("a").unwrap(), None);
        // Borrar algo inexistente no falla.
        store.delete("a").unwrap();
    }

    #[test]
    fn credential_roundtrip_and_failure_is_auth_error() {
        let store = MemoryStore::new();
        let cred = StoredCredential {
            username: "maucx".to_string(),
            secret: "tok".to_string(),
        };
        save_credential(&store, ACCOUNT_LISTENBRAINZ, &cred).unwrap();
        assert_eq!(
            load_credential(&store, ACCOUNT_LISTENBRAINZ).unwrap(),
            Some(cred)
        );
        store.set_failing(true);
        let err = load_credential(&store, ACCOUNT_LISTENBRAINZ).unwrap_err();
        assert_eq!(err.code(), crate::error::ErrorCode::AuthError);
    }

    #[test]
    fn unreadable_credential_is_treated_as_missing() {
        let store = MemoryStore::new();
        store.set(ACCOUNT_LASTFM, "no-json").unwrap();
        assert_eq!(load_credential(&store, ACCOUNT_LASTFM).unwrap(), None);
    }
}
