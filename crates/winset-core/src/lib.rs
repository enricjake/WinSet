//! `winset-core`: the pure domain logic of WinSet, ported from the
//! Python app with byte-compatible data formats (see
//! `docs/RUST_REWRITE_PLAN.md` ADR-003).
//!
//! No Windows FFI and no GUI live here. Platform operations sit
//! behind the traits in this crate (`RegistryBackend` is defined by
//! `winset-windows` implementations; long-running work is described
//! by plain data) so everything here unit-tests anywhere.

pub mod platform;
pub mod preset;
pub mod profile;
pub mod settings;
pub mod theme;
pub mod validate;
pub mod value_text;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("validation failed: {0}")]
    Validation(String),
    #[error("parse error: {0}")]
    Parse(String),
    #[error("checksum mismatch (profile may be tampered or corrupted)")]
    ChecksumMismatch,
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("platform error: {0}")]
    Platform(String),
}

pub type CoreResult<T> = Result<T, CoreError>;
