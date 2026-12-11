"""What `sql` may run, and the hint a cloud session gets when it has no hub data.

A cloud session reads the hub's records through `ignite delegate efficiency sql '<query>'`
(the `efficiency` delegate in `ignite.toml`), which a fleet machine runs with an argument a
model wrote. So `sql` takes one `SELECT` or `WITH` query and nothing else, checked here and
again by an authorizer while it runs, on top of the store being opened read-only.

A cloud container has no hub token and no store of its own, so a query there found no rows
and said nothing. `cloud_hint` names the delegate instead. Whether this is a cloud session is
decided as `tools/src/vellum_tools/cloud_report.py` decides it: `session.json` exists in
`$IGNITE_CLOUD_DIR`, else in `/run/ignite-cloud`, where `ignite start --cloud-code` writes it.
"""

from __future__ import annotations

import os
import re
import sqlite3
from collections.abc import Iterator, Mapping
from contextlib import contextmanager
from pathlib import Path

CLOUD_DIR: str = "/run/ignite-cloud"

# A query starts with one of these words, after any spaces.
FIRST_WORD: re.Pattern[str] = re.compile(r"\s*(select|with)\b", re.IGNORECASE)

# The authorizer's actions a query needs: reading columns, calling functions, the select
# itself and a recursive `WITH`. Every other action, such as a write, `ATTACH` or `PRAGMA`,
# is refused.
ALLOWED: set[int] = {
    sqlite3.SQLITE_SELECT,
    sqlite3.SQLITE_READ,
    sqlite3.SQLITE_FUNCTION,
    sqlite3.SQLITE_RECURSIVE,
}


class NotAQuery(ValueError):
    """`sql` was given something other than one `SELECT` or `WITH` query."""


def check_query(text: str) -> str:
    """`text` without a trailing `;`, or `NotAQuery` when it is not one `SELECT` or `WITH`
    statement. `sqlite3.complete_statement` reads quotes and comments, so a `;` inside a
    string does not end the statement."""
    if not FIRST_WORD.match(text):
        raise NotAQuery("sql takes one query that starts with SELECT or WITH")
    for i, ch in enumerate(text):
        if ch == ";" and sqlite3.complete_statement(text[: i + 1]):
            if text[i + 1 :].strip():
                raise NotAQuery("sql takes one query, not several")
            return text[:i]
    return text


def _authorize(
    action: int, _a: str | None, _b: str | None, _db: str | None, _view: str | None
) -> int:
    return sqlite3.SQLITE_OK if action in ALLOWED else sqlite3.SQLITE_DENY


@contextmanager
def queries_only(db: sqlite3.Connection) -> Iterator[None]:
    """While inside, SQLite refuses to prepare any statement that does more than read."""
    db.set_authorizer(_authorize)
    try:
        yield
    finally:
        db.set_authorizer(None)


def in_cloud(env: Mapping[str, str] = os.environ) -> bool:
    return (Path(env.get("IGNITE_CLOUD_DIR") or CLOUD_DIR) / "session.json").exists()


def cloud_hint(store: Path) -> str | None:
    """One line for a cloud session whose store at `store` holds no hub records, else `None`.
    The caller has checked `in_cloud`."""
    found = None
    if store.exists():
        db = sqlite3.connect(f"{store.resolve().as_uri()}?mode=ro", uri=True)
        try:
            found = db.execute("SELECT 1 FROM ignite_records LIMIT 1").fetchone()
        except sqlite3.Error:
            pass
        finally:
            db.close()
    if found is not None:
        return None
    return (
        "efficiency: this cloud session has no hub data, so queries find no rows; run "
        "`ignite delegate efficiency <query> ...` (sql, cpu, ticket, session) to have a "
        "fleet machine answer"
    )
