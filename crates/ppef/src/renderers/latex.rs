//! The LaTeX renderer.

use serde::de::DeserializeOwned;
use serde_json::Value;

use super::inputs::ClaimsData;
use super::{
    CaseClassEffectRow, ClaimRow, ClaimStatus, ClaimStatusDisplay, ColumnSpec, CorrelationRow,
    ExpectedValue, ExploratoryData, LATEX_CLAIM_STATUS, MetricsData, PairwiseRow, RankingRow,
    RenderError, RenderFormat, RenderOutput, Renderer, RobustnessData, Row, TableRenderSpec,
};
use crate::aggregation::AggregatedResult;
use crate::json;
use crate::statistical::ecmascript::{self, number_to_string};

/// Options of [`LatexRenderer`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LatexRendererOptions {
    /// Claim status symbols; the status names are written when `None`.
    pub claim_status: Option<ClaimStatusDisplay>,
    /// Use the booktabs rules instead of `\hline`.
    pub booktabs: bool,
    /// Decimal places of numbers without their own count, at most 100.
    pub default_decimals: usize,
}

impl Default for LatexRendererOptions {
    fn default() -> Self {
        Self {
            claim_status: Some(LATEX_CLAIM_STATUS),
            booktabs: true,
            default_decimals: 2,
        }
    }
}

/// Renders LaTeX tables.
#[derive(Debug, Clone, Default)]
pub struct LatexRenderer {
    options: LatexRendererOptions,
}

/// A LaTeX renderer with `options`.
pub fn create_latex_renderer(options: LatexRendererOptions) -> LatexRenderer {
    LatexRenderer::new(options)
}

/// Escape the characters LaTeX treats specially.
///
/// Backslashes are replaced first, so the braces of `\textbackslash{}` are then escaped too, as in the 2.x output.
pub fn escape_latex(text: &str) -> String {
    let text = text.replace('\\', r"\textbackslash{}");
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        if "&%$#_{}".contains(character) {
            escaped.push('\\');
        }
        escaped.push(character);
    }
    escaped
        .replace('~', r"\textasciitilde{}")
        .replace('^', r"\textasciicircum{}")
}

/// `text.replace(pattern, replacement)` with string arguments: the first occurrence only, with `$` patterns in the replacement.
fn replace_first(text: &str, pattern: &str, replacement: &str) -> String {
    let Some(start) = text.find(pattern) else {
        return text.to_owned();
    };
    let end = start + pattern.len();
    let mut out = text[..start].to_owned();
    let mut characters = replacement.chars().peekable();
    while let Some(character) = characters.next() {
        let expansion = match (character, characters.peek()) {
            ('$', Some('$')) => Some("$"),
            ('$', Some('&')) => Some(pattern),
            ('$', Some('`')) => Some(&text[..start]),
            ('$', Some('\'')) => Some(&text[end..]),
            _ => None,
        };
        match expansion {
            Some(expanded) => {
                out.push_str(expanded);
                characters.next();
            }
            None => out.push(character),
        }
    }
    out.push_str(&text[end..]);
    out
}

