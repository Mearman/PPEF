//! Deterministic run identifiers: SHA-256 over RFC 8785 canonical JSON.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

pub use crate::json::canonicalize;

/// The components a run identifier is derived from. Absent optional fields take no part in the hash.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct RunIdInputs {
    pub sut_id: String,
    pub case_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seed: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub config_hash: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repetition: Option<f64>,
}

/// The first `length` hexadecimal characters of the SHA-256 digest of `text`.
pub(crate) fn sha256_hex_prefix(text: &str, length: usize) -> String {
    let mut hex: String = Sha256::digest(text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    hex.truncate(length);
    hex
}

/// The 16 character run identifier of `inputs`.
pub fn generate_run_id(inputs: &RunIdInputs) -> String {
    let mut object = serde_json::Map::new();
    object.insert("sutId".to_owned(), Value::from(inputs.sut_id.as_str()));
    object.insert("caseId".to_owned(), Value::from(inputs.case_id.as_str()));
    // A non-finite number converts to `null`, as canonicalisation requires.
    if let Some(seed) = inputs.seed {
        object.insert("seed".to_owned(), Value::from(seed));
    }
    if let Some(hash) = &inputs.config_hash {
        object.insert("configHash".to_owned(), Value::from(hash.as_str()));
    }
    if let Some(repetition) = inputs.repetition {
        object.insert("repetition".to_owned(), Value::from(repetition));
    }
    sha256_hex_prefix(&canonicalize(&Value::Object(object)), 16)
}

/// The 8 character hash of a configuration object.
pub fn generate_config_hash(config: &Value) -> String {
    sha256_hex_prefix(&canonicalize(config), 8)
}

/// Whether `run_id` is the identifier of `inputs`.
pub fn validate_run_id(run_id: &str, inputs: &RunIdInputs) -> bool {
    run_id == generate_run_id(inputs)
}

/// The result of checking the format of a run identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct ParsedRunId {
    /// Whether the text is 16 hexadecimal characters.
    pub valid: bool,
    /// Length in UTF-16 code units.
    pub length: usize,
}

/// Check the format of a run identifier. Identifiers are hashes, so nothing else can be recovered.
pub fn parse_run_id(run_id: &str) -> ParsedRunId {
    let length = run_id.encode_utf16().count();
    let valid = length == 16 && run_id.bytes().all(|byte| byte.is_ascii_hexdigit());
    ParsedRunId { valid, length }
}
