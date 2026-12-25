//! The native `ppef` binary.

use std::process::ExitCode;

use futures::executor::block_on;
use ppef::cli::{NativeHost, StdConsole, run_cli};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // An unreadable working directory leaves relative paths relative, which the filesystem reports.
    let directory = std::env::current_dir().unwrap_or_default();
    let host = NativeHost::new(StdConsole, directory);
    ExitCode::from(block_on(run_cli::<serde_json::Value>(&args, &host)))
}
