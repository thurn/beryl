"""Verdicts for failures that Ignite recorded as regressions, which the `ci` query adds to the
verdicts of the old CI (docs/efficiency-dashboard.md, "CI accounting").

Since Ignite replaced the old CI, nothing writes `verdicts` rows. Each check that fails at a
tip is recorded in `ignite_regressions` with its repair ticket and the repair's state, and the
repair's landed commits (the ticket's `enact_commits`) say what the fix changed. From those:

- A regression whose repair is `fixed` is a `catch` when a commit the repair landed changed
  product code, and `stale` when every file it changed is a test, a document or a check's
  setting (the check was wrong, not the product).
- A `retired` regression, whose check was switched off instead of fixed, is `flaky`.
- An `open` or `reopened` regression, and a fixed one whose repair landed no commit the store
  knows, has no verdict yet.

A regression names a failing test (`client-test:game_probe::all::...`), while the run log's
`checks` rows are per family under the lane's name (`client-test`). The regression counts for
the check whose name is the regression's check name, or else the longest prefix of it that ends
before a `:`.
One repair ticket counts once for each check it repaired, however many tests failed in it.
The verdict is dated by the repair's last landed commit, or the ticket's close when none is
known.
"""

from __future__ import annotations

import sqlite3
from collections import defaultdict

from . import ticket_ids
from .facts import Facts
from .scope import Scope

# Path components and file names that mark a file as a test of the product.
TEST_DIRECTORIES: frozenset[str] = frozenset({"tests", "test", "fixtures"})
TEST_STEMS: frozenset[str] = frozenset({"tests", "test"})
TEST_SUFFIXES: tuple[str, ...] = (
    "_test.rs",
    "_tests.rs",
    "_test.py",
    "_tests.py",
    "_test.swift",
)
# Files that are not product code though they are not tests: documents, and the settings of
# Ignite's checks.
SETTING_PREFIXES: tuple[str, ...] = ("docs/", "ignite/checks/")


def is_product(path: str) -> bool:
    """Whether a changed file is product code: not a test, a document or a check's setting."""
    if path.startswith(SETTING_PREFIXES) or path.endswith(".md"):
        return False
    parts = path.split("/")
    name = parts[-1]
    stem = name.rsplit(".", 1)[0]
    return not (
        any(p in TEST_DIRECTORIES for p in parts[:-1])
        or stem in TEST_STEMS
        or name.startswith("test_")
        or name.endswith(TEST_SUFFIXES)
    )


def check_names(db: sqlite3.Connection, script: str) -> dict[str, str]:
    """Each check's lane in the run log's `checks` rows for `script`, by check name."""
    return {
        str(name): str(lane)
        for lane, name in db.execute(
            'SELECT DISTINCT lane, "check" FROM checks WHERE script = ? ORDER BY lane',
            (script,),
        )
    }


def repair_ticket(db: sqlite3.Connection, ticket: str) -> str:
    """The stored ID of a regression's repair ticket. The hub records IDs without the leading
    `T` (`AWAF2`), which `ticket_ids.stored` does not resolve, so the aliases are tried
    first."""
    row = db.execute(
        "SELECT bead FROM ticket_aliases WHERE alias IN (?, ?) ORDER BY alias = ? DESC",
        (ticket, "T" + ticket, ticket),
    ).fetchone()
    return str(row[0]) if row else ticket_ids.stored(db, ticket)


def matched(check: str, names: dict[str, str]) -> str | None:
    """The run log's check that a regression's failing test belongs to."""
    parts = check.split(":")
    for count in range(len(parts), 0, -1):
        candidate = ":".join(parts[:count])
        if candidate in names:
            return candidate
    return None


def regression_verdicts(
    db: sqlite3.Connection, facts: Facts, scope: Scope, script: str
) -> dict[tuple[str, str], dict[str, int]]:
    """The verdicts of the regressions dated in the range, as counts by (lane, check) and
    verdict, for the checks of `script`. Nothing for a script other than tip verification
    (`ci`), where a regression is found, or when the scope names a host, since the hub's
    records belong to no host."""
    if script != "ci" or scope.host:
        return {}
    names = check_names(db, script)
    history = facts.history()
    # One verdict per repair ticket and check, however many failing tests it repaired.
    seen: dict[tuple[str, str], str] = {}
    for check, ticket, state in db.execute(
        "SELECT check_name, ticket, state FROM ignite_regressions ORDER BY check_name"
    ):
        name = matched(str(check), names)
        if name is None:
            continue
        repair = repair_ticket(db, str(ticket))
        if state == "retired":
            seen.setdefault((repair, name), "flaky")
        elif state == "fixed":
            landed = history.by_bead.get(repair, [])
            if landed:
                catch = any(is_product(p) for c in landed for p in c.paths)
                seen[(repair, name)] = "catch" if catch else "stale"
    found: dict[tuple[str, str], dict[str, int]] = defaultdict(dict)
    for (repair, name), verdict in seen.items():
        landed = history.by_bead.get(repair, [])
        closed = facts.beads[repair].closed if repair in facts.beads else None
        when = landed[-1].time if landed else closed
        if scope.range.holds(when):
            counts = found[(names[name], name)]
            counts[verdict] = counts.get(verdict, 0) + 1
    return dict(found)
