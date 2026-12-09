"""`just efficiency tokens` over small synthetic stores: a shift between models moves the
volume and not the price index, costlier requests on the same models move the index, and the
drivers beside them count what they say."""

from __future__ import annotations

import sqlite3
from pathlib import Path

import pytest

from vellum_efficiency import paths, store
from tests.test_cpu import _seed_ticket, query

OPUS = "claude-opus-5-5"
SONNET = "claude-sonnet-5-5"


def seed_request(
    conn: sqlite3.Connection,
    message: str,
    time: str,
    model: str,
    dollars: float | None,
    *,
    transcript: str = "t1",
    context: int = 1000,
    prefix: int = 100,
    output: int = 10,
    fresh: int = 100,
    cache_read: int = 900,
) -> None:
    conn.execute(
        """INSERT INTO requests
        (host, provider, transcript, message, time, model, input_tokens, cache_write_tokens,
         cache_read_tokens, output_tokens, dollars, context_tokens, prefix_tokens)
        VALUES ('jarvis', 'claude', ?, ?, ?, ?, ?, 0, ?, ?, ?, ?, ?)""",
        (
            transcript,
            message,
            time,
            model,
            fresh,
            cache_read,
            output,
            dollars,
            context,
            prefix,
        ),
    )


def seed_week(
    conn: sqlite3.Connection, day: str, mix: dict[str, tuple[int, float]], **kw: object
) -> None:
    """For each model, its count of requests at its dollars each, a minute apart."""
    n = 0
    for model, (count, dollars) in mix.items():
        for _ in range(count):
            seed_request(
                conn,
                f"{day}-{n}",
                f"{day}T01:{n // 60:02d}:{n % 60:02d}Z",
                model,
                dollars,
                **kw,  # type: ignore[arg-type]
            )
            n += 1


def seed_landings(conn: sqlite3.Connection, prefix: str, day: str, count: int) -> None:
    for n in range(count):
        _seed_ticket(conn, f"{prefix}{n}", landed_at=f"{day}T00:{30 + n:02d}:00Z")


def seed_start(conn: sqlite3.Connection) -> None:
    # The first request falls in a week before the compared ones, which the report skips
    # because the requests cover it only in part.
    seed_request(conn, "start", "2026-11-18T00:00:00Z", OPUS, 1.0)


def test_a_shift_between_models_moves_the_volume_and_not_the_price_index(
    tmp_path: Path, cache: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    conn = store.open_store(paths.store())
    with conn:
        seed_start(conn)
        seed_week(conn, "2026-11-24", {OPUS: (30, 1.0), SONNET: (30, 0.2)})
        seed_landings(conn, "A", "2026-11-24", 4)
        # More requests per landing, mostly on the cheaper model, at the same unit costs.
        seed_week(conn, "2026-12-02", {OPUS: (20, 1.0), SONNET: (100, 0.2)})
        seed_landings(conn, "B", "2026-12-02", 4)
    conn.close()

    weeks = query(capsys, "tokens")["weeks"]
    assert isinstance(weeks, list) and len(weeks) == 2
    one, two = weeks
    assert (one["price_index"], two["price_index"]) == (100.0, 100.0)
    assert two["matched_percent"] == 100.0
    assert (one["dollars_per_landing"], two["dollars_per_landing"]) == (9.0, 10.0)
    assert two["volume_index"] == 111.1
    assert two["requests_per_landing"] == 30.0
    assert two["models"] == {"claude " + SONNET: 50.0, "claude " + OPUS: 50.0}


def test_costlier_requests_on_the_same_models_move_the_price_index(
    tmp_path: Path, cache: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    conn = store.open_store(paths.store())
    with conn:
        seed_start(conn)
        seed_week(conn, "2026-11-24", {OPUS: (30, 1.0), SONNET: (30, 0.2)})
        seed_landings(conn, "A", "2026-11-24", 3)
        # Opus requests cost twice as much, as when contexts grow: the basket costs
        # (30 x 2 + 30 x 0.2) / (30 x 1 + 30 x 0.2) = 183.3% of what it did.
        seed_week(
            conn,
            "2026-12-02",
            {OPUS: (30, 2.0), SONNET: (30, 0.2)},
            context=3000,
            prefix=500,
            fresh=300,
            cache_read=700,
        )
        # A request with no price counts in the requests and not in the dollars.
        seed_request(
            conn,
            "free",
            "2026-12-02T02:00:00Z",
            "gpt-unpriced",
            None,
            fresh=300,
            cache_read=700,
        )
        seed_landings(conn, "B", "2026-12-02", 3)
        _seed_ticket(conn, "R1", landed_at="2026-12-02T00:45:00Z", repair=1)
    conn.close()

    two = query(capsys, "tokens")["weeks"][-1]  # type: ignore[index]
    assert two["price_index"] == 183.3
    assert two["volume_index"] == 100.0
    assert two["median_context_tokens"] == 3000
    assert two["median_prefix_tokens"] == 500
    assert two["cache_read_percent"] == 70.0
    assert two["unpriced_percent"] == 1.6
    assert two["transcripts_per_landing"] == 0.33
    assert two["repairs_per_100_landings"] == 33.3
