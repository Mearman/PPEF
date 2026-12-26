//! All committed source is Rust. Everything else in the repository is a manifest, CI configuration, documentation or test data.

use std::path::Path;
use std::process::Command;

/// Extensions of Rust source, manifests and lockfiles, CI configuration, documentation and data.
const EXTENSIONS: [&str; 6] = ["rs", "toml", "lock", "yml", "json", "md"];

/// Files without a telling extension.
const FILES: [&str; 3] = [".gitattributes", ".gitignore", "LICENSE"];

/// Homebrew reads a tap's package manifest only as Ruby, so this one file is allowed by its path, not by its extension.
const FORMULA: &str = "Formula/ppef.rb";

/// `wasm-bindgen` attributes that carry JavaScript or TypeScript as text, written apart so that this list does not match itself.
const EMBEDDED: [&str; 2] = [
    concat!("inline", "_js"),
    concat!("typescript", "_custom_section"),
];

/// Why `path`, holding `content`, may not be committed.
fn violation(path: &str, content: &[u8]) -> Option<String> {
    if path == FORMULA {
        return None;
    }
    let path = Path::new(path);
    let name = path.file_name()?.to_str()?;
    let extension = path.extension().and_then(|extension| extension.to_str());
    if !FILES.contains(&name) && !extension.is_some_and(|one| EXTENSIONS.contains(&one)) {
        return Some("is not Rust, a manifest, CI configuration, documentation or data".to_owned());
    }
    if content.starts_with(b"#!") && !content.starts_with(b"#![") {
        return Some("is a script".to_owned());
    }
    if extension == Some("rs") {
        let text = String::from_utf8_lossy(content);
        if let Some(found) = EMBEDDED.iter().find(|found| text.contains(*found)) {
            return Some(format!("embeds another language with {found}"));
        }
    }
    None
}

/// Every violation among the files git tracks under `root`.
pub fn violations(root: &Path) -> Result<Vec<String>, String> {
    let output = Command::new("git")
        .current_dir(root)
        .args(["ls-files", "-z"])
        .output()
        .map_err(|error| format!("could not run git: {error}"))?;
    if !output.status.success() {
        return Err("git ls-files failed".to_owned());
    }
    let listing = String::from_utf8(output.stdout).map_err(|error| error.to_string())?;
    let mut found = Vec::new();
    for path in listing.split('\0').filter(|path| !path.is_empty()) {
        let file = root.join(path);
        // Deleted but not yet committed.
        if !file.exists() {
            continue;
        }
        let content = std::fs::read(&file).map_err(|error| format!("{path}: {error}"))?;
        if let Some(why) = violation(path, &content) {
            found.push(format!("{path} {why}"));
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::{violation, violations};

    #[test]
    fn the_repository_holds_only_rust_source() {
        let found = violations(&crate::root()).unwrap();
        assert!(found.is_empty(), "{}", found.join("\n"));
    }

    #[test]
    fn other_source_is_refused() {
        for path in [
            "a.ts",
            "a.d.ts",
            "a.js",
            "a.mjs",
            "a.py",
            "a.pyi",
            "a.sh",
            "a.rb",
            "Formula/other.rb",
            ".husky/pre-commit",
        ] {
            assert!(violation(path, b"").is_some(), "{path}");
        }
        assert!(violation("a.md", b"#!/bin/sh\n").is_some());
        let embedded = format!("#[wasm_bindgen({} = \"\")]", super::EMBEDDED[0]);
        assert!(violation("a.rs", embedded.as_bytes()).is_some());
        assert!(violation("src/a.rs", b"#![cfg(unix)]\n").is_none());
        assert!(violation("Cargo.lock", b"").is_none());
    }
}
