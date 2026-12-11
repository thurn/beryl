"""`just crash-check` proves that a crash from a release build reaches Sentry.

It builds the release app, then runs it twice with no window over a scratch home folder whose
settings already allow crash reports. The first run has `VELLUM_CRASH_CHECK=<run id>`, which
makes the client panic once its telemetry has started, with the event tagged
`vellum.check=<run id>`; the panic is written to the spool and the process dies. The second run
has the variable empty, which keeps its telemetry on for a windowless run without a panic, and
its uploader sends the spooled event to the project's Sentry DSN. The command then asks the
Sentry API for up to three minutes for an issue with an event of that tag, and requires the
event's frames to be symbolicated: one of them must be `panic_for_check`, the function that
panicked, resolved by Sentry from the debug file. It resolves the issue so that the intake files
nothing for it, and exits 0. The `sentry_*` secrets name the project it asks.

Before the first run it uploads the build's debug files with `sentry-cli`, as a publish does: on
macOS a `.dSYM` that `dsymutil` makes from the binary, on Windows the `.pdb` beside it, and on
Linux the binary itself, which keeps its line tables. A frame that Sentry cannot match to an
uploaded debug file through the event's `debug_meta` stays unsymbolicated, and the check fails.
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
from ..publish import symbols
from . import app, packaging

BUNDLE_ID = "com.playvellum"
# How long a run of the app may take. The first ends at its panic, the second after `--for`.
RUN_LIMIT_S = 120
UPLOAD_RUN = "20s"
# The function the check's panic starts in (`vellum_telemetry::crash::panic_for_check`).
PANIC_FUNCTION = "panic_for_check"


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


def debug_files(
    binary: Path, scratch: Path, platform: str = sys.platform
) -> list[Path]:
    """The debug files that symbolicate `binary`, made in `scratch` where they are not beside it.
    Raises `subprocess.CalledProcessError` when `dsymutil` fails."""
    if platform == "darwin":
        dsym = scratch / f"{binary.name}.dSYM"
        subprocess.run(
            ["dsymutil", str(binary), "-o", str(dsym)],
            stdin=subprocess.DEVNULL,
            capture_output=True,
            check=True,
        )
        return [dsym]
    if platform == "win32":
        return [binary.with_suffix(".pdb")]
    return [binary]


def symbolicated_frame(event: dict[str, Any]) -> dict[str, Any] | None:
    """The frame of the check's panic, when Sentry symbolicated it from an uploaded debug file."""
    for frame in crashes.frames_of(crashes.exception_of(event)):
        if frame.get("symbolicatorStatus") == "symbolicated" and PANIC_FUNCTION in str(
            frame.get("function") or ""
        ):
            return frame
    return None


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
        try:
            found = debug_files(packaging.RELEASE_BINARY, Path(folder))
            if not symbols.upload_symbols(None, found, have):
                return deps.CANNOT_RUN
        except (subprocess.CalledProcessError, symbols.SymbolsError) as error:
            print(
                f"crash-check: cannot upload the debug files: {error}", file=sys.stderr
            )
            return deps.CANNOT_RUN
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
    try:
        events = [sentry.latest_event(str(issue["id"])) for issue in issues]
    except crashes.SentryError as error:
        print(f"crash-check: FAILED: {error}")
        return 1
    resolve(sentry, issues)
    frames = [symbolicated_frame(event) for event in events]
    if not any(frames):
        statuses = sorted(
            {
                str(frame.get("symbolicatorStatus"))
                for event in events
                for frame in crashes.frames_of(crashes.exception_of(event))
            }
        )
        print(
            f"crash-check: FAILED: no frame is a symbolicated {PANIC_FUNCTION} "
            f"(frame statuses: {', '.join(statuses) or 'none'})"
        )
        return 1
    frame = next(f for f in frames if f)
    print(
        f"crash-check: symbolicated {frame.get('function')} at "
        f"{frame.get('filename')}:{frame.get('lineNo')}"
    )
    print("crash-check: passed")
    return 0
