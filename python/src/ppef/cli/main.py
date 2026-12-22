"""PPEF CLI entry point.

Command-line interface for the Portable Programmatic Evaluation Framework.
"""

from __future__ import annotations

from typing import Any

import typer
from typer.core import TyperGroup

from ppef.cli.aggregate_cmd import aggregate
from ppef.cli.evaluate_cmd import evaluate
from ppef.cli.plan_cmd import plan
from ppef.cli.run_cmd import run
from ppef.cli.validate_cmd import validate


class _RunByDefault(TyperGroup):
    """Treat ``ppef <config-file>`` as ``ppef run <config-file>``.

    A positional argument on the group would swallow the name of every subcommand.
    """

    def parse_args(self, ctx: Any, args: list[str]) -> list[str]:
        if args and not args[0].startswith("-") and args[0] not in self.commands:
            args = ["run", *args]
        return super().parse_args(ctx, args)


app = typer.Typer(
    cls=_RunByDefault,
    name="ppef",
    help="Portable Programmatic Evaluation Framework - CLI for experiment execution",
    no_args_is_help=True,
)

app.command()(run)
app.command()(validate)
app.command()(plan)
app.command()(aggregate)
app.command()(evaluate)
