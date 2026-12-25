//! What the executor needs from its environment, and the `std` implementations of it.

use std::rc::Rc;

use futures::future::LocalBoxFuture;
use indexmap::IndexMap;

use super::memory::MemoryProbe;
use super::runner::SchemaCompiler;

/// Wall-clock and monotonic time.
pub trait Clock {
    /// Milliseconds since the Unix epoch.
    fn epoch_ms(&self) -> f64;

    /// Milliseconds since an arbitrary fixed origin; never decreases.
    fn monotonic_ms(&self) -> f64;

    /// The current time in the format of ECMAScript `Date.prototype.toISOString`.
    fn timestamp(&self) -> String {
        iso_timestamp(self.epoch_ms())
    }
}

/// Format milliseconds since the Unix epoch as `YYYY-MM-DDTHH:MM:SS.sssZ`.
pub fn iso_timestamp(epoch_ms: f64) -> String {
    // Truncation towards negative infinity matches `Date`, which holds whole milliseconds.
    let millis = epoch_ms.floor() as i64;
    let days = millis.div_euclid(86_400_000);
    let day_ms = millis.rem_euclid(86_400_000);
    // Civil date from a day count (Howard Hinnant's `civil_from_days`).
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        day_ms / 3_600_000,
        day_ms / 60_000 % 60,
        day_ms / 1000 % 60,
        day_ms % 1000
    )
}

/// Delays, used for timeouts.
pub trait Timer {
    /// A future that completes after `ms` milliseconds. Dropping it cancels the delay.
    fn sleep(&self, ms: u64) -> LocalBoxFuture<'static, ()>;
}

/// The sink for diagnostic messages.
pub trait Logger {
    /// Detail of interest when investigating.
    fn debug(&self, _message: &str) {}
    /// Progress of interest to a user.
    fn info(&self, _message: &str) {}
    /// Something went wrong without stopping the operation.
    fn warn(&self, _message: &str) {}
}

/// A logger that discards everything.
#[derive(Debug, Clone, Copy, Default)]
pub struct NullLogger;

impl Logger for NullLogger {}

/// The state of the source tree a run was made from.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GitState {
    pub commit: Option<String>,
    pub dirty: bool,
}

/// The facts recorded in a result's provenance.
pub trait ProvenanceSource {
    /// `platform` and `arch` in Node's naming, plus language-specific entries such as `nodeVersion`.
    fn runtime(&self) -> IndexMap<String, String>;

    /// The current commit and whether the tree has uncommitted changes.
    fn git_state(&self) -> GitState;
}

/// The environment of an [`Executor`](super::Executor). Bindings build this from their own implementations.
#[derive(Clone)]
pub struct Platform {
    pub clock: Rc<dyn Clock>,
    pub timer: Rc<dyn Timer>,
    pub provenance: Rc<dyn ProvenanceSource>,
    /// Without a probe, memory is neither monitored nor recorded.
    pub memory: Option<Rc<dyn MemoryProbe>>,
    /// Required only when a JSON schema is configured.
    pub schemas: Option<Rc<dyn SchemaCompiler>>,
    pub logger: Rc<dyn Logger>,
    /// The memory limit of the process in megabytes, from which the default emergency threshold derives; 2.x read it from `MEMORY_LIMIT_MB`.
    pub memory_limit_mb: Option<f64>,
}

