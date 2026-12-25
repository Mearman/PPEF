//! Resource limits for parallel execution, by default 75% of the machine.

use serde::{Deserialize, Serialize};

/// The share of the machine used for workers unless stated otherwise.
pub const DEFAULT_RESOURCE_SHARE: f64 = 0.75;

/// The I/O concurrency assumed for the whole machine when it has not been measured.
const ASSUMED_IO_CEILING: f64 = 100.0;

/// Resource limits for parallel execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct ResourceLimits {
    pub max_workers: usize,
    pub max_memory_mb: u64,
    pub max_concurrent_io: u64,
}

/// The limits for using `share` (clamped to 0..=1) of a machine. `measured_io_ceiling` replaces the assumed I/O ceiling when there is at least one worker.
pub fn resource_limits(
    share: f64,
    cpu_count: usize,
    total_memory_bytes: u64,
    measured_io_ceiling: Option<u32>,
) -> ResourceLimits {
    let share = share.clamp(0.0, 1.0);
    let max_workers = (cpu_count as f64 * share).floor() as usize;
    let max_memory_mb = if max_workers > 0 {
        (total_memory_bytes as f64 * share / max_workers as f64 / (1024.0 * 1024.0)).floor() as u64
    } else {
        0
    };
    let max_concurrent_io = match measured_io_ceiling {
        // A low measured ceiling must not round down to no I/O at all.
        Some(ceiling) if max_workers > 0 => (f64::from(ceiling) * share).floor().max(1.0) as u64,
        _ => (ASSUMED_IO_CEILING * share).floor() as u64,
    };
    ResourceLimits {
        max_workers,
        max_memory_mb,
        max_concurrent_io,
    }
}

/// The number of workers to start: the requested concurrency, at most `max_workers` and at least one.
pub fn worker_count(concurrency: Option<usize>, max_workers: usize) -> usize {
    concurrency.unwrap_or(max_workers).min(max_workers).max(1)
}

#[cfg(not(target_arch = "wasm32"))]
pub use native::{calculate_resources, calculate_resources_sync};

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use std::path::Path;
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    use super::{ResourceLimits, resource_limits};

    const SAMPLE_SIZE_MB: usize = 10;
    const MAX_CONCURRENCY: u32 = 100;
    const LEVEL_TIMEOUT: Duration = Duration::from_millis(5000);
    const FALLBACK_CEILING: u32 = 10;

    fn machine() -> (usize, u64) {
        let cpus = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
        // Total memory is reported as zero where the system cannot be queried.
        let memory = sysinfo::System::new().map_or(0, |mut system| {
            system.refresh_memory();
            system.total_memory()
        });
        (cpus, memory)
    }

    fn write_and_read(directory: &Path, index: u32, data: &[u8]) -> std::io::Result<()> {
        let path = directory.join(format!("test-{index}.dat"));
        std::fs::write(&path, data)?;
        std::fs::read(&path)?;
        Ok(())
    }

    /// Raise the number of concurrent write and read operations until throughput stops improving by 5%.
    fn measure_disk_io_ceiling() -> u32 {
        static RUNS: AtomicUsize = AtomicUsize::new(0);
        let data = vec![b'x'; SAMPLE_SIZE_MB * 1024 * 1024];
        let mut last_throughput = 0.0;
        let mut ceiling = FALLBACK_CEILING;
        for concurrency in (1..=MAX_CONCURRENCY).step_by(5) {
            let directory = std::env::temp_dir().join(format!(
                "io-test-{}-{}",
                std::process::id(),
                RUNS.fetch_add(1, Ordering::Relaxed)
            ));
            if std::fs::create_dir_all(&directory).is_err() {
                break;
            }
            let start = Instant::now();
            let succeeded = std::thread::scope(|scope| {
                let operations: Vec<_> = (0..concurrency)
                    .map(|index| {
                        let (directory, data) = (&directory, &data);
                        scope.spawn(move || write_and_read(directory, index, data).is_ok())
                    })
                    .collect();
                operations
                    .into_iter()
                    .all(|operation| operation.join().unwrap_or(false))
            });
            let elapsed = start.elapsed();
            // The directory is scratch space; failing to remove it does not affect the measurement.
            let _ = std::fs::remove_dir_all(&directory);
            if !succeeded || elapsed > LEVEL_TIMEOUT {
                break;
            }
            let throughput =
                (f64::from(concurrency) * SAMPLE_SIZE_MB as f64) / elapsed.as_secs_f64();
            if throughput <= last_throughput * 1.05 {
                break;
            }
            last_throughput = throughput;
            ceiling = concurrency;
        }
        ceiling
    }

    /// The limits of this machine without measuring the disk.
    pub fn calculate_resources_sync(share: f64) -> ResourceLimits {
        let (cpus, memory) = machine();
        resource_limits(share, cpus, memory, None)
    }

    /// The limits of this machine; with `measure_disk` the disk is measured once per process, blocking the calling thread.
    pub fn calculate_resources(share: f64, measure_disk: bool) -> ResourceLimits {
        static CEILING: OnceLock<u32> = OnceLock::new();
        let limits = calculate_resources_sync(share);
        if !measure_disk || limits.max_workers == 0 {
            return limits;
        }
        let (cpus, memory) = machine();
        resource_limits(
            share,
            cpus,
            memory,
            Some(*CEILING.get_or_init(measure_disk_io_ceiling)),
        )
    }
}
