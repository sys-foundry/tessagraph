//! YAML shim: [serde-saphyr] (safe Rust, maintained, no `unsafe`) replaces
//! `serde_yaml_ng` (RUSTSEC-2024-0449 via `unsafe-libyaml`).
//! Options chosen to preserve the semantics the code expects:
//! - `strict_booleans`: only `true`/`false` (and uppercase) are booleans —
//!   unquoted `y`, `yes`, `n`, `no`, `on`, `off` remain strings;
//! - `null_as_string` : un scalaire nul implicite (``, `~`, `null`) remplit un
//!   a `String` field with its text, as `serde_yaml` did.
pub use serde_saphyr::{DeserializeError, SerializeError};

/// Dynamic value (config reading without a target type) — same surface
/// `get()` / `as_str()` que l'ancien `crate::yaml::Value`.
pub type Value = serde_json::Value;

pub fn from_str<T: serde::de::DeserializeOwned>(s: &str) -> Result<T, DeserializeError> {
    let opts = serde_saphyr::options! { strict_booleans: true, null_as_string: true };
    serde_saphyr::from_str_with_options(s, opts)
}

pub fn to_string<T: serde::Serialize>(v: &T) -> Result<String, SerializeError> {
    serde_saphyr::to_string(v)
}
