//! The `ppef` Python extension module, built by maturin with the `python` feature: a PyO3 front end over the rest of this crate.
//!
//! Every exported item is declared inside the `ppef` module below, from whose Rust signatures and doc comments the type stubs are generated at build time.

mod analysis;
mod bridge;
mod definitions;
mod evaluate;
mod experiment;
mod hints;
mod host;
mod loader;
mod statistics;
mod value;

use pyo3::prelude::*;

/// PPEF, the Portable Programmatic Evaluation Framework.
#[pymodule]
mod ppef {
    /// The version of the installed package.
    #[pymodule_export]
    #[allow(non_upper_case_globals)]
    const __version__: &str = env!("CARGO_PKG_VERSION");

    #[pymodule_export]
    use super::definitions::{Case, Sut};

    #[pymodule_export]
    use super::experiment::{main, plan_experiment, run_cli, run_config, run_experiment};

    #[pymodule_export]
    use super::host::run_worker_process;

    #[pymodule_export]
    use super::evaluate::{evaluate, render_claim_summary, render_latex};

    #[pymodule_export]
    use super::analysis::{
        aggregate_results, compute_comparison, compute_max_speedup, compute_rankings,
        compute_speedup, compute_summary_stats, create_aggregation_output, escape_latex,
        ppef_schema, validate_case, validate_result, validate_sut_registration,
    };

    #[pymodule_export]
    use super::statistics::{
        Random, benjamini_hochberg, bootstrap_independent_difference_interval,
        bootstrap_mean_interval, cohens_d, cohens_dz, confidence_interval, mann_whitney_u_test,
        mean, normal_cdf, sample_std, standard_normal_cdf, standard_normal_quantile,
        wilcoxon_signed_rank,
    };
}
