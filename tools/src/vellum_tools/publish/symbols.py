"""Uploads a release's debug files to Sentry so a crash from it can be symbolicated.

The release build splits debug information out of the shipped binaries (`.dSYM` on macOS, `.pdb`
on Windows). This module creates a Sentry release named by the 40-hex commit, uploads those files
with `sentry-cli debug-files upload` and finalizes the release. `sentry-cli` is an external
command on `PATH`, installed by the owner when Sentry is set up: the chunked upload is not
practical with the standard library alone.

The auth token reaches the child only through the environment variable `SENTRY_AUTH_TOKEN`. It
is never on a command line and never printed, including in the child's own output.
"""

from __future__ import annotations

import os
import re
import shutil
import subprocess
from pathlib import Path
from typing import Callable, Mapping, Sequence

from .. import secrets

KEYS: tuple[str, ...] = ("sentry_org", "sentry_project", "sentry_token")
COMMIT_PATTERN: re.Pattern[str] = re.compile(r"[0-9a-f]{40}")
# What `sentry-cli releases new` says when a retry finds the release already made.
ALREADY_PATTERN: re.Pattern[str] = re.compile(
    r"already (exists|uploaded)", re.IGNORECASE
)


class SymbolsError(Exception):
    """The upload failed, so the release must not be published. Holds no secret."""


class Result:
    """What a finished command reports."""

    def __init__(self, returncode: int, output: str = "") -> None:
        self.returncode = returncode
        self.output = output


# Runs `command` with exactly `env` as its environment. Tests replace it with a fake.
Runner = Callable[[Sequence[str], Mapping[str, str]], Result]


def run_command(command: Sequence[str], env: Mapping[str, str]) -> Result:
    done = subprocess.run(
        list(command),
        env=dict(env),
        check=False,
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        errors="replace",
    )
    return Result(done.returncode, done.stdout)


def missing_pieces(
    have: secrets.Secrets, which: Callable[[str], str | None]
) -> list[str]:
    """Names what `upload_symbols` needs and lacks: the `sentry-cli` command or a Sentry key."""
    missing = have.missing(KEYS)
    if which("sentry-cli") is None:
        missing.insert(0, "sentry-cli")
    return missing


def upload_symbols(
    commit: str,
    debug_paths: Sequence[Path],
    have: secrets.Secrets | None = None,
    runner: Runner = run_command,
    which: Callable[[str], str | None] = shutil.which,
    base_env: Mapping[str, str] | None = None,
) -> bool:
    """Creates the release `commit`, uploads `debug_paths` and finalizes the release. Returns
    False after printing `not configured` when `sentry-cli` or a Sentry key is absent, so the
    publish goes on, and True when the symbols are uploaded. Raises `SymbolsError` when any step
    fails: a release without symbols is not published."""
    if not COMMIT_PATTERN.fullmatch(commit):
        raise SymbolsError(f"{commit!r} is not a 40-hex commit")
    have = secrets.load() if have is None else have
    absent = missing_pieces(have, which)
    if absent:
        print(f"not configured: {', '.join(absent)}")
        return False
    paths = [str(p) for p in debug_paths]
    if not paths:
        raise SymbolsError("no debug files to upload")
    token = str(have.get("sentry_token"))
    env = dict(os.environ if base_env is None else base_env)
    env["SENTRY_AUTH_TOKEN"] = token
    org, project = str(have.get("sentry_org")), str(have.get("sentry_project"))
    scope = ["--org", org, "--project", project]
    # `sentry-cli` 3 takes `--org` and `--project` only after the subcommand
    # (`debug-files upload --org ...`) and refuses them after `debug-files` alone.
    steps: list[tuple[str, list[str], bool]] = [
        ("create the release", ["releases", "new", *scope, commit], True),
        ("upload debug files", ["debug-files", "upload", *scope, *paths], False),
        ("finalize the release", ["releases", "finalize", *scope, commit], False),
    ]
    for what, args, tolerate_existing in steps:
        result = runner(["sentry-cli", *args], env)
        if result.returncode == 0:
            continue
        output = result.output.replace(token, "***")
        if tolerate_existing and ALREADY_PATTERN.search(output):
            continue
        raise SymbolsError(
            f"sentry-cli failed to {what} (exit {result.returncode}): {output.strip()[-500:]}"
        )
    print(f"uploaded {len(paths)} debug path(s) for {commit[:12]}")
    return True
