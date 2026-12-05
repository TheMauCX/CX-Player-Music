//! Modelo unificado de errores de CX Player (contrato congelado en `docs/contracts/ipc.md`).

use serde::{ser::SerializeStruct, Deserialize, Serialize, Serializer};
use thiserror::Error;

/// Códigos estables de error serializados hacia el frontend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ErrorCode {
    IoError,
    OfflineUnavailable,
    DbError,
    NotFound,
    InvalidInput,
    AudioError,
    TagError,
    InternalError,
    /// v3: fallo de red en servicios opcionales (LRCLIB, Cover Art Archive, scrobbling).
    NetworkError,
    /// v3: credenciales ausentes, revocadas o rechazadas.
    AuthError,
    /// v4: fallo al instalar, verificar o ejecutar una herramienta externa (yt-dlp / motor JS).
    ToolError,
}

impl ErrorCode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::IoError => "IO_ERROR",
            Self::OfflineUnavailable => "OFFLINE_UNAVAILABLE",
            Self::DbError => "DB_ERROR",
            Self::NotFound => "NOT_FOUND",
            Self::InvalidInput => "INVALID_INPUT",
            Self::AudioError => "AUDIO_ERROR",
            Self::TagError => "TAG_ERROR",
            Self::InternalError => "INTERNAL_ERROR",
            Self::NetworkError => "NETWORK_ERROR",
            Self::AuthError => "AUTH_ERROR",
            Self::ToolError => "TOOL_ERROR",
        }
    }
}

/// Error principal devuelto por todos los comandos `#[tauri::command]`.
#[derive(Debug, Error)]
pub enum AppError {
    #[error("{0}")]
    Io(String),

    #[error("{0}")]
    OfflineUnavailable(String),

    #[error("{0}")]
    Db(String),

    #[error("{0}")]
    NotFound(String),

    #[error("{0}")]
    InvalidInput(String),

    #[error("{0}")]
    Audio(String),

    #[error("{0}")]
    Tag(String),

    #[error("{0}")]
    Internal(String),

    #[error("{0}")]
    Network(String),

    #[error("{0}")]
    Auth(String),

    #[error("{0}")]
    Tool(String),
}

impl AppError {
    pub const fn code(&self) -> ErrorCode {
        match self {
            Self::Io(_) => ErrorCode::IoError,
            Self::OfflineUnavailable(_) => ErrorCode::OfflineUnavailable,
            Self::Db(_) => ErrorCode::DbError,
            Self::NotFound(_) => ErrorCode::NotFound,
            Self::InvalidInput(_) => ErrorCode::InvalidInput,
            Self::Audio(_) => ErrorCode::AudioError,
            Self::Tag(_) => ErrorCode::TagError,
            Self::Internal(_) => ErrorCode::InternalError,
            Self::Network(_) => ErrorCode::NetworkError,
            Self::Auth(_) => ErrorCode::AuthError,
            Self::Tool(_) => ErrorCode::ToolError,
        }
    }
}

impl From<std::io::Error> for AppError {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err.to_string())
    }
}

impl Serialize for AppError {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut state = serializer.serialize_struct("AppError", 2)?;
        state.serialize_field("code", self.code().as_str())?;
        state.serialize_field("message", &self.to_string())?;
        state.end()
    }
}

pub type AppResult<T> = Result<T, AppError>;
