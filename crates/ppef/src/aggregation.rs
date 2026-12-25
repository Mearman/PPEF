//! Aggregation of raw evaluation results into summaries, comparisons and rankings.

mod aggregators;
mod observations;
mod pipeline;
mod types;

pub use aggregators::{
    Ranking, compute_comparison, compute_max_speedup, compute_rankings, compute_speedup,
    compute_summary_stats,
};
pub use observations::{in_case_order, metric_value, values_by_case};
pub use pipeline::{AggregationPipelineOptions, aggregate_results, create_aggregation_output};
pub use types::{
    AggregatedResult, AggregationMetadata, AggregationOutput, ComparisonMetrics,
    CorrectnessSummary, CoverageMetrics, GroupSummary, SummaryStats,
};
