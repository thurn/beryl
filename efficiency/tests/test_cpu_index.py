"""The fleet CPU price index and operations per landing in `just efficiency cpu`, over small
synthetic stores: a change in ticket size moves the volume and not the index, a change in unit
cost moves the index, and the per-landing counts group a command's rows into one command.
"""

from __future__ import annotations

import json
import sqlite3
from pathlib import Path

import pytest

from vellum_efficiency import paths, store
from tests.test_cpu import _seed_record, _seed_ticket, query

RUST_T = 1.0
CLIENT_T = 3.0


def seed_week(
    conn: sqlite3.Connection,
    first_id: int,
    day: str,
    commands: int,
    client_t: float,
) -> None:
    """`commands` runs of `ignite check`, an hour apart, each writing a `rust` row (1 T) and
    a `client` row (`client_t` T) that end together."""
    for n in range(commands):
        moment = f"{day}T{1 + n:02d}:00:00Z"
        for offset, (family, t_instr) in enumerate(
            (("rust", RUST_T), ("client", client_t))
        ):
            _seed_record(
                conn,
                first_id + 2 * n + offset,
                session="worker-1",
                klass="agent",
                verb="check",
                family=family,
                wall_s=60.0,
                instructions=t_instr * 1e12,
                at_time=moment,
            )


def seed_start(conn: sqlite3.Connection) -> None:
    # The first record falls in a week before the compared ones, which the index skips
    # because the records cover it only in part.
    _seed_record(
        conn,
        1,
        klass="tip",
        verb="tip",
        instructions=1e12,
        at_time="2026-11-18T00:00:00Z",
    )


def landings(conn: sqlite3.Connection, prefix: str, day: str, count: int) -> None:
    for n in range(count):
        _seed_ticket(conn, f"{prefix}{n}", landed_at=f"{day}T07:{n:02d}:00Z")


