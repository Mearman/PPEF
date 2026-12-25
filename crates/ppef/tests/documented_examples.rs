//! The commands and files of the README quick start and the command line guide, run against the native binary, so what is documented works and decides something.
#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

const README: &str = include_str!("../../../README.md");
const GUIDE: &str = include_str!("../../../docs/cli.md");

/// The JSON block that follows the line naming `file`.
fn block(document: &str, file: &str) -> String {
    let mut lines = document.lines().skip_while(|line| {
        line.trim() != format!("`{file}`:") && line.trim() != format!("**{file}**:")
    });
    assert!(lines.next().is_some(), "no block named {file}");
    let body: Vec<&str> = lines
        .skip_while(|line| *line != "```json")
        .skip(1)
        .take_while(|line| *line != "```")
        .collect();
    body.join("\n")
}

fn scratch(name: &str) -> PathBuf {
    let directory = std::env::temp_dir().join(format!("ppef-{name}-{}", std::process::id()));
    if directory.exists() {
        fs::remove_dir_all(&directory).unwrap();
    }
    fs::create_dir_all(&directory).unwrap();
    directory
}

fn ppef(directory: &Path, args: &[&str]) {
    let output = Command::new(env!("CARGO_BIN_EXE_ppef"))
        .args(args)
        .current_dir(directory)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "ppef {args:?}: {}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn json(path: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

/// Run the quick start and return its directory and the results file it wrote.
fn quick_start(name: &str) -> (PathBuf, PathBuf) {
    let directory = scratch(name);
    for file in ["experiment.json", "case.json", "metrics.json"] {
        fs::write(directory.join(file), block(README, file)).unwrap();
    }
    ppef(&directory, &["validate", "experiment.json"]);
    ppef(&directory, &["run", "experiment.json"]);
    let results = fs::read_dir(directory.join("results"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| path.to_string_lossy().contains("-results-"))
        .expect("a results file");
    (directory, results)
}

#[test]
fn the_guide_follows_on_from_the_quick_start() {
    let (directory, results) = quick_start("guide");
    fs::copy(&results, directory.join("results.json")).unwrap();
    for file in ["claims.json", "metrics-config.json"] {
        fs::write(directory.join(file), block(GUIDE, file)).unwrap();
    }
    ppef(&directory, &["plan", "experiment.json"]);
    ppef(
        &directory,
        &["aggregate", "results.json", "-o", "aggregates.json"],
    );
    ppef(
        &directory,
        &[
            "evaluate",
            "results.json",
            "-t",
            "claims",
            "-c",
            "claims.json",
            "-o",
            "claims-out.json",
        ],
    );
    ppef(
        &directory,
        &[
            "evaluate",
            "results.json",
            "-t",
            "claims",
            "-c",
            "claims.json",
            "-f",
            "latex",
        ],
    );
    ppef(
        &directory,
        &[
            "evaluate",
            "aggregates.json",
            "-t",
            "metrics",
            "-c",
            "metrics-config.json",
            "-o",
            "metrics-out.json",
        ],
    );
    let claims = json(&directory.join("claims-out.json"));
    assert_eq!(
        claims["summary"]["passed"], claims["summary"]["total"],
        "{claims:#}"
    );
    let metrics = json(&directory.join("metrics-out.json"));
    assert_eq!(
        metrics["summary"]["passed"], metrics["summary"]["total"],
        "{metrics:#}"
    );
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn aggregate_never_overwrites_its_input() {
    let (directory, results) = quick_start("aggregate");
    let original = fs::read(&results).unwrap();
    for (input, output) in [
        ("results.json", "results-aggregates.json"),
        ("raw", "raw-aggregates.json"),
    ] {
        fs::write(directory.join(input), &original).unwrap();
        ppef(&directory, &["aggregate", input]);
        assert_eq!(
            fs::read(directory.join(input)).unwrap(),
            original,
            "{input}"
        );
        assert!(directory.join(output).exists(), "{output}");
        fs::remove_file(directory.join(output)).unwrap();
    }
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn a_closed_pipe_is_not_a_failure() {
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    let status = Command::new(env!("CARGO_BIN_EXE_ppef"))
        .arg("schema")
        .stdout(writer)
        .status()
        .unwrap();
    assert!(status.success(), "{status}");
}