/// The horizontal rules of a table: top, below the header, and bottom.
type Rules = [&'static str; 3];

const BOOKTABS: Rules = [r"\toprule", r"\midrule", r"\bottomrule"];
const PLAIN: Rules = [r"\hline"; 3];

fn table(
    caption: &str,
    label: &str,
    spec: &str,
    [top, mid, bottom]: Rules,
    header: &str,
    rows: &[String],
) -> String {
    format!(
        "\\begin{{table}}[htbp]\n  \\centering\n  \\caption{{{caption}}}\n  \\label{{{label}}}\n  \\begin{{tabular}}{{{spec}}}\n    {top}\n    {header} \\\\\n    {mid}\n{}\n    {bottom}\n  \\end{{tabular}}\n\\end{{table}}",
        rows.join("\n")
    )
}

fn booktabs_table(caption: &str, label: &str, spec: &str, header: &str, rows: &[String]) -> String {
    table(caption, label, spec, BOOKTABS, header, rows)
}

fn row(cells: &[String]) -> String {
    format!("    {} \\\\", cells.join(" & "))
}

fn output(id: &str, content: String) -> RenderOutput {
    RenderOutput {
        id: id.to_owned(),
        filename: format!("{id}.tex"),
        content,
        format: RenderFormat::Latex,
    }
}

fn data<T: DeserializeOwned>(evaluation: &Value) -> Result<T, RenderError> {
    Ok(T::deserialize(
        evaluation.get("data").unwrap_or(&Value::Null),
    )?)
}

impl LatexRenderer {
    /// A renderer with `options`.
    pub fn new(options: LatexRendererOptions) -> Self {
        Self { options }
    }

    /// `n.toFixed(decimals)`, with the renderer's default count when `None`; `--` for a non-finite number.
    ///
    /// # Errors
    /// [`RenderError::Digits`] when a finite number is asked for with more than 100 decimals.
    pub fn format_number(&self, n: f64, decimals: Option<usize>) -> Result<String, RenderError> {
        if !n.is_finite() {
            return Ok("--".to_owned());
        }
        let decimals = decimals.unwrap_or(self.options.default_decimals);
        if decimals > 100 {
            return Err(RenderError::Digits);
        }
        Ok(ecmascript::to_fixed(n, decimals))
    }

    /// A speedup ratio as inline maths, or `--` when not finite.
    pub fn format_speedup(&self, ratio: f64) -> String {
        if ratio.is_finite() {
            format!("${}\\times$", ecmascript::to_fixed(ratio, 2))
        } else {
            "--".to_owned()
        }
    }

    /// A percentage rounded to a whole number, or `--` when not finite.
    pub fn format_percentage(&self, n: f64) -> String {
        if n.is_finite() {
            format!("{}\\%", number_to_string(ecmascript::round(n)))
        } else {
            "--".to_owned()
        }
    }

    /// An optional number, `--` when absent.
    fn optional(&self, n: Option<f64>, decimals: Option<usize>) -> Result<String, RenderError> {
        n.map_or_else(|| Ok("--".to_owned()), |n| self.format_number(n, decimals))
    }

    fn cell(&self, column: &ColumnSpec, row: &Row) -> Result<String, RenderError> {
        let value = row.get(&column.key);
        let formatted = match &column.format {
            Some(format) => format(value),
            None => match value {
                None | Some(Value::Null) => "--".to_owned(),
                Some(Value::Number(number)) => self.optional(number.as_f64(), None)?,
                Some(Value::String(text)) => escape_latex(text),
                Some(other) => escape_latex(&json::to_string(other)?),
            },
        };
        Ok(if column.bold {
            format!("\\textbf{{{formatted}}}")
        } else {
            formatted
        })
    }

    fn robustness(&self, evaluation: &RobustnessData) -> Result<RenderOutput, RenderError> {
        let mut rows = Vec::new();
        for result in &evaluation.results {
            let measures = &result.robustness;
            rows.push(row(&[
                escape_latex(&result.sut),
                escape_latex(&result.perturbation),
                escape_latex(&result.metric),
                self.optional(result.baseline_value, Some(3))?,
                self.optional(measures.std_under_perturbation, Some(4))?,
                self.optional(measures.variance_under_perturbation, Some(4))?,
                self.optional(measures.coefficient_of_variation, Some(3))?,
            ]));
        }
        let suts: indexmap::IndexSet<&String> = evaluation.results.iter().map(|r| &r.sut).collect();
        let caption = format!(
            "Robustness analysis. {} SUT(s) analyzed for {} metric(s) under {} perturbation(s).",
            suts.len(),
            evaluation.config.metrics.len(),
            evaluation.config.perturbations.len()
        );
        let content = booktabs_table(
            &caption,
            "tab:robustness-summary",
            "lllrrrr",
            "SUT & Perturbation & Metric & Baseline & Std & Variance & CV",
            &rows,
        );
        Ok(output("robustness-summary", content + "\n"))
    }

    fn expected(&self, expected: &ExpectedValue) -> Result<String, RenderError> {
        match expected.kind.as_str() {
            "threshold" => self.format_number(expected.threshold.unwrap_or(0.0), None),
            "baseline" => self.format_number(expected.baseline_value.unwrap_or(0.0), None),
            "target-range" => {
                let range = expected.target_range.unwrap_or_default();
                let bound = |value: Option<Option<f64>>, unbounded: &str| match value {
                    Some(value) => self.optional(value, None),
                    None => Ok(unbounded.to_owned()),
                };
                Ok(format!(
                    "[{}, {}]",
                    bound(range.min, "-∞")?,
                    bound(range.max, "∞")?
                ))
            }
            _ => Ok("--".to_owned()),
        }
    }

    fn metrics(&self, evaluation: &MetricsData) -> Result<RenderOutput, RenderError> {
        let mut rows = Vec::new();
        for result in &evaluation.results {
            let status = match result.status.as_str() {
                "pass" => r"\checkmark",
                "fail" => r"\times",
                _ => "?",
            };
            let observed = result
                .observed
                .iter()
                .map(|o| {
                    Ok(format!(
                        "{}={}",
                        escape_latex(&o.sut),
                        self.optional(o.value, None)?
                    ))
                })
                .collect::<Result<Vec<_>, RenderError>>()?
                .join(", ");
            rows.push(row(&[
                escape_latex(&result.criterion.criterion_id),
                escape_latex(&result.criterion.kind),
                format!("${status}$"),
                self.expected(&result.expected)?,
                observed,
            ]));
        }
        let summary = &evaluation.summary;
        let caption = format!(
            "Metrics evaluation summary. {}/{} criteria passed ({}).",
            number_to_string(summary.passed),
            number_to_string(summary.total),
            self.format_percentage(summary.pass_rate.unwrap_or(f64::NAN))
        );
        let content = booktabs_table(
            &caption,
            "tab:metrics-summary",
            "lllll",
            "Criterion & Type & Status & Expected & Observed",
            &rows,
        );
        Ok(output("metrics-summary", content + "\n"))
    }

    fn sut_rankings(&self, metric: &str, rankings: &[RankingRow]) -> Result<String, RenderError> {
        let mut rows = Vec::new();
        for ranking in rankings {
            rows.push(row(&[
                number_to_string(ranking.rank),
                escape_latex(&ranking.sut),
                self.optional(ranking.mean, Some(3))?,
                self.optional(ranking.median, Some(3))?,
                self.optional(ranking.std, Some(3))?,
                number_to_string(ranking.n),
            ]));
        }
        // One hyphen per UTF-16 code unit that is not an ASCII letter or digit
        let slug: String = metric
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() {
                    c.to_string()
                } else {
                    "-".repeat(c.len_utf16())
                }
            })
            .collect();
        Ok(booktabs_table(
            &format!("SUT rankings for metric: {}", escape_latex(metric)),
            &format!("tab:ranking-{slug}"),
            "rlrrrr",
            "Rank & SUT & Mean & Median & Std & N",
            &rows,
        ))
    }

    fn pairwise(&self, comparisons: &[&PairwiseRow]) -> Result<String, RenderError> {
        let mut rows = Vec::new();
        for comparison in comparisons {
            rows.push(row(&[
                escape_latex(&comparison.sut_a),
                escape_latex(&comparison.sut_b),
                escape_latex(&comparison.metric),
                self.optional(comparison.delta, Some(3))?,
                self.optional(comparison.p_value, Some(4))?,
                self.optional(comparison.effect_size, Some(3))?,
            ]));
        }
        Ok(booktabs_table(
            &format!(
                "Significant pairwise differences ({} found)",
                comparisons.len()
            ),
            "tab:pairwise-comparisons",
            "llllll",
            "SUT A & SUT B & Metric & Delta & p-value & Effect Size",
            &rows,
        ))
    }

    fn case_class_effects(&self, effects: &[&CaseClassEffectRow]) -> Result<String, RenderError> {
        let mut rows = Vec::new();
        for effect in effects {
            rows.push(row(&[
                escape_latex(&effect.case_class),
                escape_latex(&effect.sut),
                escape_latex(&effect.metric),
                self.optional(effect.deviation_from_mean, Some(3))?,
                format!(
                    "{}\\%",
                    self.optional(effect.percentage_deviation, Some(1))?
                ),
            ]));
        }
        Ok(booktabs_table(
            &format!("Significant case-class effects ({} found)", effects.len()),
            "tab:case-class-effects",
            "lllrr",
            r"Case Class & SUT & Metric & Deviation & \% Deviation",
            &rows,
        ))
    }

    fn correlations(&self, correlations: &[CorrelationRow]) -> Result<String, RenderError> {
        let mut rows = Vec::new();
        for correlation in correlations {
            rows.push(row(&[
                escape_latex(&correlation.metric_a),
                escape_latex(&correlation.metric_b),
                self.optional(correlation.pearson_r, Some(3))?,
                self.optional(correlation.spearman_rho, Some(3))?,
                escape_latex(&correlation.interpretation),
            ]));
        }
        Ok(booktabs_table(
            "Metric correlations",
            "tab:metric-correlations",
            "lllll",
            r"Metric A & Metric B & Pearson r & Spearman $\rho$ & Interpretation",
            &rows,
        ))
    }

    fn exploratory(&self, evaluation: &ExploratoryData) -> Result<RenderOutput, RenderError> {
        let ranked = ecmascript::property_order(&evaluation.rankings);
        let rankings = ranked
            .into_iter()
            .filter(|(_, rankings)| !rankings.is_empty())
            .map(|(metric, rankings)| self.sut_rankings(metric, rankings))
            .collect::<Result<Vec<_>, _>>()?;
        let mut sections = vec![rankings.join("\n\n")];

        let significant: Vec<&PairwiseRow> = evaluation
            .pairwise_comparisons
            .iter()
            .filter(|c| c.significant)
            .collect();
        if !significant.is_empty() {
            sections.push(self.pairwise(&significant)?);
        }
        let effects: Vec<&CaseClassEffectRow> = evaluation
            .case_class_effects
            .iter()
            .flatten()
            .filter(|e| e.significant)
            .collect();
        if !effects.is_empty() {
            sections.push(self.case_class_effects(&effects)?);
        }
        if let Some(correlations) = &evaluation.metric_correlations
            && !correlations.is_empty()
        {
            sections.push(self.correlations(correlations)?);
        }
        Ok(output("exploratory-analysis", sections.join("\n\n")))
    }
}

