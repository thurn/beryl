"""The autoplay family keeps pinned runs stable and never reuses reserved seeds."""

from pathlib import Path

from vellum_tools.ignite import Listed, autoplay


def test_pinned_checks_are_stable() -> None:
    first = autoplay.pinned()
    assert first == autoplay.pinned()
    assert len({entry.check for entry in first}) == len(first)


def test_exploration_reserves_distinct_seeds(tmp_path: Path) -> None:
    state = tmp_path / "seeds.json"
    first = autoplay.next_checks(state)
    second = autoplay.next_checks(state)

    def seeds(checks: list[Listed]) -> set[str]:
        return {entry.check.split(":")[1].split("/")[0] for entry in checks}

    assert len(seeds(first)) == autoplay.BATCH
    assert seeds(first).isdisjoint(seeds(second))
    assert {
        (entry.check.split("/")[-2], entry.check.split("/")[-1]) for entry in first
    } == {(deck, str(seat)) for deck in autoplay.DECKS for seat in (0, 1)}
