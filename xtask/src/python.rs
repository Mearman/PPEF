//! The python package.

use std::path::Path;

/// Run a task of the package.
///
/// # Errors
/// A message naming the step that failed.
pub fn task(_root: &Path, _args: &[String]) -> Result<(), String> {
    Err("not yet written".to_owned())
}
