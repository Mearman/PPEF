//! Statistical procedures: hypothesis tests, effect sizes, confidence intervals and the seeded generator behind them.
//!
//! Results are bit-identical to the TypeScript implementation, so summation order, sort behaviour and NaN propagation are part of each contract.

mod bootstrap;
mod descriptive;
pub(crate) mod ecmascript;
mod effect_size;
mod mann_whitney_u;
mod multiple_comparisons;
mod normal;
mod random;
mod wilcoxon;

pub use bootstrap::{
    BootstrapOptions, ConfidenceInterval, DEFAULT_BOOTSTRAP_ITERATIONS, DEFAULT_BOOTSTRAP_SEED,
    DEFAULT_CONFIDENCE_LEVEL, bootstrap_independent_difference_interval, bootstrap_mean_interval,
};
pub use descriptive::{compensated_sum, mean, sample_std, sorted_quantile};
pub use effect_size::cohens_dz;
pub use mann_whitney_u::{
    Bounds, MannWhitneyResult, cohens_d, confidence_interval, mann_whitney_u_test, normal_cdf,
};
pub use multiple_comparisons::{BenjaminiHochberg, benjamini_hochberg};
pub use normal::{standard_normal_cdf, standard_normal_quantile};
pub use random::{Random, create_random};
pub use wilcoxon::{WILCOXON_EXACT_LIMIT, WilcoxonMethod, WilcoxonResult, wilcoxon_signed_rank};

/// Failure of a statistical procedure.
#[derive(Debug, Clone, Copy, PartialEq, thiserror::Error)]
pub enum StatisticalError {
    /// A bootstrap was asked of an empty sample.
    #[error("Cannot bootstrap an empty sample")]
    EmptySample,
    /// A probability (possibly derived from a confidence level or a resample count of zero) is not strictly between 0 and 1.
    #[error("Probability must lie strictly between 0 and 1, got {}", ecmascript::number_to_string(*.0))]
    Probability(f64),
}
