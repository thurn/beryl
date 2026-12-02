"""levels_merge.py: the merge driver that adds up both sides' count changes in
`data/client/levels.json`."""

from __future__ import annotations

import json
import shlex
import subprocess
import sys
from pathlib import Path
from typing import Any

import pytest

from beryl_tools.client import levels_merge


def levels(
    hud: int | None = 14_400,
    reason: str = "The HUD places the tray.",
    citations: dict[str, int] | None = None,
) -> dict[str, object]:
    allowances = {} if hud is None else {"game_hud": {"lines": hud, "reason": reason}}
    return {
        "crates": {"game_hud": {"level": "game", "order": 11}},
        "cap_lines": 12_000,
        "cap_allowances": allowances,
        "protocol_literals": {},
        "web_citations": {"game_hud": 64} if citations is None else citations,
    }


def text(value: dict[str, object]) -> str:
    return json.dumps(value, indent=2) + "\n"


def merged(
    base: dict[str, object], ours: dict[str, object], theirs: dict[str, object]
) -> dict[str, Any]:
    return json.loads(levels_merge.merge(text(base), text(ours), text(theirs)))


def test_both_sides_changing_a_line_count_add_their_changes() -> None:
    """Staging shrank the HUD by 10 lines while the branch grew it by 25."""
    result = merged(levels(14_400), levels(14_390), levels(14_425))
    assert result["cap_allowances"]["game_hud"]["lines"] == 14_415


def test_both_sides_changing_citation_counts_add_their_changes() -> None:
    result = merged(
        levels(citations={"game_hud": 66, "kit_ui": 21}),
        levels(citations={"game_hud": 65, "kit_ui": 21}),
        levels(citations={"game_hud": 64, "kit_ui": 20, "game_play": 2}),
    )
    assert result["web_citations"] == {"game_hud": 63, "kit_ui": 20, "game_play": 2}


def test_a_count_one_side_adds_is_added_to_the_other_sides_count() -> None:
    result = merged(
        levels(citations={}),
        levels(citations={"game_hud": 1}),
        levels(citations={"game_hud": 2}),
    )
    assert result["web_citations"] == {"game_hud": 3}


def test_reasons_both_sides_extended_keep_both_additions() -> None:
    base = "The HUD places the tray."
    result = merged(
        levels(14_400, base),
        levels(14_420, base + " Graveyard tabs share HudIn."),
        levels(14_430, base + " The reveal heading needs face placement."),
    )
    assert result["cap_allowances"]["game_hud"] == {
        "lines": 14_450,
        "reason": base
        + " Graveyard tabs share HudIn. The reveal heading needs face placement.",
    }


def test_a_reason_one_side_rewrote_keeps_the_sentences_the_other_added() -> None:
    """Staging rewrote the reason while the branch put a sentence before it."""
    result = merged(
        levels(14_400, "The HUD owns the wheel. Tabs share HudIn."),
        levels(14_390, "Wheel geometry lives in kit_ui. Tabs share HudIn."),
        levels(
            14_430,
            "A reveal needs face placement. The HUD owns the wheel. Tabs share HudIn.",
        ),
    )
    assert result["cap_allowances"]["game_hud"]["reason"] == (
        "Wheel geometry lives in kit_ui. Tabs share HudIn. A reveal needs face placement."
    )


def test_an_allowance_that_merges_to_the_cap_or_under_is_removed() -> None:
    result = merged(levels(12_100), levels(12_000), levels(12_050))
    assert result["cap_allowances"] == {}


def test_an_allowance_one_side_removed_and_the_other_changed_conflicts() -> None:
    with pytest.raises(levels_merge.Conflict):
        merged(levels(12_100), levels(None), levels(12_150))


def test_other_values_changed_differently_conflict() -> None:
    base, ours, theirs = levels(), levels(), levels()
    ours["cap_lines"], theirs["cap_lines"] = 11_000, 13_000
    with pytest.raises(levels_merge.Conflict, match="cap_lines"):
        merged(base, ours, theirs)


def test_the_output_is_written_as_levels_update_writes_it() -> None:
    assert levels_merge.merge(text(levels()), text(levels()), text(levels())) == text(
        levels()
    )


def test_a_side_that_is_not_json_conflicts_with_markers(tmp_path: Path) -> None:
    base, ours, theirs = (tmp_path / n for n in ("base", "ours", "theirs"))
    base.write_text(text(levels()))
    ours.write_text("{\n<<<<\n")
    theirs.write_text(text(levels(14_390)))
    assert levels_merge.main([str(base), str(ours), str(theirs)]) == 1
    assert "<<<<<<<" in ours.read_text()


def git(repo: Path, *args: str) -> str:
    return subprocess.run(
        ["git", *args], cwd=repo, capture_output=True, text=True, check=True
    ).stdout


def test_ignites_object_merge_uses_the_driver(tmp_path: Path) -> None:
    """`ignite land` replays a branch with `git merge-tree --write-tree`, which runs the
    driver too: a branch and `staging` that both changed the HUD's count merge cleanly.
    """
    repo = tmp_path
    git(repo, "init", "-q", "-b", "staging")
    git(repo, "config", "user.email", "test@example.com")
    git(repo, "config", "user.name", "Test")
    (repo / ".gitattributes").write_text("levels.json merge=client-levels\n")
    script = Path(levels_merge.__file__)
    git(
        repo,
        "config",
        "merge.client-levels.driver",
        shlex.join([Path(sys.executable).as_posix(), script.as_posix()])
        + " %O %A %B %P",
    )
    target = repo / "levels.json"
    target.write_text(text(levels(14_400)))
    git(repo, "add", ".")
    git(repo, "commit", "-q", "-m", "base")
    git(repo, "checkout", "-q", "-b", "ticket")
    target.write_text(text(levels(14_425)))
    git(repo, "commit", "-q", "-am", "ticket")
    git(repo, "checkout", "-q", "staging")
    target.write_text(text(levels(14_390)))
    git(repo, "commit", "-q", "-am", "staging")
    tree = git(repo, "merge-tree", "--write-tree", "staging", "ticket").split()[0]
    result = json.loads(git(repo, "cat-file", "-p", f"{tree}:levels.json"))
    assert result["cap_allowances"]["game_hud"]["lines"] == 14_415
