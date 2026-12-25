//! Where checkpoints are kept: a JSON file behind a filesystem trait, or a git note.

use std::path::Path;
use std::rc::Rc;

use futures::future::LocalBoxFuture;
use serde::{Deserialize, Serialize};

use super::checkpoint::CheckpointData;
use super::platform::{Clock, Logger};
use crate::host::HostResult;

/// The filesystem operations checkpoints need.
pub trait FileSystem {
    /// The UTF-8 contents of a file.
    fn read_file<'a>(&'a self, path: &'a str) -> LocalBoxFuture<'a, HostResult<String>>;
    /// Create or replace a file.
    fn write_file<'a>(
        &'a self,
        path: &'a str,
        content: &'a str,
    ) -> LocalBoxFuture<'a, HostResult<()>>;
    /// Create a directory and its parents; succeeds if it exists.
    fn create_dir_all<'a>(&'a self, path: &'a str) -> LocalBoxFuture<'a, HostResult<()>>;
    /// Delete a file.
    fn remove_file<'a>(&'a self, path: &'a str) -> LocalBoxFuture<'a, HostResult<()>>;
    /// The names of a directory's entries.
    fn read_dir<'a>(&'a self, path: &'a str) -> LocalBoxFuture<'a, HostResult<Vec<String>>>;
}

/// A store holding at most one checkpoint.
pub trait CheckpointStorage {
    /// `file` or `git` for the built-in stores.
    fn kind(&self) -> &'static str;
    /// The stored checkpoint, or `None` when there is none that can be read.
    fn load(&self) -> LocalBoxFuture<'_, HostResult<Option<CheckpointData>>>;
    /// Set `data.updated_at` to now and store it.
    fn save<'a>(&'a self, data: &'a mut CheckpointData) -> LocalBoxFuture<'a, HostResult<()>>;
    /// Remove the checkpoint; succeeds if there is none.
    fn delete(&self) -> LocalBoxFuture<'_, HostResult<()>>;
    /// Whether a checkpoint is stored.
    fn exists(&self) -> LocalBoxFuture<'_, bool>;
}

fn parent_directory(path: &str) -> String {
    match Path::new(path).parent().and_then(Path::to_str) {
        Some("") | None => ".".to_owned(),
        Some(parent) => parent.to_owned(),
    }
}

/// A checkpoint in a JSON file, pretty printed with two spaces as 2.x wrote it.
pub struct FileStorage {
    path: String,
    fs: Rc<dyn FileSystem>,
    clock: Rc<dyn Clock>,
    logger: Rc<dyn Logger>,
}

impl FileStorage {
    /// A store at `path`, which the filesystem interprets.
    pub fn new(
        path: impl Into<String>,
        fs: Rc<dyn FileSystem>,
        clock: Rc<dyn Clock>,
        logger: Rc<dyn Logger>,
    ) -> Self {
        Self {
            path: path.into(),
            fs,
            clock,
            logger,
        }
    }

    /// The file's path.
    pub fn path(&self) -> &str {
        &self.path
    }

    async fn write(&self, data: &mut CheckpointData) -> HostResult<()> {
        self.fs
            .create_dir_all(&parent_directory(&self.path))
            .await?;
        data.updated_at = self.clock.timestamp();
        self.fs.write_file(&self.path, &data.to_file_text()).await
    }
}

impl CheckpointStorage for FileStorage {
    fn kind(&self) -> &'static str {
        "file"
    }

    fn load(&self) -> LocalBoxFuture<'_, HostResult<Option<CheckpointData>>> {
        Box::pin(async move {
            let content = self.fs.read_file(&self.path).await;
            Ok(content
                .ok()
                .and_then(|text| serde_json::from_str(&text).ok()))
        })
    }

    fn save<'a>(&'a self, data: &'a mut CheckpointData) -> LocalBoxFuture<'a, HostResult<()>> {
        Box::pin(async move {
            let written = self.write(data).await;
            if let Err(error) = &written {
                self.logger.warn(&format!(
                    "Failed to save checkpoint to {}: Error: {error}",
                    self.path
                ));
            }
            written
        })
    }

    fn delete(&self) -> LocalBoxFuture<'_, HostResult<()>> {
        Box::pin(async move {
            // A missing file is the state asked for.
            let _ = self.fs.remove_file(&self.path).await;
            Ok(())
        })
    }

    fn exists(&self) -> LocalBoxFuture<'_, bool> {
        Box::pin(async move {
            let Ok(content) = self.fs.read_file(&self.path).await else {
                return false;
            };
            serde_json::from_str::<serde_json::Value>(&content)
                .is_ok_and(|data| data.is_object() || data.is_array())
        })
    }
}

