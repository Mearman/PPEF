//! Memory monitoring of the executing process.

use std::cell::Cell;
use std::rc::Rc;

use serde::{Deserialize, Serialize};

use super::platform::{Clock, Logger};

const BYTES_PER_MB: f64 = 1024.0 * 1024.0;

/// The memory limit assumed when the host states none.
const DEFAULT_MEMORY_LIMIT_MB: f64 = 16_384.0;

/// Raw memory figures from the host, in bytes. A figure the host does not have is zero.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MemoryUsage {
    pub rss_bytes: f64,
    pub heap_total_bytes: f64,
    pub heap_used_bytes: f64,
    pub external_bytes: f64,
    pub array_buffers_bytes: f64,
}

/// The source of memory figures.
pub trait MemoryProbe {
    /// The current usage.
    fn usage(&self) -> MemoryUsage;
}

/// Memory usage statistics.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct MemoryStats {
    pub rss_bytes: f64,
    pub heap_total_bytes: f64,
    pub heap_used_bytes: f64,
    pub external_bytes: f64,
    pub array_buffers_bytes: f64,
    pub rss_mb: f64,
    /// Zero when the host reports no heap.
    pub heap_usage_percent: f64,
    /// Milliseconds since the monitor was created.
    pub timestamp: f64,
}

/// How close memory usage is to exhaustion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub enum MemoryWarningLevel {
    Normal,
    Warning,
    Critical,
    Emergency,
}

/// The emergency threshold for a memory limit: 80% of it, assuming 16 GB when the limit is absent, zero or not a number.
pub fn emergency_threshold_mb(limit_mb: Option<f64>) -> f64 {
    let limit = limit_mb
        .filter(|value| *value != 0.0 && !value.is_nan())
        .unwrap_or(DEFAULT_MEMORY_LIMIT_MB);
    (limit * 0.8).floor()
}

/// Thresholds of a [`MemoryMonitor`], in megabytes of resident memory. A level without a threshold is never reported.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MemoryMonitorConfig {
    pub warning_threshold_mb: Option<f64>,
    pub critical_threshold_mb: Option<f64>,
    pub emergency_threshold_mb: f64,
    pub verbose: bool,
}

impl Default for MemoryMonitorConfig {
    fn default() -> Self {
        Self {
            warning_threshold_mb: Some(1024.0),
            critical_threshold_mb: Some(2048.0),
            emergency_threshold_mb: emergency_threshold_mb(None),
            verbose: false,
        }
    }
}

/// Tracks memory usage and reports changes of warning level.
pub struct MemoryMonitor {
    config: MemoryMonitorConfig,
    probe: Rc<dyn MemoryProbe>,
    clock: Rc<dyn Clock>,
    logger: Rc<dyn Logger>,
    level: Cell<MemoryWarningLevel>,
    start_ms: f64,
}

/// The outcome of [`MemoryMonitor::check`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MemoryCheck {
    pub level: MemoryWarningLevel,
    pub stats: MemoryStats,
    /// Whether the level differs from that of the previous check.
    pub changed: bool,
}

impl MemoryMonitor {
    /// A monitor whose level starts at normal.
    pub fn new(
        config: MemoryMonitorConfig,
        probe: Rc<dyn MemoryProbe>,
        clock: Rc<dyn Clock>,
        logger: Rc<dyn Logger>,
    ) -> Self {
        let start_ms = clock.monotonic_ms();
        Self {
            config,
            probe,
            clock,
            logger,
            level: Cell::new(MemoryWarningLevel::Normal),
            start_ms,
        }
    }

    /// The thresholds in force.
    pub fn config(&self) -> &MemoryMonitorConfig {
        &self.config
    }