impl Renderer for LatexRenderer {
    fn render_table(
        &self,
        aggregates: &[AggregatedResult],
        spec: &TableRenderSpec,
    ) -> Result<RenderOutput, RenderError> {
        let mut data = (spec.extract_data)(aggregates);
        if let Some(sort) = &spec.sort {
            ecmascript::sort_by(&mut data, sort);
        }
        let mut caption = spec.caption.clone();
        for (placeholder, compute) in ecmascript::property_order(&spec.caption_placeholders) {
            caption = replace_first(
                &caption,
                &format!("{{{placeholder}}}"),
                &compute(aggregates),
            );
        }
        let alignment: String = spec.columns.iter().map(|c| c.align.letter()).collect();
        let headers: Vec<&str> = spec.columns.iter().map(|c| c.header.as_str()).collect();
        let rows = data
            .iter()
            .map(|item| {
                let cells = spec
                    .columns
                    .iter()
                    .map(|column| self.cell(column, item))
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(row(&cells))
            })
            .collect::<Result<Vec<_>, RenderError>>()?;
        let content = table(
            &caption,
            &spec.label,
            &alignment,
            if self.options.booktabs {
                BOOKTABS
            } else {
                PLAIN
            },
            &headers.join(" & "),
            &rows,
        );
        Ok(RenderOutput {
            id: spec.id.clone(),
            filename: spec.filename.clone(),
            content: content + "\n",
            format: RenderFormat::Latex,
        })
    }

