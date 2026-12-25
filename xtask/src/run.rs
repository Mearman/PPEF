//! Running external commands.

use std::process::Command;

/// Run a command to completion.
///
/// # Errors
/// A message naming the command when it cannot start or does not succeed.
pub fn checked(command: &mut Command) -> Result<(), String> {
    let status = command
        .status()
        .map_err(|error| format!("could not run {command:?}: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{command:?} failed with {status}"))
    }
}