/// The shard files in `directory`, ordered by worker index; empty when the directory cannot be read.
pub async fn find_shards(fs: &dyn FileSystem, directory: &str) -> Vec<String> {
    let Ok(entries) = fs.read_dir(directory).await else {
        return Vec::new();
    };
    let mut shards: Vec<(i64, String)> = entries
        .iter()
        .filter_map(|entry| {
            let rest = entry.strip_prefix("checkpoint-worker-")?;
            let number = rest.strip_suffix(".json")?;
            let index = if number.bytes().all(|byte| byte.is_ascii_digit()) {
                number.parse().unwrap_or(-1)
            } else {
                -1
            };
            Some((
                index,
                format!("{}/{entry}", directory.trim_end_matches('/')),
            ))
        })
        .collect();
    shards.sort_by_key(|(index, _)| *index);
    shards.into_iter().map(|(_, path)| path).collect()
}

/// The git notes namespace for a results directory.
pub fn git_namespace(results_directory: &str) -> String {
    let flattened = results_directory.replace(['/', '\\'], "-");
    flattened.strip_prefix('.').unwrap_or(&flattened).to_owned()
}

/// Which store to create.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub enum CheckpointMode {
    File,
    Git,
    /// Git inside a repository that has a commit, otherwise a file.
    Auto,
}

