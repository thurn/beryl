"""`just crash-check` proves that a crash from a release build reaches Sentry.

It builds the release app, then runs it twice with no window over a scratch home folder whose
settings already allow crash reports. The first run has `VELLUM_CRASH_CHECK=<run id>`, which
makes the client panic once its telemetry has started, with the event tagged
`vellum.check=<run id>`; the panic is written to the spool and the process dies. The second run
has the variable empty, which keeps its telemetry on for a windowless run without a panic, and
its uploader sends the spooled event to the project's Sentry DSN. The command then asks the
Sentry API for up to three minutes for an issue with an event of that tag, resolves it so that
the intake files nothing for it, and exits 0. The `sentry_*` secrets name the project it asks.
"""

from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
import tempfile
import uuid
from pathlib import Path
from typing import Any

from .. import deps, secrets
from ..intake import crashes
from . import app, packaging

BUNDLE_ID = "com.playvellum"
# How long a run of the app may take. The first ends at its panic, the second after `--for`.
RUN_LIMIT_S = 120
UPLOAD_RUN = "20s"


def crash_check_arguments(parser: argparse.ArgumentParser) -> None:
    parser.add_argument("--no-build", action="store_true")


def run_crash_check(args: argparse.Namespace) -> int:
    return crash_check(no_build=args.no_build)


def data_dir(home: Path) -> Path:
    """The installed app's data folder under a scratch `home` (`desktop_base` in
    `vellum_shell::dirs`)."""
    if sys.platform == "win32":
        return home / BUNDLE_ID
    if sys.platform == "darwin":
        return home / "Library" / "Application Support" / BUNDLE_ID
    return home / ".local" / "share" / BUNDLE_ID


def write_settings(data: Path) -> None:
    """Settings that have answered the Analytics prompt with crash reports on and gameplay logs
    off, so that nothing but the crash is sent."""
    data.mkdir(parents=True, exist_ok=True)
    (data / "settings.json").write_text(
        json.dumps(
            {
                "version": 2,
                "analytics_answered": True,
                "collect_crash_reports": True,
                "collect_gameplay_logs": False,
            }
        )
        + "\n",
        encoding="utf-8",
    )


def environment(home: Path, check: str) -> dict[str, str]:
    env = {
        key: value
        for key, value in os.environ.items()
        if key not in ("VELLUM_PROFILE", "XDG_DATA_HOME", "XDG_STATE_HOME")
        and not key.startswith("VELLUM_CRASH")
    }
    env.update(
        HOME=str(home),
        VELLUM_BUGS=str(home / "bugs"),
        VELLUM_NO_DIALOG="1",
        VELLUM_CRASH_CHECK=check,
    )
    if sys.platform == "win32":
        env.update(APPDATA=str(home), LOCALAPPDATA=str(home))
    return env


def run_app(home: Path, check: str, seconds: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [str(packaging.RELEASE_BINARY), *("--window", "none"), *("--for", seconds)],
        stdin=subprocess.DEVNULL,
        capture_output=True,
        text=True,
        env=environment(home, check),
        timeout=RUN_LIMIT_S,
        check=False,
    )


def resolve(sentry: crashes.Sentry, issues: list[dict[str, Any]]) -> None:
    """Resolves each issue so that it stays out of Sentry's unresolved list. The event has
    already arrived, which is what the check proves, and the intake skips issues whose latest
    event carries the tag, so a token that may not write is a warning, not a failure."""
    for issue in issues:
        try:
            sentry.resolve(str(issue["id"]))
        except crashes.SentryError as error:
            print(
                f"crash-check: issue {issue['id']} stays unresolved ({error}); the intake "
                "skips it, and resolving needs a token with the event:write scope"
            )
            return
    print("crash-check: resolved")


def crash_check(*, no_build: bool = False) -> int:
    try:
        have = secrets.load()
    except secrets.SecretsError as error:
        print(f"crash-check: {error}", file=sys.stderr)
        return deps.CANNOT_RUN
    missing = have.missing(crashes.NEEDED)
    if missing:
        print("crash-check: not configured: " + ", ".join(missing), file=sys.stderr)
        return deps.CANNOT_RUN
    sentry = crashes.Sentry(
        crashes.SENTRY_URL,
        have.get("sentry_org"),
        have.get("sentry_project"),
        have.get("sentry_token"),
    )
    if not no_build and app.build_release() != 0:
        return deps.CANNOT_RUN
    run = f"check-{uuid.uuid4().hex[:12]}"
    with tempfile.TemporaryDirectory(prefix="vellum-crash-check-") as folder:
        home = Path(folder) / "home"
        write_settings(data_dir(home))
        try:
            crashed = run_app(home, run, "60s")
            if crashed.returncode == 0:
                print(f"crash-check: FAILED: the app did not crash\n{crashed.stdout}")
                return 1
            print(
                f"crash-check: the app crashed (exit {crashed.returncode}), run {run}"
            )
            sent = run_app(home, "", UPLOAD_RUN)
        except subprocess.TimeoutExpired:
            print("crash-check: FAILED: the app did not end")
            return 1
        if sent.returncode != 0:
            print(f"crash-check: FAILED: the upload run exited {sent.returncode}")
            return 1
    print(f"crash-check: waiting up to {crashes.CHECK_WAIT} for the event in Sentry")
    try:
        issues = crashes.wait_for_check(sentry, run)
    except crashes.SentryError as error:
        print(f"crash-check: FAILED: {error}")
        return 1
    if not issues:
        print(f"crash-check: FAILED: no event tagged vellum.check={run} arrived")
        return 1
    ids = ", ".join(str(issue["id"]) for issue in issues)
    print(f"crash-check: the event arrived as issue {ids}")
    resolve(sentry, issues)
    print("crash-check: passed")
    return 0
