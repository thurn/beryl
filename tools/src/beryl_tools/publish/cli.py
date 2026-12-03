"""`by publish`: the subcommands. Only `check-secrets` is implemented so far."""

from __future__ import annotations

import argparse
import sys

from .. import secrets


def check_secrets(args: argparse.Namespace) -> int:
    """Prints which keys are present and which are missing, never a value. Exits 0 even when
    nothing is configured, so a scheduled run files no failure."""
    try:
        have = secrets.load()
    except secrets.SecretsError as e:
        print(f"publish: {e}", file=sys.stderr)
        return 1
    print(f"secrets file: {have.source}")
    for key in secrets.KNOWN_KEYS:
        print(f"{'present' if have.has(key) else 'missing'}: {key}")
    if have.missing():
        print("not configured: " + ", ".join(have.missing()))
    return 0


def not_implemented(args: argparse.Namespace) -> int:
    print(f"publish {args.verb}: not implemented")
    return 1


def register(sub: argparse._SubParsersAction[argparse.ArgumentParser]) -> None:
    p = sub.add_parser("publish", help="build, sign and publish the app's channels")
    verbs = p.add_subparsers(dest="verb", required=True)
    v = verbs.add_parser("check-secrets", help="which secrets keys are present")
    v.set_defaults(func=check_secrets)
    stubs: list[tuple[str, str, list[tuple[str, dict[str, object]]]]] = [
        (
            "nightly",
            "publish the newest master to canary",
            [("--dry-run", {"action": "store_true"})],
        ),
        (
            "promote",
            "publish a canary version to public",
            [("sha", {"nargs": "?"}), ("--due", {"action": "store_true"})],
        ),
        ("hold", "set the hold flag", [("reason", {})]),
        ("unhold", "clear the hold flag", []),
        ("rollback", "publish an older commit again", [("sha", {})]),
        (
            "public",
            "switch the public channel on or off",
            [("state", {"choices": ["on", "off"]})],
        ),
        ("status", "channels, serials, hold and canary ages", []),
    ]
    for name, help_text, arguments in stubs:
        v = verbs.add_parser(name, help=help_text)
        for arg, kwargs in arguments:
            v.add_argument(arg, **kwargs)  # pyre-ignore[6]
        v.set_defaults(func=not_implemented)