#[cfg(not(target_arch = "wasm32"))]
pub use native::{GitStorage, NativeFileSystem, checkpoint_storage, git_commit};

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use std::io::Write;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};
    use std::rc::Rc;

    use futures::future::LocalBoxFuture;

    use super::{CheckpointData, CheckpointMode, CheckpointStorage, FileStorage, FileSystem};
    use crate::executor::platform::{Clock, Platform};
    use crate::host::{HostError, HostResult};

    fn failed(error: std::io::Error) -> HostError {
        HostError(error.to_string())
    }

    /// The local filesystem.
    #[derive(Debug, Clone, Copy, Default)]
    pub struct NativeFileSystem;

    impl FileSystem for NativeFileSystem {
        fn read_file<'a>(&'a self, path: &'a str) -> LocalBoxFuture<'a, HostResult<String>> {
            Box::pin(async move { std::fs::read_to_string(path).map_err(failed) })
        }

        fn write_file<'a>(
            &'a self,
            path: &'a str,
            content: &'a str,
        ) -> LocalBoxFuture<'a, HostResult<()>> {
            Box::pin(async move { std::fs::write(path, content).map_err(failed) })
        }

        fn create_dir_all<'a>(&'a self, path: &'a str) -> LocalBoxFuture<'a, HostResult<()>> {
            Box::pin(async move { std::fs::create_dir_all(path).map_err(failed) })
        }

        fn remove_file<'a>(&'a self, path: &'a str) -> LocalBoxFuture<'a, HostResult<()>> {
            Box::pin(async move { std::fs::remove_file(path).map_err(failed) })
        }

        fn read_dir<'a>(&'a self, path: &'a str) -> LocalBoxFuture<'a, HostResult<Vec<String>>> {
            Box::pin(async move {
                std::fs::read_dir(path)
                    .map_err(failed)?
                    .map(|entry| {
                        Ok(entry
                            .map_err(failed)?
                            .file_name()
                            .to_string_lossy()
                            .into_owned())
                    })
                    .collect()
            })
        }
    }

    /// Run git in `directory`, ignoring repository variables inherited from an enclosing git process.
    fn git(directory: &Path, args: &[&str], stdin: Option<&str>) -> HostResult<String> {
        let mut command = Command::new("git");
        command
            .current_dir(directory)
            .args(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for variable in [
            "GIT_DIR",
            "GIT_WORK_TREE",
            "GIT_INDEX_FILE",
            "GIT_COMMON_DIR",
        ] {
            command.env_remove(variable);
        }
        command.stdin(if stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        });
        let mut child = command.spawn().map_err(failed)?;
        if let (Some(text), Some(mut pipe)) = (stdin, child.stdin.take()) {
            pipe.write_all(text.as_bytes()).map_err(failed)?;
        }
        let output = child.wait_with_output().map_err(failed)?;
        if output.status.success() {
            Ok(String::from_utf8_lossy(&output.stdout).into_owned())
        } else {
            Err(HostError(
                String::from_utf8_lossy(&output.stderr).trim().to_owned(),
            ))
        }
    }

    /// The commit checked out in `directory`.
    pub fn git_commit(directory: &Path) -> Option<String> {
        git(directory, &["rev-parse", "HEAD"], None)
            .ok()
            .map(|commit| commit.trim().to_owned())
    }

    /// A checkpoint kept as a git note on `HEAD`, under `refs/notes/checkpoints/<namespace>`.
    pub struct GitStorage {
        namespace: String,
        root: PathBuf,
        clock: Rc<dyn Clock>,
    }

    impl GitStorage {
        /// A store in the repository at `root`.
        pub fn new(
            namespace: impl Into<String>,
            root: impl Into<PathBuf>,
            clock: Rc<dyn Clock>,
        ) -> Self {
            Self {
                namespace: namespace.into(),
                root: root.into(),
                clock,
            }
        }

        fn notes(&self, args: &[&str], stdin: Option<&str>) -> HostResult<String> {
            let reference = format!("--ref=refs/notes/checkpoints/{}", self.namespace);
            let mut all = vec!["notes", reference.as_str()];
            all.extend_from_slice(args);
            git(&self.root, &all, stdin)
        }

        fn available(&self) -> bool {
            git(&self.root, &["rev-parse", "--git-dir"], None).is_ok()
        }

        fn parse(content: &str) -> Option<CheckpointData> {
            serde_json::from_str(content).ok()
        }

        /// The checkpoint noted on `commit`.
        pub fn restore_from_commit(&self, commit: &str) -> Option<CheckpointData> {
            Self::parse(&self.notes(&["show", commit], None).ok()?)
        }

        /// Every checkpoint of the namespace, with the commit it is noted on.
        pub fn list_history(&self) -> Vec<(String, CheckpointData)> {
            let Ok(listing) = self.notes(&["list"], None) else {
                return Vec::new();
            };
            listing
                .lines()
                // Each line names the note object and then the commit it annotates.
                .filter_map(|line| line.split_whitespace().nth(1))
                .filter_map(|commit| Some((commit.to_owned(), self.restore_from_commit(commit)?)))
                .collect()
        }
    }

    impl CheckpointStorage for GitStorage {
        fn kind(&self) -> &'static str {
            "git"
        }

        fn load(&self) -> LocalBoxFuture<'_, HostResult<Option<CheckpointData>>> {
            Box::pin(async move {
                Ok(self
                    .notes(&["show"], None)
                    .ok()
                    .and_then(|content| Self::parse(&content)))
            })
        }

        fn save<'a>(&'a self, data: &'a mut CheckpointData) -> LocalBoxFuture<'a, HostResult<()>> {
            Box::pin(async move {
                // Outside a repository there is nowhere to save, which does not fail the execution.
                if !self.available() {
                    return Ok(());
                }
                data.updated_at = self.clock.timestamp();
                self.notes(&["add", "-f", "-F", "-"], Some(&data.to_file_text()))
                    .map(drop)
            })
        }

        fn delete(&self) -> LocalBoxFuture<'_, HostResult<()>> {
            Box::pin(async move {
                // Failing means there was no note.
                let _ = self.notes(&["remove"], None);
                Ok(())
            })
        }

        fn exists(&self) -> LocalBoxFuture<'_, bool> {
            Box::pin(async move { matches!(self.load().await, Ok(Some(_))) })
        }
    }

    /// The store for `mode`: `location` is a file path or a notes namespace, and `root` the repository, by default the current directory.
    pub fn checkpoint_storage(
        mode: CheckpointMode,
        location: &str,
        root: Option<&Path>,
        platform: &Platform,
    ) -> Rc<dyn CheckpointStorage> {
        let root = root.unwrap_or(Path::new("."));
        let use_git = match mode {
            CheckpointMode::Git => true,
            CheckpointMode::File => false,
            CheckpointMode::Auto => git_commit(root).is_some(),
        };
        if use_git {
            Rc::new(GitStorage::new(location, root, Rc::clone(&platform.clock)))
        } else {
            Rc::new(FileStorage::new(
                location,
                Rc::new(NativeFileSystem),
                Rc::clone(&platform.clock),
                Rc::clone(&platform.logger),
            ))
        }
    }
}
