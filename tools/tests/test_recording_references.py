from __future__ import annotations

from collections.abc import Sequence
from pathlib import Path

import pytest

from vellum_tools.ignite import recording_references as refs

CORPUS = "alpha/cast\nalpha/gone\nbeta/cast\nopening-hand\n"


def tree(tmp_path: Path) -> Path:
    (tmp_path / "data/client").mkdir(parents=True)
    (tmp_path / "data/client/corpus.txt").write_text(CORPUS)
    for crate, name in (("one/set", "Alpha"), ("one/set", "Beta")):
        directory = tmp_path / "engine/cards" / crate
        directory.mkdir(parents=True, exist_ok=True)
        (directory / f"{name.lower()}.rs").write_text(f"//! {name} {{1}}\n")
    return tmp_path


def test_each_card_and_the_fixture_lines_get_a_check_with_their_files(
    tmp_path: Path,
) -> None:
    listed = {entry.check: entry.inputs for entry in refs.listing(tree(tmp_path))}
    assert listed == {
        "recording-references:alpha": ["engine/cards/one/set/alpha.rs"],
        "recording-references:beta": ["engine/cards/one/set/beta.rs"],
        "recording-references:fixture-lines": [],
    }


def test_a_line_naming_no_generated_recording_fails_only_its_check(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    root = tree(tmp_path)
    asked: list[Sequence[str]] = []

    def names(_: Path, lines: Sequence[str]) -> set[str]:
        asked.append(lines)
        return {"alpha/cast", "beta/cast", "opening-hand"}

    monkeypatch.setattr(refs, "generated_names", names)
    results = {r.check: r for r in refs.run(root, ["recording-references:alpha"])}
    assert asked == [["alpha/cast", "alpha/gone"]]
    failed = results["recording-references:alpha"]
    assert failed.outcome == "fail"
    assert failed.message == "data/client/corpus.txt:2: no recording named 'alpha/gone'"
    both = {
        r.check: r.outcome
        for r in refs.run(
            root, ["recording-references:beta", "recording-references:fixture-lines"]
        )
    }
    assert both == {
        "recording-references:beta": "pass",
        "recording-references:fixture-lines": "pass",
    }


def test_a_failed_name_generation_fails_every_named_check(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    def broken(_: Path, __: Sequence[str]) -> set[str]:
        raise ValueError("corpus-names: exit 1")

    monkeypatch.setattr(refs, "generated_names", broken)
    results = refs.run(tree(tmp_path), ["recording-references:beta"])
    assert [(r.outcome, r.message) for r in results] == [
        ("fail", "corpus-names: exit 1")
    ]
