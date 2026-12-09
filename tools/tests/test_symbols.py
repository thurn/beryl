"""`upload_symbols` with a fake runner: the token travels only in the environment."""

from __future__ import annotations

from pathlib import Path
from typing import Mapping, Sequence

import pytest

from vellum_tools import secrets
from vellum_tools.publish import symbols

COMMIT: str = "a" * 40
TOKEN: str = "tok-SECRET-123"
HAVE: secrets.Secrets = secrets.fake(
    {"sentry_org": "acme", "sentry_project": "vellum", "sentry_token": TOKEN}
)


class Fake:
    def __init__(self, replies: dict[str, symbols.Result] | None = None) -> None:
        self.calls: list[tuple[list[str], dict[str, str]]] = []
        self.replies: dict[str, symbols.Result] = replies or {}

    def __call__(
        self, command: Sequence[str], env: Mapping[str, str]
    ) -> symbols.Result:
        self.calls.append((list(command), dict(env)))
        for word, reply in self.replies.items():
            if word in command:
                return reply
        return symbols.Result(0)


def go(fake: Fake, have: secrets.Secrets = HAVE, cli: bool = True) -> bool:
    return symbols.upload_symbols(
        COMMIT,
        [Path("a.dSYM")],
        have,
        fake,
        lambda name: "/bin/sentry-cli" if cli else None,
        {"PATH": "/bin"},
    )


def test_token_only_in_environment() -> None:
    fake = Fake()
    assert go(fake)
    # `sentry-cli` 3 refuses `--org` before the subcommand, so it must follow the verb.
    assert [c[0][1:4] for c in fake.calls] == [
        ["releases", "new", "--org"],
        ["debug-files", "upload", "--org"],
        ["releases", "finalize", "--org"],
    ]
    for command, env in fake.calls:
        assert env["SENTRY_AUTH_TOKEN"] == TOKEN
        assert not any(TOKEN in word for word in command)
    assert "finalize" in fake.calls[-1][0] and COMMIT in fake.calls[-1][0]


def test_failure_raises_without_the_token() -> None:
    fake = Fake({"upload": symbols.Result(1, f"denied {TOKEN}")})
    with pytest.raises(symbols.SymbolsError) as e:
        go(fake)
    assert TOKEN not in str(e.value)
    assert len(fake.calls) == 2


def test_already_existing_release_passes() -> None:
    fake = Fake({"new": symbols.Result(1, "error: release already exists")})
    assert go(fake)
    assert len(fake.calls) == 3


def test_not_configured_skips(capsys: pytest.CaptureFixture[str]) -> None:
    fake = Fake()
    assert not go(fake, secrets.fake({"sentry_org": "acme"}), cli=False)
    out = capsys.readouterr().out
    assert "sentry-cli" in out and "sentry_token" in out and TOKEN not in out
    assert fake.calls == []


def test_bad_commit() -> None:
    with pytest.raises(symbols.SymbolsError):
        symbols.upload_symbols("abc", [Path("x")], HAVE, Fake())
