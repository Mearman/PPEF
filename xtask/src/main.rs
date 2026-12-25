//! Repository tasks: `cargo xtask <task>`. Each builds one distributable package and tests the built artefact the way a consumer installs it.

use std::path::PathBuf;
use std::process::ExitCode;

mod docs;
mod npm;
mod python;
mod run;

/// The repository root.
fn root() -> PathBuf {
    let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    path.pop();
    path
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let root = root();
    let outcome = match args.first().map(String::as_str) {
        Some("npm") => npm::task(&root, &args[1..]),
        Some("python") => python::task(&root, &args[1..]),
        _ => Err("usage: cargo xtask <npm|python> <build|smoke>".to_owned()),
    };
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("xtask: {message}");
            ExitCode::FAILURE
        }
    }
}
