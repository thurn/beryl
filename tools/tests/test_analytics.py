"""`vl analytics` against a fake PostHog client and the in-memory bucket: how `games` joins a
game with its result, which properties `events` shows, and how `game last` finds a replay.
"""

import gzip
from pathlib import Path
from typing import Any

from vellum_tools import analytics
from vellum_tools.publish.store import MemoryStore

INSTALL = "a1b2c3d4e5f6" + "0" * 20
FACTS = {"commit": "abc", "platform": "macos", "cpu_brand": "M3", "adapter_name": "gpu"}


class FakePosthog:
    """Answers every query with the same events, and keeps the queries it was asked."""

    def __init__(self, events: list[tuple[str, str, dict[str, Any]]]) -> None:
        self.events = events
        self.queries: list[str] = []

    def call(self, method: str, path: str, body: Any = None) -> Any:
        assert (method, path) == ("POST", "/query/")
        assert body["query"]["kind"] == "HogQLQuery"
        self.queries.append(body["query"]["query"])
        rows = [[t, e, INSTALL, {**FACTS, **p}] for t, e, p in self.events]
        if "order by timestamp desc" in self.queries[-1]:
            games = [p["game"] for _, e, p in self.events if e == "match_started"]
            return {"columns": ["game"], "results": [[games[-1]]]}
        return {"columns": ["t", "e", "i", "p"], "results": rows}


def posthog() -> FakePosthog:
    return FakePosthog(
        [
            (
                "2026-12-01T10:00:00Z",
                "match_started",
                {"decks": ["wu", "wu"], "effort": "3", "game": "g1"},
            ),
            (
                "2026-12-01T10:10:00Z",
                "game_finished",
                {"result": "win", "turns": 9, "duration_s": 540.4, "game": "g1"},
            ),
            (
                "2026-12-02T09:00:00Z",
                "match_started",
                {"decks": ["wu", "wu"], "effort": "5", "game": "g2"},
            ),
        ]
    )


def test_games_joins_finished_and_unfinished() -> None:
    columns, rows = analytics.games(posthog(), "7d")
    by_game = {r[columns.index("game")]: r for r in rows}
    assert by_game["g1"][columns.index("result")] == "win"
    assert by_game["g1"][columns.index("turns")] == 9
    assert by_game["g1"][columns.index("duration")] == "540s"
    assert by_game["g2"][columns.index("result")] == "no result"
    assert by_game["g2"][columns.index("turns")] is None
    assert by_game["g1"][columns.index("install")] == INSTALL[:8]


def test_events_drops_device_facts_unless_asked() -> None:
    events = analytics.event_rows(posthog(), "2h")
    plain = analytics.events_table(events, facts=False)
    assert (
        "cpu_brand" not in plain
        and "adapter_name" not in plain
        and "commit" not in plain
    )
    assert '"effort": "3"' in plain
    assert "cpu_brand" in analytics.events_table(events, facts=True)


def test_since_and_filters_are_checked() -> None:
    fake = posthog()
    analytics.event_rows(fake, "30m", install="a1b2", event="match_started")
    assert "interval 30 minute" in fake.queries[0]
    assert "startsWith(distinct_id, 'a1b2')" in fake.queries[0]
    for bad in ("soon", "2 h"):
        try:
            analytics.interval(bad)
        except analytics.AnalyticsError:
            continue
        raise AssertionError(bad)
    try:
        analytics.event_rows(fake, "2h", event="x' or 1=1 --")
    except analytics.AnalyticsError:
        pass
    else:
        raise AssertionError("an event name with a quote was accepted")


def test_game_last_finds_the_replay_and_saves_it(tmp_path: Path, capsys: Any) -> None:
    bucket = MemoryStore()
    replay = b'{"actions": []}'
    key = f"replays/2026-12-02/{INSTALL}/g2.json.gz"
    for k, data in (
        (f"replays/2026-12-01/{INSTALL}/g1.json.gz", b"old"),
        (key, gzip.compress(replay)),
    ):
        bucket.put(k, data, "application/gzip", "no-store")
    assert analytics.replay_key(bucket, "g2") == key
    assert analytics.replay_key(bucket, "g3") is None

    seen: list[bytes] = []

    def review(path: Path) -> str:
        seen.append(path.read_bytes())
        return "TRANSCRIPT\n"

    out = tmp_path / "out"
    assert analytics.show_game(posthog(), bucket, "last", out, review) == 0
    assert seen == [replay]
    assert (out / "g2.json.gz").read_bytes() == gzip.compress(replay)
    assert (out / "g2.transcript.txt").read_text() == "TRANSCRIPT\n"
    assert "TRANSCRIPT" in capsys.readouterr().out
