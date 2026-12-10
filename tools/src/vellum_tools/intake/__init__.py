"""`vl intake`: turns what players send into tickets. `reports` files the bug reports in the
intake Worker's bucket, and `crashes` files the new crash issues in Sentry."""

from __future__ import annotations

import argparse

from .crashes import crashes_cmd
from .reports import reports_cmd


def register(sub: argparse._SubParsersAction[argparse.ArgumentParser]) -> None:
    p = sub.add_parser("intake", help="file what players send as tickets")
    verbs = p.add_subparsers(dest="verb", required=True)
    v = verbs.add_parser(
        "reports", help="file a ticket for each new bug report in the reports bucket"
    )
    v.set_defaults(func=reports_cmd)
    v = verbs.add_parser(
        "crashes", help="file a ticket for each new crash issue in Sentry"
    )
    v.set_defaults(func=crashes_cmd)
