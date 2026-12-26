//! Shim YAML : [serde-saphyr] (Rust sûr, maintenu, sans `unsafe`) remplace
//! `serde_yaml_ng` (RUSTSEC-2024-0449 via `unsafe-libyaml`).
//! Options choisies pour conserver la sémantique que le code attend :
//! - `strict_booleans` : seuls `true`/`false` (et majuscules) sont booléens —
//!   `y`, `yes`, `n`, `no`, `on`, `off` non quotés restent des chaînes ;
//! - `null_as_string` : un scalaire nul implicite (``, `~`, `null`) remplit un
//!   champ `String` avec son texte, comme `serde_yaml` le faisait.
pub use serde_saphyr::{DeserializeError, SerializeError};

/// Valeur dynamique (lecture de config sans type cible) — même surface
/// `get()` / `as_str()` que l'ancien `crate::yaml::Value`.
pub type Value = serde_json::Value;

pub fn from_str<T: serde::de::DeserializeOwned>(s: &str) -> Result<T, DeserializeError> {
    let opts = serde_saphyr::options! { strict_booleans: true, null_as_string: true };
    serde_saphyr::from_str_with_options(s, opts)
}

pub fn to_string<T: serde::Serialize>(v: &T) -> Result<String, SerializeError> {
    serde_saphyr::to_string(v)
}
