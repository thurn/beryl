"""Ticket windows as segments for the hub's ticket pages."""

from __future__ import annotations

import sqlite3
from pathlib import Path

import pytest

from vellum_efficiency import claude, ingest, spend, store
from tests.legacy_sources import Beads
from tests.synthetic import CHECKOUT, PROJECT, Transcript, listing
from tests.synthetic import bead as bead_record

HOST = "jarvis"
OPUS = "claude-opus-5-5"
ENACT = "python3 ~/enact/scripts/enact.py"
FINISHED = "    Finished `test` profile [unoptimized + debuginfo] target(s) in 6.00s"


def at(seconds: int) -> str:
    return f"2026-11-15T10:{seconds // 60:02d}:{seconds % 60:02d}.000Z"


def ingested(root: Path) -> sqlite3.Connection:
    db = store.open_store(root / "store.sqlite")
    sources: list[ingest.Source] = [
        Beads(lambda: listing(bead_record("by-a"))),
        claude.Sessions(root / "sessions", CHECKOUT, HOST),
        claude.Transcripts(root / "projects", CHECKOUT, HOST),
    ]
    ingest.ingest(db, sources, HOST)
    return db


def one_ticket(root: Path) -> None:
    """A session starts ticket `by-a`, runs cargo test for 30 seconds (6 of them
    compiling), replies, waits 55 seconds for a person and replies again."""
    (
        Transcript(root / "projects" / PROJECT / "t1.jsonl")
        .bash(at(0), "m1", "s", f"{ENACT} start by-a", model=OPUS)
        .result(at(1), "s")
        .request(
            at(10),
            "m2",
            usage=(10, 90, 1000, 50),
            model=OPUS,
            tools=(("c", "Bash", {"command": "cd rust && cargo test"}),),
        )
        .result(at(40), "c", stderr=FINISHED)
        .request(at(45), "m3", usage=(10, 90, 2000, 400), model=OPUS)
        .prompt(at(100))
        .request(at(110), "m4", usage=(10, 90, 2000, 100), model=OPUS)
        .save()
    )


def test_a_window_becomes_time_and_dollar_segments_in_order(tmp_path: Path) -> None:
    one_ticket(tmp_path)
    db = ingested(tmp_path)
    [window] = spend.windows(db, HOST, None)
    # Sent without its letter: the hub stores it under `TA` or an epic's `EA`.
    assert window["ticket"] == "A"
    time = window["time"]
    assert isinstance(time, list)
    keys = [(s["c"], s["k"], s.get("p", "")) for s in time]
    compile_at = keys.index(("tool", "rust tests", "compile"))
    assert keys[compile_at + 1] == ("tool", "rust tests", "run")
    assert time[compile_at]["s"] == pytest.approx(6.0)
    assert time[compile_at]["x"] == "cd rust && cargo test"
    assert ("person", "", "") in keys
    assert {s["g"] for s in time} == {"ignite", "model", "checks", "person"}
    # Every second of the window is in exactly one segment.
    length = spend.timing.seconds(str(window["end"])) - spend.timing.seconds(
        str(window["start"])
    )
    assert sum(float(s["s"]) for s in time) == pytest.approx(length, abs=0.05)
    dollars = window["dollars"]
    assert isinstance(dollars, list)
    kinds = [s["k"] for s in dollars]
    assert kinds[kinds.index("rust tests") + 1] == spend.REPLY
    assert all(float(s["d"]) > 0 for s in dollars)
    assert sum(int(s["r"]) for s in dollars) == 4


def test_build_leases_split_tool_and_background_segments(tmp_path: Path) -> None:
    (
        Transcript(tmp_path / "projects" / PROJECT / "t1.jsonl")
        .bash(at(0), "m1", "s", f"{ENACT} start by-a", model=OPUS)
        .result(at(1), "s")
        .request(
            at(10),
            "m2",
            usage=(10, 90, 1000, 50),
            model=OPUS,
            tools=(("c", "Bash", {"command": "ignite test foo"}),),
        )
        .result(at(40), "c")
        .request(
            at(45),
            "m3",
            usage=(10, 90, 1000, 50),
            model=OPUS,
            tools=(
                (
                    "bg",
                    "Bash",
                    {"command": "ignite test bar", "run_in_background": True},
                ),
            ),
        )
        .result(at(46), "bg", stdout="started in the background")
        .request(at(50), "m4", usage=(10, 90, 1000, 50), model=OPUS)
        .prompt(
            at(110),
            "<task-notification><tool-use-id>bg</tool-use-id></task-notification>",
            {"kind": "task-notification", "producer": "session-task"},
        )
        .request(at(112), "m5", usage=(10, 90, 1000, 50), model=OPUS)
        .save()
    )
    db = ingested(tmp_path)
    db.executemany(
        "INSERT INTO leases (host, time, class, worktree, command, cores, wanted, "
        "waited_seconds, held_seconds, wait_start, wait_end, provider, transcript, call) "
        "VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        [
            (
                HOST,
                at(22),
                "fast",
                "tree",
                "build client",
                1,
                1,
                0.0,
                12.0,
                at(10),
                at(10),
                "claude",
                "t1",
                "c",
            ),
            (
                HOST,
                at(70),
                "fast",
                "tree",
                "build rust-tests",
                1,
                1,
                0.0,
                20.0,
                at(50),
                at(50),
                "claude",
                "t1",
                "bg",
            ),
        ],
    )
    [window] = spend.windows(db, HOST, None)
    time = window["time"]
    assert isinstance(time, list)
    keys = [(s["c"], s["k"], s.get("p", "")) for s in time]
    tool_at = keys.index(("tool", "ignite test", "compile"))
    assert keys[tool_at + 1] == ("tool", "ignite test", "run")
    assert time[tool_at]["s"] == pytest.approx(12.0)
    assert time[tool_at + 1]["s"] == pytest.approx(18.0)
    bg_at = keys.index(("background", "ignite test", "compile"))
    assert keys[bg_at + 1] == ("background", "ignite test", "run")
    assert time[bg_at]["s"] == pytest.approx(20.0)
    assert time[bg_at + 1]["s"] == pytest.approx(40.0)


