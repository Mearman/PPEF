//! The crate: `build` packs it as `cargo publish` would, and `smoke` unpacks the package, builds the program of `docs/rust.md` against it and installs its `ppef` command.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::docs;
use crate::run::checked;

fn io<T>(outcome: std::io::Result<T>, path: &Path) -> Result<T, String> {
    outcome.map_err(|error| format!("{}: {error}", path.display()))
}

fn cargo() -> Command {
    Command::new(env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned()))
}

/// Pack the crate and return the directory the package unpacks to.
fn build(root: &Path) -> Result<PathBuf, String> {
    let target = root.join("target/crate-package");
    if target.exists() {
        io(fs::remove_dir_all(&target), &target)?;
    }
    checked(
        cargo()
            .current_dir(root)
            .args([
                "package",
                "--package",
                "ppef",
                "--allow-dirty",
                "--target-dir",
            ])
            .arg(&target),
    )?;
    let packages = target.join("package");
    let archive = io(fs::read_dir(&packages), &packages)?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .find(|path| {
            path.extension()
                .is_some_and(|extension| extension == "crate")
        })
        .ok_or_else(|| format!("cargo wrote no package to {}", packages.display()))?;
    let name = archive
        .file_stem()
        .ok_or("the package has no name")?
        .to_owned();
    // Outside the repository, or cargo takes the unpacked crate for a stray member of this workspace.
    let unpacked = env::temp_dir().join(format!("ppef-crate-{}", std::process::id()));
    if unpacked.exists() {
        io(fs::remove_dir_all(&unpacked), &unpacked)?;
    }
    io(fs::create_dir_all(&unpacked), &unpacked)?;
    let file = archive.file_name().ok_or("the package has no name")?;
    io(fs::copy(&archive, unpacked.join(file)), &archive)?;
    // A relative name, since some `tar` builds read a drive letter as a remote host.
    checked(
        Command::new("tar")
            .current_dir(&unpacked)
            .arg("-xzf")
            .arg(file),
    )?;
    Ok(unpacked.join(name))
}

fn smoke(root: &Path) -> Result<(), String> {
    let package = build(root)?;
    // Outside the workspace, so that the consumer is a project of its own.
    let scratch = env::temp_dir().join(format!("ppef-crate-smoke-{}", std::process::id()));
    if scratch.exists() {
        io(fs::remove_dir_all(&scratch), &scratch)?;
    }
    let consumer = scratch.join("consumer");
    docs::extract(&root.join("docs/rust.md"), &consumer)?;
    let manifest = consumer.join("Cargo.toml");
    let mut text = io(fs::read_to_string(&manifest), &manifest)?;
    // A TOML literal string, so that Windows separators need no escaping.
    text.push_str(&format!(
        "\n[patch.crates-io]\nppef = {{ path = '{}' }}\n",
        package.display()
    ));
    io(fs::write(&manifest, text), &manifest)?;
    let shared = root.join("target/crate-smoke");
    checked(
        cargo()
            .current_dir(&consumer)
            .args(["run", "--quiet", "--target-dir"])
            .arg(&shared),
    )?;

    let installed = scratch.join("installed");
    checked(
        cargo()
            .args(["install", "--quiet", "--path"])
            .arg(&package)
            .arg("--root")
            .arg(&installed)
            .arg("--target-dir")
            .arg(&shared),
    )?;
    let ppef = installed
        .join("bin")
        .join(format!("ppef{}", env::consts::EXE_SUFFIX));
    checked(Command::new(&ppef).arg("--version"))?;
    checked(Command::new(&ppef).args(["schema"]))?;
    io(fs::remove_dir_all(&scratch), &scratch)
}

/// Run a task of the crate.
///
/// # Errors
/// A message naming the step that failed.
pub fn task(root: &Path, args: &[String]) -> Result<(), String> {
    match args.first().map(String::as_str) {
        Some("build") => build(root).map(|package| println!("{}", package.display())),
        Some("smoke") => smoke(root),
        _ => Err("usage: cargo xtask crate <build|smoke>".to_owned()),
    }
}