    /// Current statistics.
    pub fn stats(&self) -> MemoryStats {
        let usage = self.probe.usage();
        MemoryStats {
            rss_bytes: usage.rss_bytes,
            heap_total_bytes: usage.heap_total_bytes,
            heap_used_bytes: usage.heap_used_bytes,
            external_bytes: usage.external_bytes,
            array_buffers_bytes: usage.array_buffers_bytes,
            rss_mb: usage.rss_bytes / BYTES_PER_MB,
            heap_usage_percent: if usage.heap_total_bytes > 0.0 {
                usage.heap_used_bytes / usage.heap_total_bytes * 100.0
            } else {
                0.0
            },
            timestamp: self.clock.monotonic_ms() - self.start_ms,
        }
    }

    /// The level of `stats`.
    pub fn warning_level(&self, stats: &MemoryStats) -> MemoryWarningLevel {
        let reached = |threshold: Option<f64>| threshold.is_some_and(|limit| stats.rss_mb >= limit);
        if reached(Some(self.config.emergency_threshold_mb)) {
            MemoryWarningLevel::Emergency
        } else if reached(self.config.critical_threshold_mb) {
            MemoryWarningLevel::Critical
        } else if reached(self.config.warning_threshold_mb) {
            MemoryWarningLevel::Warning
        } else {
            MemoryWarningLevel::Normal
        }
    }

    /// Take a reading, note whether the level changed, and log it when verbose and not normal.
    pub fn check(&self) -> MemoryCheck {
        let stats = self.stats();
        let level = self.warning_level(&stats);
        let changed = self.level.replace(level) != level;
        if self.config.verbose && level != MemoryWarningLevel::Normal {
            self.log_warning(level, &stats);
        }
        MemoryCheck {
            level,
            stats,
            changed,
        }
    }

    fn log_warning(&self, level: MemoryWarningLevel, stats: &MemoryStats) {
        let (colour, name) = match level {
            MemoryWarningLevel::Normal => ("\u{1b}[32m", "NORMAL"),
            MemoryWarningLevel::Warning => ("\u{1b}[33m", "WARNING"),
            MemoryWarningLevel::Critical => ("\u{1b}[31m", "CRITICAL"),
            MemoryWarningLevel::Emergency => ("\u{1b}[35m", "EMERGENCY"),
        };
        self.logger.warn(&format!(
            "{colour}[Memory {name}]\u{1b}[0m RSS: {:.1}MB | Heap: {:.1}MB / {:.1}MB ({:.1}%)",
            stats.rss_mb,
            stats.heap_used_bytes / BYTES_PER_MB,
            stats.heap_total_bytes / BYTES_PER_MB,
            stats.heap_usage_percent
        ));
    }

    /// A one line summary of `stats`.
    pub fn format(stats: &MemoryStats) -> String {
        format!(
            "RSS: {:.1}MB, Heap: {:.1}MB",
            stats.rss_mb,
            stats.heap_used_bytes / BYTES_PER_MB
        )
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub use native::SysinfoMemoryProbe;

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use std::cell::RefCell;

    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

    use super::{MemoryProbe, MemoryUsage};

    /// The resident memory of the current process. A native process has no managed heap, so the other figures are zero.
    pub struct SysinfoMemoryProbe {
        /// `None` where the system cannot be queried.
        system: Option<RefCell<System>>,
        pid: Option<Pid>,
    }

    impl SysinfoMemoryProbe {
        /// A probe of the current process.
        pub fn new() -> Self {
            Self {
                system: System::new().ok().map(RefCell::new),
                pid: sysinfo::get_current_pid().ok(),
            }
        }
    }

    impl Default for SysinfoMemoryProbe {
        fn default() -> Self {
            Self::new()
        }
    }

    impl MemoryProbe for SysinfoMemoryProbe {
        fn usage(&self) -> MemoryUsage {
            let (Some(system), Some(pid)) = (&self.system, self.pid) else {
                return MemoryUsage::default();
            };
            let mut system = system.borrow_mut();
            system.refresh_processes_specifics(
                ProcessesToUpdate::Some(&[pid]),
                true,
                ProcessRefreshKind::nothing().with_memory(),
            );
            MemoryUsage {
                rss_bytes: system
                    .process(pid)
                    .map_or(0.0, |process| process.memory() as f64),
                ..MemoryUsage::default()
            }
        }
    }
}
