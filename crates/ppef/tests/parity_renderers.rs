mod parity_support;

use parity_support::{Case, decode, error, from, replay, text};
use ppef::aggregation::AggregatedResult;
use ppef::renderers::*;
use serde_json::{Value, json};

fn options(value: &Value) -> LatexRendererOptions {
    let mut options = LatexRendererOptions::default();
    if let Some(flag) = value.get("booktabs") {
        options.booktabs = from(flag);
    }
    if let Some(decimals) = value.get("defaultDecimals") {
        options.default_decimals = from(decimals);
    }
    if let Some(symbols) = value.get("claimStatus") {
        options.claim_status = from(symbols);
    }
    options
}

fn column(value: &Value) -> ColumnSpec {
    let format = value.get("format").map(|name| -> CellFormat {
        match text(name) {
            "upper" => {
                Box::new(|v| format!("U:{}", v.and_then(Value::as_str).unwrap().to_uppercase()))
            }
            "wrap" => Box::new(|v| {
                v.map_or_else(
                    || "undefined".to_owned(),
                    |v| ppef::json::to_string(v).unwrap(),
                )
            }),
            other => panic!("unknown format {other}"),
        }
    });
    ColumnSpec {
        key: from(&value["key"]),
        header: from(&value["header"]),
        align: from(&value["align"]),
        format,
        bold: value.get("bold").is_some(),
        sortable: false,
    }
}

fn spec(value: &Value) -> TableRenderSpec {
    let name = text(&value["name"]).to_owned();
    let rows: Vec<Row> = from(&value["rows"]);
    let sort = value.get("sort").map(|key| {
        let key = text(key).to_owned();
        let compare: RowOrder = Box::new(move |a, b| a[&key].as_str().cmp(&b[&key].as_str()));
        compare
    });
    let caption_placeholders = value
        .get("placeholders")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .map(|(key, replacement)| {
            let replacement = text(replacement).to_owned();
            let compute: CaptionPlaceholder = if key == "NONE" {
                Box::new(|aggregates| aggregates.len().to_string())
            } else {
                Box::new(move |_| replacement.clone())
            };
            (key.clone(), compute)
        })
        .collect();
    TableRenderSpec {
        id: format!("id-{name}"),
        filename: format!("{name}.tex"),
        label: "tab:x_y".to_owned(),
        caption: value
            .get("caption")
            .map_or("Caption & {kept}", text)
            .to_owned(),
        columns: value["columns"]
            .as_array()
            .unwrap()
            .iter()
            .map(column)
            .collect(),
        extract_data: Box::new(move |_| rows.clone()),
        filter: None,
        sort,
        caption_placeholders,
    }
}

fn output<T: serde::Serialize>(result: Result<T, RenderError>) -> Value {
    result.map_or_else(error, |value| serde_json::to_value(value).unwrap())
}

fn run(case: &Case) -> Value {
    let args = &case.args;
    let renderer = LatexRenderer::default();
    let aggregates = || from::<Vec<AggregatedResult>>(&args["aggregates"]);
    match case.function.as_str() {
        "escapeLatex" => escape_latex(text(&args["text"])).into(),
        "formatNumber" => output(
            create_latex_renderer(options(&args["options"]))
                .format_number(decode(&args["n"]), from(&args["decimals"])),
        ),
        "formatSpeedup" => renderer.format_speedup(decode(&args["n"])).into(),
        "formatPercentage" => renderer.format_percentage(decode(&args["n"])).into(),
        "renderTable" => output(
            LatexRenderer::new(options(&args["options"]))
                .render_table(&aggregates(), &spec(&args["spec"])),
        ),
        "createLatexRenderer" => output(
            create_latex_renderer(LatexRendererOptions::default())
                .render_table(&aggregates(), &spec(&args["spec"])),
        ),
        "renderAll" => {
            let specs: Vec<TableRenderSpec> =
                args["specs"].as_array().unwrap().iter().map(spec).collect();
            output(renderer.render_all(&aggregates(), &specs))
        }
        "renderClaimSummary" => output(
            LatexRenderer::new(options(&args["options"])).render_claim_summary(&from::<
                Vec<ClaimRow>,
            >(
                &args["evaluations"],
            )),
        ),
        "renderEvaluation" => output(renderer.render_evaluation(&args["evaluation"])),
        "constants" => json!({"latex": LATEX_CLAIM_STATUS, "unicode": UNICODE_CLAIM_STATUS}),
        other => panic!("unknown function {other}"),
    }
}

#[test]
fn recorded_renderer_cases() {
    replay("renderers", run);
}

#[test]
fn malformed_evaluation_data_is_an_error() {
    let renderer = LatexRenderer::default();
    let result = renderer.render_evaluation(&json!({"type": "metrics", "data": {}}));
    assert!(matches!(result, Err(RenderError::Evaluation(_))));
}