#[cfg(not(target_arch = "wasm32"))]
pub use native::{NativeProvenance, StderrLogger, SystemClock, ThreadTimer};

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use std::path::PathBuf;
    use std::process::Command;
    use std::rc::Rc;
    use std::sync::{OnceLock, mpsc};
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

    use futures::channel::oneshot;
    use futures::future::LocalBoxFuture;
    use indexmap::IndexMap;

    use super::{Clock, GitState, Logger, Platform, ProvenanceSource, Timer};
    use crate::executor::memory::SysinfoMemoryProbe;

    /// The operating system clocks.
    #[derive(Debug, Clone, Copy, Default)]
    pub struct SystemClock;

    impl Clock for SystemClock {
        fn epoch_ms(&self) -> f64 {
            match SystemTime::now().duration_since(UNIX_EPOCH) {
                Ok(after) => after.as_secs_f64() * 1000.0,
                Err(before) => -before.duration().as_secs_f64() * 1000.0,
            }
        }

        fn monotonic_ms(&self) -> f64 {
            static ORIGIN: OnceLock<Instant> = OnceLock::new();
            ORIGIN.get_or_init(Instant::now).elapsed().as_secs_f64() * 1000.0
        }
    }

    /// A timer that needs no async runtime: each delay is a thread that ends early when the delay is dropped.
    #[derive(Debug, Clone, Copy, Default)]
    pub struct ThreadTimer;

    impl Timer for ThreadTimer {
        fn sleep(&self, ms: u64) -> LocalBoxFuture<'static, ()> {
            let (done, finished) = oneshot::channel::<()>();
            let (cancel, cancelled) = mpsc::channel::<()>();
            std::thread::spawn(move || {
                if cancelled.recv_timeout(Duration::from_millis(ms))
                    == Err(mpsc::RecvTimeoutError::Timeout)
                {
                    // The receiver is gone when the delay was dropped in the meantime, which needs no action.
                    let _ = done.send(());
                }
            });
            Box::pin(async move {
                let _cancel_on_drop = cancel;
                let _ = finished.await;
            })
        }
    }

    /// Writes warnings to standard error and the rest to standard output, like the 2.x console logger.
    #[derive(Debug, Clone, Copy, Default)]
    pub struct StderrLogger;

    impl Logger for StderrLogger {
        fn debug(&self, message: &str) {
            println!("{message}");
        }

        fn info(&self, message: &str) {
            println!("{message}");
        }

        fn warn(&self, message: &str) {
            eprintln!("{message}");
        }
    }

    /// Provenance of the running process, with git read from `directory` or the current directory.
    #[derive(Debug, Clone, Default)]
    pub struct NativeProvenance {
        pub directory: Option<PathBuf>,
    }

    impl NativeProvenance {
        fn git(&self, args: &[&str]) -> Option<String> {
            let mut command = Command::new("git");
            command.args(args);
            if let Some(directory) = &self.directory {
                command.current_dir(directory);
            }
            let output = command.output().ok()?;
            output
                .status
                .success()
                .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
        }
    }

    impl ProvenanceSource for NativeProvenance {
        fn runtime(&self) -> IndexMap<String, String> {
            let platform = match std::env::consts::OS {
                "macos" => "darwin",
                "windows" => "win32",
                other => other,
            };
            let arch = match std::env::consts::ARCH {
                "aarch64" => "arm64",
                "x86_64" => "x64",
                "x86" => "ia32",
                other => other,
            };
            IndexMap::from([
                ("platform".to_owned(), platform.to_owned()),
                ("arch".to_owned(), arch.to_owned()),
            ])
        }

        fn git_state(&self) -> GitState {
            let Some(commit) = self.git(&["rev-parse", "HEAD"]) else {
                return GitState::default();
            };
            GitState {
                commit: Some(commit.trim().to_owned()),
                dirty: self
                    .git(&["status", "--porcelain"])
                    .is_some_and(|status| !status.is_empty()),
            }
        }
    }

    impl Platform {
        /// The `std` environment, without a schema compiler.
        pub fn native() -> Self {
            Self {
                clock: Rc::new(SystemClock),
                timer: Rc::new(ThreadTimer),
                provenance: Rc::new(NativeProvenance::default()),
                memory: Some(Rc::new(SysinfoMemoryProbe::new())),
                schemas: None,
                logger: Rc::new(StderrLogger),
                memory_limit_mb: std::env::var("MEMORY_LIMIT_MB")
                    .ok()
                    .and_then(|limit| limit.trim().parse().ok()),
            }
        }
    }
}