def test_a_session_handed_its_ticket_is_credited_without_ignite_start(
    tmp_path: Path,
) -> None:
    """A justiciar session never runs `ignite start`; the hub's record of its first Ignite
    command names the ticket, and that opens the window."""
    (
        Transcript(tmp_path / "projects" / PROJECT / "t1.jsonl")
        .request(at(0), "m1", usage=(10, 90, 1000, 50), model=OPUS)
        .request(at(20), "m2", usage=(10, 90, 2000, 400), model=OPUS)
        .request(at(40), "m3", usage=(10, 90, 2000, 100), model=OPUS)
        .save()
    )
    db = store.open_store(tmp_path / "store.sqlite")
    db.execute(
        "INSERT INTO ignite_records (host, machine, id, ticket, session, verb, class, "
        "queued_seconds, wall_seconds, cpu_seconds, peak_mb, at) VALUES "
        "(?, 'm', 1, 'TA', 't1', 'check', 'land', 0, 5, 1, 1, ?)",
        (HOST, at(30)),
    )
    sources: list[ingest.Source] = [
        Beads(lambda: listing(bead_record("by-a"))),
        claude.Sessions(tmp_path / "sessions", CHECKOUT, HOST),
        claude.Transcripts(tmp_path / "projects", CHECKOUT, HOST),
    ]
    ingest.ingest(db, sources, HOST)
    [window] = spend.windows(db, HOST, None)
    assert window["ticket"] == "A"
    dollars = window["dollars"]
    assert isinstance(dollars, list)
    assert sum(float(s["d"]) for s in dollars) > 0
    assert sum(int(s["r"]) for s in dollars) == 3


def test_windows_that_ended_before_since_are_left_out(tmp_path: Path) -> None:
    one_ticket(tmp_path)
    db = ingested(tmp_path)
    assert spend.windows(db, HOST, "2026-11-16T00:00:00.000Z") == []


def test_coalescing_keeps_the_total_and_every_break(tmp_path: Path) -> None:
    segments: list[spend.Segment] = []
    for index in range(600):
        if index % 100 == 50:
            segments.append(spend.Segment("person", "", "", float(index), 1000.0))
        else:
            kind = "git" if index % 2 else "read and search"
            segments.append(
                spend.Segment("tool", kind, "", float(index), 1.0 + index % 3)
            )
    found = spend.coalesced(segments, limit=40)
    assert len(found) <= 40 + 6 + 6
    assert sum(s.weight for s in found) == pytest.approx(
        sum(s.weight for s in segments)
    )
    assert [s.at for s in found if s.category == "person"] == [
        50.0,
        150.0,
        250.0,
        350.0,
        450.0,
        550.0,
    ]
    mixed = [s for s in found if s.mix]
    assert mixed and all(set(s.mix) <= {"git", "read and search"} for s in mixed)


def test_a_merged_segment_names_no_command_of_another_kind(tmp_path: Path) -> None:
    """Thinking with a short `grep` in it, coalesced into one segment, keeps the grep out of
    its command and its tool calls."""
    head = spend.Segment("model", "", "", 0.0, 40.0)
    grep = spend.Segment("tool", "read and search", "", 40.0, 0.5)
    grep.calls.add("g")
    grep.by_call["g"] = 0.5
    head.absorb(grep, mixing=True)
    found = spend.encoded(
        head, {"g": "grep -n x"}, {"g": "read and search"}, False, frozenset()
    )
    assert "x" not in found and "n" not in found
    tool = spend.Segment("tool", "read and search", "", 0.0, 0.5)
    tool.absorb(grep)
    found = spend.encoded(
        tool, {"g": "grep -n x"}, {"g": "read and search"}, False, frozenset()
    )
    assert found["x"] == "grep -n x" and found["n"] == 1


def test_every_window_is_written_again_when_the_derivation_changes(
    tmp_path: Path,
) -> None:
    marker = tmp_path / "spend.derivation"
    since = "2026-11-19T00:00:00.000Z"
    assert spend.since_for(marker, since) is None
    marker.write_text(spend.derivation())
    assert spend.since_for(marker, since) == since
    marker.write_text("1:2:old")
    assert spend.since_for(marker, since) is None
