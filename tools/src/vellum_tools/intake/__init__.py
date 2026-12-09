"""`vl intake`: turns what players send into tickets. `reports` files the bug reports in the
intake Worker's bucket (`reports`), and `own` marks this machine's install of the game as the
owner's, so that its reports are filed open."""

from __future__ import annotations

import argparse
import re
import sys

from .. import bugs, secrets
from .crashes import crashes_cmd
from .reports import reports_cmd

INSTALL_ID: re.Pattern[str] = re.compile(r"[0-9a-f]{32}")


def own_cmd(_args: argparse.Namespace) -> int:
    """Adds this install's id to `owner_install_ids` in the secrets file, printing only that
    it did so, never the id."""
    path = bugs.app_data_dir() / "telemetry" / "install-id"
    try:
        ident = path.read_text(encoding="utf-8").strip()
    except FileNotFoundError:
        ident = ""
    if not INSTALL_ID.fullmatch(ident):
        print(
            "intake own: this install has no id. An install gets one only after its "
            "player says yes to the Analytics prompt."
        )
        return 1
    try:
        added = secrets.add_to_list(secrets.default_path(), "owner_install_ids", ident)
    except secrets.SecretsError as error:
        print(f"intake own: {error}", file=sys.stderr)
        return 1
    if added:
        print("intake own: added this install to owner_install_ids")
    else:
        print("intake own: this install is already in owner_install_ids")
    return 0


def register(sub: argparse._SubParsersAction[argparse.ArgumentParser]) -> None:
    p = sub.add_parser("intake", help="file what players send as tickets")
    verbs = p.add_subparsers(dest="verb", required=True)
    v = verbs.add_parser(
        "reports", help="file a ticket for each new bug report in the reports bucket"
    )
    v.set_defaults(func=reports_cmd)
    v = verbs.add_parser(
        "own",
        help="mark this machine's install as the owner's, so its reports file open",
    )
    v.set_defaults(func=own_cmd)
    v = verbs.add_parser(
        "crashes", help="file a ticket for each new crash issue in Sentry"
    )
    v.set_defaults(func=crashes_cmd)
