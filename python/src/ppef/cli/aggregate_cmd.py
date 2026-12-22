"""Aggregate Command.

Aggregates existing results from a JSON file.
"""

from __future__ import annotations

import json
from datetime import UTC, datetime
from pathlib import Path
from typing import Annotated, Any, cast

import typer

from ppef.aggregation.aggregators import aggregate_by_sut
from ppef.cli.output_writer import write_aggregates


def aggregate(
    results_file: Annotated[str, typer.Argument(help="Path to results JSON file")],
    output: Annotated[str | None, typer.Option("-o", "--output", help="Output file path")] = None,
    fmt: Annotated[
        str, typer.Option("-f", "--format", help="Output format (json or json-pretty)")
    ] = "json-pretty",
    compute_comparisons: Annotated[
        bool, typer.Option("--compute-comparisons", help="Compute comparisons with baselines")
    ] = True,
) -> None:
    """Aggregate existing results from a JSON file."""
    try:
        typer.echo("=" * 60)
        typer.echo("Aggregating Results")
        typer.echo("=" * 60)

        # Read results file
        typer.echo(f"Reading results from: {results_file}")
        content = Path(results_file).read_text(encoding="utf-8")
        data: dict[str, Any] = json.loads(content)

        if "results" not in data or not isinstance(data["results"], list):
            typer.echo("Error: Invalid results file: missing or invalid 'results' array", err=True)
            raise SystemExit(1)

        results: list[dict[str, Any]] = cast(list[dict[str, Any]], data["results"])
        typer.echo(f"Found {len(results)} results")

        typer.echo("\nComputing aggregations...")
        aggregates = aggregate_by_sut(results, compute_comparisons)

        # Build aggregation output
        aggregation_output: dict[str, Any] = {
            "version": "1.0.0",
            "timestamp": datetime.now(tz=UTC).isoformat(),
            "aggregates": aggregates,
            "results": results,
        }

        # Determine output path
        output_path = output or results_file.replace("-results-", "-aggregates-")

        # Write aggregates
        typer.echo("\nWriting aggregates...")
        write_aggregates(aggregation_output, output_path, fmt)
        typer.echo(f"Aggregates written to: {output_path}")

        # Display summary
        typer.echo(f"\n{'=' * 60}")
        typer.echo("Aggregation Summary")
        typer.echo(f"{'=' * 60}")
        for agg in aggregates:
            case_class = agg.get("caseClass")
            suffix = f" ({case_class})" if case_class else ""
            typer.echo(f"{agg['sut']}{suffix}:")
            typer.echo(f"  Runs: {agg['group']['runCount']}")
            typer.echo(f"  Cases: {agg['group']['caseCount']}")

            if agg.get("metrics"):
                typer.echo("  Metrics:")
                for metric_name, stats in agg["metrics"].items():
                    std = stats.get("std", 0) or 0
                    typer.echo(
                        f"    {metric_name}: mean={stats['mean']:.2f}, "
                        f"median={stats['median']:.2f}, std={std:.2f}"
                    )

            if agg.get("comparisons"):
                typer.echo("  Comparisons:")
                for baseline, comparison in agg["comparisons"].items():
                    typer.echo(f"    vs {baseline}:")
                    if comparison.get("pValue") is not None:
                        typer.echo(f"      p-value: {comparison['pValue']:.4f}")
                    if comparison.get("effectSize") is not None:
                        typer.echo(f"      effect size: {comparison['effectSize']:.4f}")

        typer.echo("\nAggregation completed successfully!")

    except SystemExit:
        raise
    except Exception as exc:
        typer.echo(f"Error: {exc}", err=True)
        raise SystemExit(1) from exc
