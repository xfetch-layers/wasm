//! Argument decoding shared by the provider operations.

use serde::de::DeserializeOwned;
use serde_json::Value;

/// Deserializes the provider `args` object for one operation.
pub(super) fn parse<T: DeserializeOwned>(operation: &str, raw: &Value) -> Result<T, String> {
    serde_json::from_value(raw.clone())
        .map_err(|err| format!("invalid arguments for '{}': {}", operation, err))
}
