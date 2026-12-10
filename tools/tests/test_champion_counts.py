"""The champion benchmark's per-deck report and the trend's per-deck creep rule."""

import json
from pathlib import Path

import pytest

from vellum_tools import champion_counts, count_trend
from vellum_tools.champion_counts import DeckRow


def summary(module: str, id_: str, ir: int) -> str:
    metrics = {"Ir": {"values": {"new": ir}}}
    profile = {"tool": "Callgrind", "data": {"total": {"metrics": metrics}}}
    return json.dumps({"module_path": module, "id": id_, "profiles": [profile]})


# Three decks: a mirror of `a`, and `a` and `b` against `c`.
COUNTS = {"a_a": 1000, "a_c": 3000, "b_c": 5000}
STEPS = {"a--a": 10, "a--c": 20, "b--c": 10, "dandan": 7}


def output() -> str:
    lines = [
        summary("lucca_counts::decide::pairing", id_, n) for id_, n in COUNTS.items()
    ]
    lines.append(summary("lucca_counts::dandan::shared_deck", "forgetful_fish", 99))
    lines.append(summary("lucca_counts::profile::rollouts", "corpus", 12345))
    lines += [json.dumps({"pairing": k, "steps": v}) for k, v in STEPS.items()]
    return "\n".join(lines)


def test_the_gate_sums_only_the_decide_group() -> None:
    counts = champion_counts.decide_counts(output())
    assert counts == COUNTS
    assert sum(counts.values()) == 9000


def test_a_deck_sums_its_pairings_and_a_mirror_counts_once() -> None:
    rows = {r.deck: r for r in champion_counts.deck_rows(COUNTS, STEPS)}
    # `a` is in the mirror (once) and against `c`: 1000 + 3000 over 10 + 20 steps.
    assert (rows["a"].instructions, rows["a"].steps) == (4000, 30)
    assert (rows["b"].instructions, rows["b"].steps) == (5000, 10)
    assert (rows["c"].instructions, rows["c"].steps) == (8000, 30)
    assert "dandan" not in rows


def test_the_ratio_is_to_the_median_of_the_decks() -> None:
    rows = [DeckRow("a", 100, 1), DeckRow("b", 200, 1), DeckRow("c", 400, 1)]
    ratios = champion_counts.median_ratio(rows)
    assert ratios == {"a": 0.5, "b": 1.0, "c": 2.0}
    table = champion_counts.table(rows)
    assert table[1].startswith("c") and table[1].endswith("2.00x")


def test_benchmark_ids_join_the_two_decks_with_one_underscore() -> None:
    assert (
        champion_counts.benchmark_id("legacy-lands--dimir-hogaak")
        == "legacy_lands_dimir_hogaak"
    )


def every(commit: str) -> bool:
    return True


def test_a_deck_over_two_percent_above_its_floor_is_due_a_ticket() -> None:
    records = [
        count_trend.DeckRecord("c1", 100, {"a": 1000.0, "b": 500.0}),
        count_trend.DeckRecord("c2", 100, {"a": 990.0, "b": 505.0}),
        # Under another bar, so not the floor.
        count_trend.DeckRecord("c0", 90, {"a": 10.0}),
    ]
    due = count_trend.deck_creep(records, {"a": 1010.0, "b": 520.0}, 100, every)
    # `a` is 2.02% over 990; `b` is 4% over 500.
    assert set(due) == {"a", "b"}
    assert "+2.02%" in due["a"]
    assert count_trend.deck_creep(records, {"a": 1009.0, "b": 509.0}, 100, every) == {}
    assert count_trend.deck_creep([], {"a": 1.0}, 100, every) == {}


def test_a_descendant_verified_first_is_not_a_decks_floor() -> None:
    # `new` descends from the commit being verified but was verified before it, after a
    # change to the benchmarked work lowered `a`. The older commit is no creep against it.
    records = [count_trend.DeckRecord("new", 100, {"a": 38191.0})]
    older = count_trend.deck_creep(records, {"a": 43369.0}, 100, lambda c: c != "new")
    assert older == {}


class Store:
    def __init__(self) -> None:
        self.created: list[dict[str, str]] = []

    def list_issues(self, *filters: str, include_closed: bool = False) -> object:
        return []

    def add_comment(self, issue: str, comment: str) -> tuple[int, str]:
        return 0, ""

    def inspect_issues(
        self, *issues: str
    ) -> tuple[int, list[dict[str, object]]] | None:
        return None

    def close_issues(self, sequence: int, reasons: dict[str, str]) -> bool:
        return False

    def create_issue(
        self, *, title: str, body: str, priority: str, labels: str
    ) -> tuple[int, str]:
        self.created.append({"title": title, "labels": labels})
        return 0, "T1"


def test_a_creeping_deck_files_its_own_ticket_while_the_total_passes(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(count_trend.paths, "cache_root", lambda: tmp_path)
    monkeypatch.setattr(
        count_trend, "proper_ancestor", lambda head: lambda commit: commit < head
    )
    store = Store()
    first = count_trend.track_decks(
        "c1", {"a": 100.0, "b": 100.0}, 1, True, store, "v", "d"
    )
    assert first == [] and store.created == []
    lines = count_trend.track_decks(
        "c2", {"a": 110.0, "b": 101.0}, 1, True, store, "v", "d"
    )
    assert len(lines) == 1 and "count creep, a" in lines[0]
    assert [t["title"] for t in store.created] == [
        "Win back the creeping instruction count of the a deck"
    ]
    # A failing total files its own ticket instead.
    store.created.clear()
    count_trend.track_decks("c3", {"a": 120.0}, 1, False, store, "v", "d")
    assert store.created == []