def test_bigger_tickets_move_the_volume_and_not_the_price_index(
    tmp_path: Path, cache: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    conn = store.open_store(paths.store())
    with conn:
        seed_start(conn)
        # Week one: 6 checks for 4 landings. Week two: twice the checks for half the
        # landings, at the same unit costs.
        seed_week(conn, 100, "2026-11-24", 6, CLIENT_T)
        landings(conn, "A", "2026-11-24", 4)
        seed_week(conn, 200, "2026-12-02", 12, CLIENT_T)
        landings(conn, "B", "2026-12-02", 2)
    conn.close()

    weeks = query(capsys, "cpu")["index_weeks"]
    assert isinstance(weeks, list) and len(weeks) == 2
    one, two = weeks
    assert (one["price_index"], two["price_index"]) == (100.0, 100.0)
    assert two["gate"] == 100.0
    assert two["matched_percent"] == 100.0
    assert (one["t_instructions_per_landing"], two["t_instructions_per_landing"]) == (
        6.0,
        24.0,
    )
    assert two["volume_index"] == 400.0
    # Each command wrote two rows that end together, so it counts once.
    assert (one["checks_per_landing"], two["checks_per_landing"]) == (1.5, 6.0)


def test_cheaper_operations_move_the_price_index(
    tmp_path: Path, cache: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    conn = store.open_store(paths.store())
    with conn:
        seed_start(conn)
        seed_week(conn, 100, "2026-11-24", 6, CLIENT_T)
        landings(conn, "A", "2026-11-24", 3)
        # The same operations for the same landings, with the client check half the cost:
        # the basket costs (6 x 1 + 6 x 1.5) / (6 x 1 + 6 x 3) = 62.5% of what it did.
        seed_week(conn, 200, "2026-12-02", 6, CLIENT_T / 2)
        landings(conn, "B", "2026-12-02", 3)
        conn.execute(
            """INSERT INTO ignite_tip_rounds (host, "commit", started_at, finished_at, state)
            VALUES ('jarvis', 'abc', '2026-12-02T00:00:00Z', '2026-12-02T00:10:00Z',
                'verified')"""
        )
        conn.execute(
            "INSERT INTO commits (sha, time, paths) VALUES ('c1', '2026-12-02T20:00:00Z', ?)",
            (
                json.dumps(
                    ["engine/crates/vellum_rules/src/a.rs", "docs/b.md", "engine/x"]
                ),
            ),
        )
        conn.execute(
            "UPDATE beads SET enact = ? WHERE id = 'by-b0'",
            (json.dumps({"enact_commits": "c1"}),),
        )
    conn.close()

    found = query(capsys, "cpu")
    weeks = found["index_weeks"]
    assert isinstance(weeks, list)
    two = weeks[-1]
    assert two["price_index"] == 62.5
    assert two["gate"] == 62.5
    # No development-loop operation ran in either week, so that part has no index.
    assert two["dev"] is None
    assert two["volume_index"] == 100.0
    assert two["tip_rounds"] == 1
    assert two["areas"] == {"engine": 33.3, "other": 66.7}


def test_a_landing_that_gates_in_bursts_counts_as_one_land_command(
    tmp_path: Path, cache: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """One `ignite land` gates, waits four minutes for cores, builds, and gates again after
    the integration branch moved: one command, though its rows come in three bursts. The
    session then runs `ignite test` and lands again two minutes later, a second command, and
    after ten idle minutes lands a third time, a third command."""
    conn = store.open_store(paths.store())
    rows = [
        # (verb, class, end, wall seconds)
        ("land", "land", "2026-12-02T10:01:00Z", 50.0),
        ("land", "land", "2026-12-02T10:01:05Z", 40.0),
        ("build", "land", "2026-12-02T10:06:00Z", 60.0),
        ("land", "land", "2026-12-02T10:09:00Z", 30.0),
        ("test", "agent", "2026-12-02T10:10:00Z", 20.0),
        ("land", "land", "2026-12-02T10:12:00Z", 30.0),
        ("land", "land", "2026-12-02T10:23:00Z", 30.0),
    ]
    with conn:
        seed_start(conn)
        seed_week(conn, 100, "2026-11-24", 3, CLIENT_T)
        landings(conn, "A", "2026-11-24", 1)
        for n, (verb, klass, at_time, wall_s) in enumerate(rows):
            _seed_record(
                conn,
                200 + n,
                session="worker-1",
                klass=klass,
                verb=verb,
                wall_s=wall_s,
                at_time=at_time,
            )
        landings(conn, "B", "2026-12-02", 1)
    conn.close()

    weeks = query(capsys, "cpu")["index_weeks"]
    assert isinstance(weeks, list)
    assert weeks[-1]["lands_per_landing"] == 3.0


def test_a_check_with_a_build_filled_gap_counts_as_one_check_command(
    tmp_path: Path, cache: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """One `ignite check` lists its tests by building test binaries: its `agent/check` rows
    end, a build row runs for four minutes, and more check rows follow. That is one command.
    A build with no check row near it (from `ignite test`) is no command, and a second
    check ten minutes later is a second command."""
    conn = store.open_store(paths.store())
    rows = [
        # (verb, class, end, wall seconds)
        ("check", "agent", "2026-12-02T10:00:10Z", 5.0),
        ("check", "agent", "2026-12-02T10:00:12Z", 5.0),
        ("build", "agent", "2026-12-02T10:04:10Z", 235.0),
        ("check", "agent", "2026-12-02T10:04:20Z", 8.0),
        ("build", "agent", "2026-12-02T10:30:00Z", 60.0),
        ("check", "agent", "2026-12-02T10:14:20Z", 8.0),
    ]
    with conn:
        seed_start(conn)
        seed_week(conn, 100, "2026-11-24", 3, CLIENT_T)
        landings(conn, "A", "2026-11-24", 1)
        for n, (verb, klass, at_time, wall_s) in enumerate(rows):
            _seed_record(
                conn,
                300 + n,
                session="worker-2",
                klass=klass,
                verb=verb,
                wall_s=wall_s,
                at_time=at_time,
            )
        landings(conn, "B", "2026-12-02", 1)
    conn.close()

    weeks = query(capsys, "cpu")["index_weeks"]
    assert isinstance(weeks, list)
    assert weeks[-1]["checks_per_landing"] == 2.0


def test_one_ignite_test_with_a_build_between_its_rows_counts_as_one_command(
    tmp_path: Path, cache: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """One `ignite test` writes `agent/test` rows, a product build of over 15 seconds runs
    between them, and more `agent/test` rows follow: one command. A second `ignite test`
    ten minutes later is a second command, and a build with no test row is no command.
    """
    conn = store.open_store(paths.store())
    rows = [
        ("test", "2026-12-02T10:00:10Z", 5.0),
        ("build", "2026-12-02T10:03:30Z", 200.0),
        ("test", "2026-12-02T10:03:40Z", 8.0),
        ("test", "2026-12-02T10:13:40Z", 8.0),
        ("build", "2026-12-02T10:40:00Z", 60.0),
    ]
    with conn:
        seed_start(conn)
        seed_week(conn, 100, "2026-11-24", 3, CLIENT_T)
        landings(conn, "A", "2026-11-24", 1)
        for n, (verb, at_time, wall_s) in enumerate(rows):
            _seed_record(
                conn,
                300 + n,
                session="worker-2",
                klass="agent",
                verb=verb,
                wall_s=wall_s,
                at_time=at_time,
            )
        landings(conn, "B", "2026-12-02", 1)
    conn.close()

    weeks = query(capsys, "cpu")["index_weeks"]
    assert isinstance(weeks, list)
    assert weeks[-1]["tests_per_landing"] == 2.0
