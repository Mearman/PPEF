//! The Python package: `build` makes the wheel with generated type stubs, and `smoke` installs it into a fresh virtual environment and runs the programs of `docs/python.md` against it.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::docs;
use crate::run::checked;

/// The type checker the documented programs are checked with, against the generated stubs.
const TYPE_CHECKER: &str = "mypy==1.19.1";

/// What the wheel must hold besides the extension itself.
const TYPING_FILES: [&str; 2] = ["ppef/__init__.pyi", "ppef/py.typed"];

/// The interpreter that makes the virtual environment.
const PYTHON: &str = if cfg!(windows) { "python" } else { "python3" };

fn io<T>(outcome: std::io::Result<T>, path: &Path) -> Result<T, String> {
    outcome.map_err(|error| format!("{}: {error}", path.display()))
}

/// Make `directory` exist and be empty, so that nothing from an earlier run can pass for this one's.
fn fresh(directory: &Path) -> Result<(), String> {
    if directory.exists() {
        io(fs::remove_dir_all(directory), directory)?;
    }
    io(fs::create_dir_all(directory), directory)
}

/// Build the wheel and return its path.
fn build(root: &Path) -> Result<PathBuf, String> {
    let out = root.join("target/python-wheels");
    fresh(&out)?;
    checked(
        Command::new("maturin")
            .args(["build", "--release", "--generate-stubs", "--manifest-path"])
            .arg(root.join("crates/ppef/Cargo.toml"))
            .arg("--out")
            .arg(&out),
    )?;
    for entry in io(fs::read_dir(&out), &out)? {
        let path = io(entry, &out)?.path();
        if path.extension().is_some_and(|extension| extension == "whl") {
            require_typing_files(&path)?;
            return Ok(path);
        }
    }
    Err(format!("maturin wrote no wheel to {}", out.display()))
}

fn require_typing_files(wheel: &Path) -> Result<(), String> {
    let listing = Command::new(PYTHON)
        .args(["-m", "zipfile", "-l"])
        .arg(wheel)
        .output()
        .map_err(|error| format!("could not run {PYTHON}: {error}"))?;
    if !listing.status.success() {
        return Err(format!("could not list {}", wheel.display()));
    }
    let listing = String::from_utf8_lossy(&listing.stdout);
    match TYPING_FILES
        .iter()
        .find(|file| !listing.lines().any(|line| line.starts_with(*file)))
    {
        Some(missing) => Err(format!("{} lacks {missing}", wheel.display())),
        None => Ok(()),
    }
}

/// An executable of the virtual environment.
fn installed(environment: &Path, name: &str) -> PathBuf {
    if cfg!(windows) {
        environment.join("Scripts").join(format!("{name}.exe"))
    } else {
        environment.join("bin").join(name)
    }
}

fn smoke(root: &Path) -> Result<(), String> {
    let wheel = build(root)?;
    // Outside the source tree's packages, so that only the installed wheel can be imported.
    let scratch = root.join("target/python-smoke");
    fresh(&scratch)?;
    let environment = scratch.join("environment");
    checked(Command::new(PYTHON).args(["-m", "venv"]).arg(&environment))?;
    let python = installed(&environment, "python");
    checked(
        Command::new(&python)
            .args(["-m", "pip", "install", "--quiet", TYPE_CHECKER])
            .arg(&wheel),
    )?;

    let consumer = scratch.join("consumer");
    let names = docs::extract(&root.join("docs/python.md"), &consumer)?;
    let run = |program: &Path, args: &[&str]| {
        checked(
            Command::new(program)
                .args(args)
                .current_dir(&consumer)
                .env_remove("PYTHONPATH"),
        )
    };
    let programs: Vec<&str> = names
        .iter()
        .map(String::as_str)
        .filter(|name| name.ends_with(".py"))
        .collect();
    run(&python, &[&["-m", "mypy"][..], &programs].concat())?;

    let ppef = installed(&environment, "ppef");
    run(&ppef, &["--version"])?;
    run(&ppef, &["validate", "experiment.json"])?;
    run(&ppef, &["run", "experiment.json", "-j", "2"])?;
    run(&python, &["check_results.py"])?;
    let results = consumer.join("results");
    fresh(&results)?;
    run(&ppef, &["run", "experiment.json", "--unsafe-in-process"])?;
    run(&python, &["check_results.py"])?;
    run(&python, &["library.py"])?;

    match run(&ppef, &["validate", "missing.json"]) {
        Ok(()) => Err("ppef succeeded on a configuration that does not exist".to_owned()),
        Err(_) => Ok(()),
    }
}

/// Run a task of the package.
///
/// # Errors
/// A message naming the step that failed.
pub fn task(root: &Path, args: &[String]) -> Result<(), String> {
    match args.first().map(String::as_str) {
        Some("build") => build(root).map(|wheel| println!("{}", wheel.display())),
        Some("smoke") => smoke(root),
        _ => Err("usage: cargo xtask python <build|smoke>".to_owned()),
    }
}
