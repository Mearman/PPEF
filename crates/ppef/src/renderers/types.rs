//! Renderer contracts.

use std::borrow::Cow;
use std::cmp::Ordering;

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::{ClaimRow, ClaimStatus};
use crate::aggregation::AggregatedResult;

/// A row of extracted table data.
pub type Row = Map<String, Value>;

/// Formats a cell; `None` when the row has no such key.
pub type CellFormat = Box<dyn Fn(Option<&Value>) -> String>;

/// Computes the text that replaces a caption placeholder.
pub type CaptionPlaceholder = Box<dyn Fn(&[AggregatedResult]) -> String>;

/// Extracts the rows of a table from the aggregates.
pub type RowExtractor = Box<dyn Fn(&[AggregatedResult]) -> Vec<Row>>;

/// Whether an aggregate belongs in a table.
pub type AggregateFilter = Box<dyn Fn(&AggregatedResult) -> bool>;

/// The order of two rows.
pub type RowOrder = Box<dyn Fn(&Row, &Row) -> Ordering>;

/// LaTeX column alignment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub enum ColumnAlign {
    #[serde(rename = "l")]
    Left,
    #[serde(rename = "r")]
    Right,
    #[serde(rename = "c")]
    Centre,
}

impl ColumnAlign {
    pub(super) fn letter(self) -> char {
        match self {
            Self::Left => 'l',
            Self::Right => 'r',
            Self::Centre => 'c',
        }
    }
}

/// A table column.
pub struct ColumnSpec {
    /// Key of the row value the column shows.
    pub key: String,
    /// Header text, written unescaped.
    pub header: String,
    pub align: ColumnAlign,
    /// Replaces the default formatting; its result is written unescaped.
    pub format: Option<CellFormat>,
    /// Set the cells in bold.
    pub bold: bool,
    /// Whether the column is sortable.
    pub sortable: bool,
}

/// Specification of a table.
pub struct TableRenderSpec {
    pub id: String,
    pub filename: String,
    /// LaTeX label.
    pub label: String,
    /// Caption, which may contain `{NAME}` placeholders.
    pub caption: String,
    pub columns: Vec<ColumnSpec>,
    /// Extracts the rows from the aggregates.
    pub extract_data: RowExtractor,
    /// Aggregate filter; the renderer does not apply it, `extract_data` does its own selection.
    pub filter: Option<AggregateFilter>,
    /// Row order.
    pub sort: Option<RowOrder>,
    /// Placeholder names and their values. Only the first occurrence of each is replaced, and `$$`, `$&`, `` $` `` and `$'` in the value expand as in `String.prototype.replace`.
    pub caption_placeholders: IndexMap<String, CaptionPlaceholder>,
}

/// Format of rendered content.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub enum RenderFormat {
    Latex,
    Markdown,
    Json,
}

/// A rendered document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct RenderOutput {
    pub id: String,
    pub filename: String,
    pub content: String,
    pub format: RenderFormat,
}

/// Why something could not be rendered.
#[derive(Debug, thiserror::Error)]
pub enum RenderError {
    /// More than 100 decimal places were asked for.
    #[error("toFixed() digits argument must be between 0 and 100")]
    Digits,
    /// An evaluation output lacks the data its type promises.
    #[error("invalid evaluation output: {0}")]
    Evaluation(#[from] serde_json::Error),
}

/// A renderer of aggregates and evaluation outputs.
pub trait Renderer {
    /// Render one table.
    ///
    /// # Errors
    /// [`RenderError::Digits`] when a number is formatted with more than 100 decimals.
    fn render_table(
        &self,
        aggregates: &[AggregatedResult],
        spec: &TableRenderSpec,
    ) -> Result<RenderOutput, RenderError>;

    /// Render a table for each specification.
    ///
    /// # Errors
    /// The first error of [`Self::render_table`].
    fn render_all(
        &self,
        aggregates: &[AggregatedResult],
        specs: &[TableRenderSpec],
    ) -> Result<Vec<RenderOutput>, RenderError> {
        specs
            .iter()
            .map(|spec| self.render_table(aggregates, spec))
            .collect()
    }

    /// Render the JSON form of any evaluator's output; an unknown `type` is written out verbatim.
    ///
    /// # Errors
    /// [`RenderError::Evaluation`] when `data` does not have the shape of its `type`.
    fn render_evaluation(&self, evaluation: &Value) -> Result<RenderOutput, RenderError>;

    /// Render a summary table of claim evaluations.
    ///
    /// # Errors
    /// [`RenderError::Digits`].
    fn render_claim_summary(&self, evaluations: &[ClaimRow]) -> Result<RenderOutput, RenderError>;
}

/// The symbol shown for each claim status.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct ClaimStatusDisplay {
    pub satisfied: Cow<'static, str>,
    pub violated: Cow<'static, str>,
    pub inconclusive: Cow<'static, str>,
    pub pending: Cow<'static, str>,
}

impl ClaimStatusDisplay {
    /// The symbol for `status`.
    pub fn symbol(&self, status: ClaimStatus) -> &str {
        match status {
            ClaimStatus::Satisfied => &self.satisfied,
            ClaimStatus::Violated => &self.violated,
            ClaimStatus::Inconclusive => &self.inconclusive,
            ClaimStatus::Pending => &self.pending,
        }
    }
}

/// Status symbols in LaTeX.
pub const LATEX_CLAIM_STATUS: ClaimStatusDisplay = ClaimStatusDisplay {
    satisfied: Cow::Borrowed(r"\checkmark"),
    violated: Cow::Borrowed(r"\times"),
    inconclusive: Cow::Borrowed("?"),
    pending: Cow::Borrowed(r"\circ"),
};

/// Status symbols in Unicode.
pub const UNICODE_CLAIM_STATUS: ClaimStatusDisplay = ClaimStatusDisplay {
    satisfied: Cow::Borrowed("✓"),
    violated: Cow::Borrowed("✗"),
    inconclusive: Cow::Borrowed("?"),
    pending: Cow::Borrowed("○"),
};
