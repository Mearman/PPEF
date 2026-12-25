//! The consumer programs written in the documentation. The installed packages are tested by running them, so the documented code is the tested code.

use std::fs;
use std::path::Path;

/// Write every fenced block of `document` whose info string carries `file=<name>` into `directory`, and return the names written.
///
/// # Errors
/// A message when the document cannot be read, a file cannot be written or the document has no such block.
pub fn extract(document: &Path, directory: &Path) -> Result<Vec<String>, String> {
    let text = fs::read_to_string(document).map_err(|e| format!("{}: {e}", document.display()))?;
    let blocks = blocks(&text);
    if blocks.is_empty() {
        return Err(format!("{} has no file= blocks", document.display()));
    }
    let mut names = Vec::new();
    for (name, body) in blocks {
        let path = directory.join(&name);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        fs::write(&path, body).map_err(|e| format!("{}: {e}", path.display()))?;
        names.push(name);
    }
    Ok(names)
}

fn blocks(text: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let mut open: Option<(Option<String>, String)> = None;
    for line in text.lines() {
        match open.as_mut() {
            Some((_, _)) if line.trim_end() == "```" => {
                if let Some((Some(name), body)) = open.take() {
                    found.push((name, body));
                }
            }
            Some((_, body)) => {
                body.push_str(line);
                body.push('\n');
            }
            None => {
                if let Some(info) = line.strip_prefix("```") {
                    let name = info
                        .split_whitespace()
                        .find_map(|word| word.strip_prefix("file="))
                        .map(str::to_owned);
                    open = Some((name, String::new()));
                }
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::blocks;

    #[test]
    fn only_named_blocks_are_extracted() {
        let text = "```js file=a.mjs\nx\n```\n```sh\n```\n```py file=b/c.py\ny\nz\n```\n";
        assert_eq!(
            blocks(text),
            [
                ("a.mjs".to_owned(), "x\n".to_owned()),
                ("b/c.py".to_owned(), "y\nz\n".to_owned())
            ]
        );
    }
}