    fn render_evaluation(&self, evaluation: &Value) -> Result<RenderOutput, RenderError> {
        let kind = evaluation.get("type").and_then(Value::as_str);
        match kind {
            Some("claims") => {
                self.render_claim_summary(&data::<ClaimsData>(evaluation)?.evaluations)
            }
            Some("robustness") => self.robustness(&data(evaluation)?),
            Some("metrics") => self.metrics(&data(evaluation)?),
            Some("exploratory") => self.exploratory(&data(evaluation)?),
            _ => {
                let content = format!(
                    "\\begin{{verbatim}}\n{}\n\\end{{verbatim}}\n",
                    json::to_string_pretty(evaluation, "  ")?
                );
                Ok(output(
                    &format!("custom-{}", kind.unwrap_or("undefined")),
                    content,
                ))
            }
        }
    }

    fn render_claim_summary(&self, evaluations: &[ClaimRow]) -> Result<RenderOutput, RenderError> {
        let mut rows = Vec::new();
        let mut unpaired = String::new();
        for evaluation in evaluations {
            let symbol = match &self.options.claim_status {
                Some(display) => display.symbol(evaluation.status).to_owned(),
                None => format!("{:?}", evaluation.status).to_lowercase(),
            };
            let evidence = evaluation.evidence.unwrap_or_default();
            let claim = &evaluation.claim;
            rows.push(row(&[
                escape_latex(&claim.claim_id),
                escape_latex(&claim.description),
                format!("${symbol}$"),
                self.optional(evidence.delta, Some(3))?,
                self.optional(evidence.adjusted_p_value, Some(4))?,
            ]));
            if claim.pairing.as_deref() == Some("independent")
                && let Some(rationale) = &claim.pairing_rationale
            {
                unpaired.push_str(&format!(
                    " {} is unpaired: {}.",
                    escape_latex(&claim.claim_id),
                    escape_latex(rationale)
                ));
            }
        }
        let count = |status: ClaimStatus| evaluations.iter().filter(|e| e.status == status).count();
        let caption = format!(
            "Claim evaluation summary. {} satisfied, {} violated, {} inconclusive, {} pending.{unpaired}",
            count(ClaimStatus::Satisfied),
            count(ClaimStatus::Violated),
            count(ClaimStatus::Inconclusive),
            count(ClaimStatus::Pending)
        );
        let content = booktabs_table(
            &caption,
            "tab:claim-summary",
            "llccc",
            "Claim & Description & Status & Delta & Adjusted p",
            &rows,
        );
        Ok(output("claim-summary", content + "\n"))
    }
}
