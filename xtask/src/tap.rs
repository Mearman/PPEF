//! The Homebrew formula and Scoop manifest that make this repository a tap and a bucket. Both point at the archives of one GitHub release.

use std::path::Path;

use serde_json::json;
use sha2::{Digest, Sha256};

const REPOSITORY: &str = "https://github.com/Mearman/PPEF";
const FORMULA: &str = "Formula/ppef.rb";
const BUCKET: &str = "bucket/ppef.json";

/// The Windows targets, each with Scoop's name for its architecture.
const WINDOWS: [(&str, &str); 2] = [
    ("64bit", "x86_64-pc-windows-msvc"),
    ("arm64", "aarch64-pc-windows-msvc"),
];

/// `cargo xtask tap <version> <directory>`: point both manifests at the release `version`, whose archives are in `directory`.
pub fn task(root: &Path, args: &[String]) -> Result<(), String> {
    let [version, directory] = args else {
        return Err("usage: cargo xtask tap <version> <directory of release archives>".to_owned());
    };
    let directory = Path::new(directory);
    let checksum = |archive: &str| -> Result<String, String> {
        let file = directory.join(archive);
        let bytes = std::fs::read(&file).map_err(|error| format!("{}: {error}", file.display()))?;
        Ok(Sha256::digest(bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect())
    };
    let path = root.join(FORMULA);
    let formula = std::fs::read_to_string(&path).map_err(|error| format!("{FORMULA}: {error}"))?;
    write(
        root,
        FORMULA,
        &updated_formula(&formula, version, checksum)?,
    )?;
    write(root, BUCKET, &manifest(version, checksum)?)
}

fn write(root: &Path, file: &str, content: &str) -> Result<(), String> {
    std::fs::write(root.join(file), content).map_err(|error| format!("{file}: {error}"))
}

/// `formula` with its version set to `version` and each checksum set to that of the archive named by the `url` line above it.
fn updated_formula(
    formula: &str,
    version: &str,
    checksum: impl Fn(&str) -> Result<String, String>,
) -> Result<String, String> {
    let mut archive = None;
    let mut updated = String::new();
    for line in formula.lines() {
        let code = line.trim_start();
        let indent = &line[..line.len() - code.len()];
        if code.starts_with("version \"") {
            updated.push_str(&format!("{indent}version \"{version}\"\n"));
            continue;
        }
        if code.starts_with("url \"") {
            let name = code.trim_end_matches('"').rsplit('/').next();
            archive = name.map(|name| name.replace("#{version}", version));
        }
        if code.starts_with("sha256 \"") {
            let archive = archive
                .take()
                .ok_or_else(|| format!("{FORMULA}: a sha256 has no url above it"))?;
            updated.push_str(&format!("{indent}sha256 \"{}\"\n", checksum(&archive)?));
            continue;
        }
        updated.push_str(line);
        updated.push('\n');
    }
    Ok(updated)
}

/// The Scoop manifest of the release `version`.
fn manifest(
    version: &str,
    checksum: impl Fn(&str) -> Result<String, String>,
) -> Result<String, String> {
    let mut architecture = serde_json::Map::new();
    for (name, target) in WINDOWS {
        let archive = format!("ppef-{version}-{target}.zip");
        let entry = json!({
            "url": format!("{REPOSITORY}/releases/download/v{version}/{archive}"),
            "hash": checksum(&archive)?,
        });
        architecture.insert(name.to_owned(), entry);
    }
    let manifest = json!({
        "version": version,
        "description": "Claim-driven, deterministic evaluation framework for experiments",
        "homepage": REPOSITORY,
        "license": "MIT",
        "architecture": architecture,
        "bin": "ppef.exe",
    });
    let text = serde_json::to_string_pretty(&manifest).map_err(|error| error.to_string())?;
    Ok(text + "\n")
}

#[cfg(test)]
mod tests {
    use super::{FORMULA, manifest, updated_formula};

    #[test]
    fn each_checksum_follows_the_url_above_it() {
        let formula = std::fs::read_to_string(crate::root().join(FORMULA)).unwrap();
        let updated =
            updated_formula(&formula, "9.8.7", |archive| Ok(format!("of {archive}"))).unwrap();
        assert!(updated.contains("version \"9.8.7\""));
        for target in [
            "aarch64-apple-darwin",
            "x86_64-apple-darwin",
            "aarch64-unknown-linux-gnu",
            "x86_64-unknown-linux-gnu",
        ] {
            assert!(
                updated.contains(&format!("sha256 \"of ppef-9.8.7-{target}.tar.gz\"")),
                "{target}"
            );
        }
        assert_eq!(updated.lines().count(), formula.lines().count());
    }

    #[test]
    fn a_missing_archive_is_an_error() {
        assert!(manifest("9.8.7", |archive| Err(archive.to_owned())).is_err());
    }
}
