"""The Fleet view (`just efficiency fleet` and its pages) over a small synthetic store: each
day's value covers the 7 days before it, the price index chains from one trailing week to the
next, and a metric's page draws its trend."""

from __future__ import annotations

import json
from datetime import date, timedelta
from pathlib import Path

import pytest

from beryl_efficiency import paths, serve, store
from tests.test_cpu import _seed_record, _seed_ticket, query
from tests.test_token_index import OPUS, seed_request

FIRST = date(2026, 11, 20)
DAYS = 17  # 2026-11-20 to 2026-12-06
COSTLIER = date(2026, 12, 5)


def seed(conn: object) -> None:
    """Each day: three `rust` checks at 1 T (2 T on `COSTLIER`), three Opus requests at $1
    and one delivered landing."""
    for n in range(DAYS):
        day = FIRST + timedelta(days=n)
        t_instr = 2.0 if day == COSTLIER else 1.0
        for k in range(3):
            moment = f"{day.isoformat()}T1{k}:00:00Z"
            _seed_record(
                conn,  # type: ignore[arg-type]
                3 * n + k + 1,
                session="worker-1",
                klass="agent",
                verb="check",
                instructions=t_instr * 1e12,
                at_time=moment,
            )
            seed_request(conn, f"{day}-{k}", moment, OPUS, 1.0)  # type: ignore[arg-type]
        _seed_ticket(conn, f"D{n}", landed_at=f"{day.isoformat()}T12:30:00Z")  # type: ignore[arg-type]


def test_the_fleet_metrics_are_trailing_weeks_by_day(
    tmp_path: Path, cache: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    conn = store.open_store(paths.store())
    with conn:
        seed(conn)
    conn.close()

    found = query(capsys, "fleet")
    metrics = {m["name"]: m for m in found["metrics"]}  # type: ignore[union-attr]
    assert list(metrics) == [
        "cpu-price",
        "cpu-per-landing",
        "token-price",
        "dollars-per-landing",
        "repairs-per-100",
    ]
    cpu = metrics["cpu-price"]
    # The first window is the first whole day's week, 2026-11-21 to 2026-11-27, dated by
    # the day after it; the last ends with 2026-12-05.
    assert [p["at"][:10] for p in cpu["points"]][0] == "2026-11-28"
    assert [p["at"][:10] for p in cpu["points"]][-1] == "2026-12-06"
    assert [p["value"] for p in cpu["points"]][:-1] == [100.0] * 8
    # The last week holds 18 checks at 1 T and 3 at 2 T against 21 at 1 T: 24 / 21.
    assert cpu["latest"] == 114.3
    assert cpu["change_percent"] == 14.3
    assert metrics["cpu-per-landing"]["latest"] == 3.4
    assert metrics["token-price"]["latest"] == 100.0
    assert metrics["dollars-per-landing"]["latest"] == 3.0
    assert metrics["repairs-per-100"]["latest"] == 0.0

    one = query(capsys, "fleet", "cpu-price")
    assert one["metric"] == "cpu-price"
    assert [m["name"] for m in one["metrics"]] == ["cpu-price"]  # type: ignore[union-attr]


def test_the_fleet_pages_draw_each_metric(
    tmp_path: Path, cache: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    conn = store.open_store(paths.store())
    with conn:
        seed(conn)
    conn.close()

    overview = serve.respond("/fleet", "").body.decode()
    assert overview.count('class="tile"') == 5
    assert 'href="/fleet/cpu-price"' in overview
    detail = serve.respond("/fleet/cpu-price", "").body.decode()
    assert 'class="chart"' in detail
    assert detail.count('class="pt"') == 9
    assert "2026-12-06: 114.3" in detail
    assert json.loads(serve.respond("/fleet/cpu-price.json", "").body)["metric"] == (
        "cpu-price"
    )
    with pytest.raises(serve.Refused):
        serve.respond("/fleet/no-such-metric", "")
