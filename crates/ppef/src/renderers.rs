//! Pure transformation of aggregated results and evaluation outputs into LaTeX. No aggregation happens here.

mod inputs;
mod latex;
mod types;

pub use inputs::{
    CaseClassEffectRow, ClaimDescription, ClaimEvidenceRow, ClaimRow, ClaimStatus, CorrelationRow,
    CriterionRow, ExpectedValue, ExploratoryData, MetricsData, MetricsResultRow, MetricsTotals,
    ObservedValue, PairwiseRow, RankingRow, RobustnessConfigSummary, RobustnessData,
    RobustnessMeasures, RobustnessRow, TargetRangeRow,
};
pub use latex::{LatexRenderer, LatexRendererOptions, create_latex_renderer, escape_latex};
pub use types::{
    AggregateFilter, CaptionPlaceholder, CellFormat, ClaimStatusDisplay, ColumnAlign, ColumnSpec,
    LATEX_CLAIM_STATUS, RenderError, RenderFormat, RenderOutput, Renderer, Row, RowExtractor,
    RowOrder, TableRenderSpec, UNICODE_CLAIM_STATUS,
};
