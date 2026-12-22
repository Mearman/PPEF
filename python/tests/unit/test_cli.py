"""The CLI's subcommands are reachable, and a bare config path still runs."""

from __future__ import annotations

import pytest
from typer.testing import CliRunner

from ppef.cli.main import app


@pytest.mark.parametrize("command", ["run", "validate", "plan", "aggregate", "evaluate"])
def test_subcommand_is_reachable(command: str) -> None:
    result = CliRunner().invoke(app, [command, "--help"])
    assert result.exit_code == 0, result.output


def test_bare_path_runs(tmp_path: object) -> None:
    result = CliRunner().invoke(app, ["missing.json"])
    assert "No such command" not in result.output
    assert result.exit_code == 1
