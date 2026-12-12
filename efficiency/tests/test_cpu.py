"""CPU accounting: the sampler's rows and the token pool's leases, read into the store and
reported per ticket and for the machine, over small synthetic sources."""

from __future__ import annotations

import json
import sqlite3
from datetime import datetime
from pathlib import Path

import pytest

from vellum_efficiency import (
    claude,
    cli,
    cpu,
    facts,
    fleet_cpu,
    ingest,
    machine,
    metrics,
    paths,
    store,
)
from tests.legacy_sources import Beads, Leases, Samples, leases_path, samples_path
from vellum_efficiency.scope import Scope
from tests.synthetic import CHECKOUT, PROJECT, Transcript, listing
from tests.synthetic import bead as bead_record

HOST = "jarvis"
ENACT = "python3 ~/enact/scripts/enact.py"
CORES = 4


def at(hour: int, minute: int, second: int = 0) -> str:
    return f"2026-11-15T{hour:02d}:{minute:02d}:{second:02d}.000Z"


def epoch(moment: str) -> float:
    return datetime.fromisoformat(moment.replace("Z", "+00:00")).timestamp()


BEADS: bytes = listing(
    bead_record(
        "by-c.1",
        status="closed",
        started_at="2026-11-15T10:00:00Z",
        closed_at="2026-11-15T10:30:00Z",
        metadata={
            "enact_worktree": "/work/vellum/.worktrees/by-c.1",
            "enact_spawn_host": HOST,
        },
    ),
)


def minute(moment: str, used: dict[str, float]) -> str:
    """A sampler row as `vl cpu sample` writes one."""
    return json.dumps(
        {
            "time": epoch(moment),
            "seconds": 60.0,
            "cores": CORES,
            "cpu": used,
            "unnamed": {},
            "peak_cores": 4.0,
            "top_cores": 3.0,
            "load": 5.0,
        }
    )


def lease(released: str, worktree: str, waited: float, held: float) -> str:
    """A lease line as the token pool writes one."""
    return json.dumps(
        {
            "time": released[:19] + "Z",
            "class": "agent",
            "worktree": worktree,
            "command": "test-rust",
            "cores": 6,
            "wanted": 12,
            "waited_s": waited,
            "held_s": held,
        }
    )


@pytest.fixture
def root(tmp_path: Path, cache: Path, monkeypatch: pytest.MonkeyPatch) -> Path:
    """One ticket in its own worktree: a session runs `just test-rust` for two minutes, of
    which its lease waited 30 seconds, and the sampler saw the worktree's CPU before the
    ticket started, inside its window, after its window but before its close, and after it
    closed."""
    (
        Transcript(tmp_path / "projects" / PROJECT / "t1.jsonl")
        .bash(at(10, 0, 1), "m1", "c1", f"{ENACT} start by-c.1")
        .result(at(10, 0, 2), "c1", '{"bead": "by-c.1"}')
        .bash(at(10, 5), "m2", "c2", "just test-rust")
        .result(at(10, 7), "c2")
        .bash(at(10, 20), "m3", "c3", f"{ENACT} close by-c.1 --reason done")
        .result(at(10, 20), "c3")
        .save()
    )
    samples = samples_path(cache)
    samples.parent.mkdir(parents=True)
    samples.write_text(
        "\n".join(
            [
                minute(at(9, 58), {"system/system/-": 100, "session/tool/by-c.1": 50}),
                minute(
                    at(10, 5),
                    {
                        "system/system/-": 100,
                        "session/compile/by-c.1": 120,
                        "session/tool/by-c.1": 3,
                    },
                ),
                # Exactly 90% of the cores: saturated.
                minute(at(10, 10), {"system/system/-": 216}),
                minute(at(10, 25), {"system/system/-": 100, "session/tool/by-c.1": 57}),
                minute(at(10, 40), {"system/system/-": 100, "session/tool/by-c.1": 44}),
            ]
        )
        + "\n"
    )
    leases = leases_path(cache)
    leases.parent.mkdir(parents=True)
    leases.write_text(
        "\n".join(
            [
                # Waited from 10:05:00 to 10:05:30, inside the test run.
                lease(at(10, 6, 50), "by-c.1", 30.0, 80.0),
                lease(at(10, 6, 50), "elsewhere", 10.0, 80.0),
                lease(at(10, 8), "by-c.1", 0.0, 5.0),
            ]
        )
        + "\n"
    )
    sources: list[ingest.Source] = [
        Beads(lambda: BEADS),
        claude.Sessions(tmp_path / "sessions", CHECKOUT, HOST),
        claude.Transcripts(tmp_path / "projects", CHECKOUT, HOST),
        Samples(samples, HOST),
        Leases(leases, HOST),
    ]
    monkeypatch.setattr(cli, "sources", lambda: sources)
    assert cli.main(["ingest"]) == 0
    assert cli.main(["ingest"]) == 0  # A second ingest changes nothing.
    return tmp_path


def query(capsys: pytest.CaptureFixture[str], *argv: str) -> dict[str, object]:
    capsys.readouterr()
    assert cli.main([*argv, "--since", "all", "--no-ingest", "--json"]) == 0
    found = json.loads(capsys.readouterr().out)
    assert isinstance(found, dict)
    return found


def db() -> sqlite3.Connection:
    return store.open_read_only(paths.store())


def test_core_minutes_are_the_worktree_s_cpu_while_the_bead_was_open(
    root: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    # 123 s inside the window, and 57 s after it but before the close.
    assert query(capsys, "bead", "by-c.1")["core_minutes"] == 3.0
    summary = query(capsys, "summary")
    figure = summary["core_minutes"]
    assert isinstance(figure, dict)
    trend = figure.pop("trend")
    figure.pop("marks")  # From the project's own changes file; test_page covers them.
    assert figure == {
        "median": 3.0,
        "p90": 3.0,
        "count": 1,
        "before": None,
        "lower_bound": False,
    }
    assert isinstance(trend, list) and [p["median"] for p in trend] == [3.0]


def test_queued_seconds_move_out_of_the_tool_s_kind(root: Path) -> None:
    with db() as found:
        joined = found.execute(
            "SELECT worktree, call FROM leases ORDER BY worktree, waited_seconds"
        ).fetchall()
        rows = found.execute(
            "SELECT w.start, w.end, t.category, t.kind, t.seconds FROM window_time AS t "
            "JOIN windows AS w USING (host, provider, transcript, start) "
            "WHERE w.bead = 'by-c.1'"
        ).fetchall()
    # The lease that waited joins the test run; one that waited not at all joins nothing,
    # and one in a worktree no session worked in is tried again later.
    assert joined == [("by-c.1", ""), ("by-c.1", "c2"), ("elsewhere", None)]
    split = {(c, k): s for _, _, c, k, s in rows}
    assert split[("queued", "rust tests")] == pytest.approx(30.0)
    assert split[("tool", "rust tests")] == pytest.approx(90.0)
    start, end = rows[0][0], rows[0][1]
    assert sum(split.values()) == pytest.approx(epoch(end) - epoch(start))


def test_the_machine_query(root: Path, capsys: pytest.CaptureFixture[str]) -> None:
    found = query(capsys, "machine")
    assert found["cores"] == CORES
    assert found["minutes"] == 5
    # The minute at 10:05 (3.7 cores) and the one at exactly 90% (3.6 cores); the others
    # used under 3 cores.
    assert found["saturation"] == 40.0 and found["over_cores"] == 0
    assert found["queued"] == [
        {
            "klass": "agent",
            "command": "test-rust",
            "leases": 3,
            "waited_hours": 0.01,
            "core_hours": 0.13,
        }
    ]
    assert found["narrow"] == [
        {
            "klass": "agent",
            "command": "test-rust",
            "leases": 3,
            "narrower": 3,
            "mean_cores": 6.0,
            "mean_wanted": 12.0,
        }
    ]
    # The ticket claims 180 s; its worktree's 94 s before it started and after it closed are
    # shared, beside the system's 616 s.
    assert found["bead_core_hours"] == 0.05
    shared = {p["name"]: p["value"] for p in found["shared"]}  # type: ignore[union-attr]
    assert shared == {"system/system": 0.17, "worktree by-c.1": 0.03}
    own = found["own"]
    assert isinstance(own, dict) and own["ingest_cpu_seconds"] >= 0
    capacity = found["capacity"]
    assert isinstance(capacity, dict)
    assert capacity["beads"] == 1 and capacity["machine_cores"] == CORES
    assert cli.main(["machine", "--since", "all", "--no-ingest"]) == 0
    text = capsys.readouterr().out
    assert "saturation 40.0% of 5 minutes" in text
    assert text.rstrip().splitlines()[-1].startswith("more: ")


def test_the_machine_metrics(root: Path, capsys: pytest.CaptureFixture[str]) -> None:
    saturation = query(capsys, "metrics", "machine.saturation")
    assert saturation["median"] == 40.0
    queued = query(capsys, "metrics", "machine.queued-core-hours-per-day")
    assert queued["count"] == 1 and queued["median"] == pytest.approx(0.13)
    assert query(capsys, "metrics", "bead.core-minutes")["median"] == 3.0


def test_a_minute_sampled_over_the_cores_counts_as_all_busy(tmp_path: Path) -> None:
    found = store.open_store(tmp_path / "store.sqlite")
    with found:
        found.executemany(
            "INSERT INTO cpu_minutes (host, time, seconds, cores, cpu_seconds) "
            "VALUES (?, ?, 60, ?, ?)",
            [(HOST, at(10, 0), CORES, 60.0), (HOST, at(10, 1), CORES, 6000.0)],
        )
    data = machine.report(found, facts.load(found), Scope()).data
    assert data["over_cores"] == 1
    assert data["peak_cores"] == CORES
    assert data["cores_in_use"] == 2.5
    assert data["saturation"] == 50.0


def _seed_record(
    conn: sqlite3.Connection,
    rec_id: int,
    *,
    host: str = "jarvis",
    machine: str = "m-mac",
    ticket: str | None = None,
    session: str | None = None,
    verb: str = "test",
    klass: str = "agent",
    family: str | None = "rust",
    queued_s: float = 0.0,
    wall_s: float = 10.0,
    cpu_s: float = 100.0,
    instructions: float | None = 1e12,
    at_time: str = "2026-12-01T10:00:00Z",
) -> None:
    conn.execute(
        """INSERT INTO ignite_records
        (host, machine, id, ticket, session, tree, verb, class, family,
         queued_seconds, wall_seconds, cpu_seconds, instructions, peak_mb,
         outcome, "commit", at)
        VALUES (?, ?, ?, ?, ?, 'tree-01', ?, ?, ?, ?, ?, ?, ?, 100, 'ok', 'abc', ?)""",
        (
            host,
            machine,
            rec_id,
            ticket,
            session,
            verb,
            klass,
            family,
            queued_s,
            wall_s,
            cpu_s,
            instructions,
            at_time,
        ),
    )


def _seed_ticket(
    conn: sqlite3.Connection,
    tid: str,
    *,
    landed_at: str = "2026-12-01T12:00:00Z",
    repair: int = 0,
    estimate_minutes: int | None = 60,
    labels: tuple[str, ...] = (),
) -> None:
    bead_id = f"by-{tid.lower()}"
    conn.execute(
        "INSERT INTO ignite_tickets (id, created_at, claimed_at, landed_at, repair, estimate_minutes) "
        "VALUES (?, '2026-12-01T08:00:00Z', '2026-12-01T09:00:00Z', ?, ?, ?)",
        (tid, landed_at, repair, estimate_minutes),
    )
    conn.execute(
        "INSERT INTO beads (id, title, issue_type, status, created_at, closed_at) "
        "VALUES (?, ?, 'task', 'closed', '2026-12-01T08:00:00Z', ?)",
        (bead_id, f"Ticket {tid}", landed_at),
    )
    conn.execute(
        "INSERT INTO ticket_aliases (alias, bead) VALUES (?, ?)", (tid, bead_id)
    )
    for label in labels:
        conn.execute("INSERT INTO labels (bead, label) VALUES (?, ?)", (bead_id, label))


def test_fleet_cpu_numerator_conversion_exclusion_and_decomposition(
    tmp_path: Path, cache: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """Covers all 5 record classes, CPU-seconds conversion at fleet IPS, repair/fault/vizier
    exclusion, `estimate_minutes` weighting (with 30m default), and Pitfall 1 (multiple rows
    from one `ignite check`, start time = `at - wall_seconds - queued_seconds`)."""
    conn = store.open_store(paths.store())
    with conn:
        # 2 delivered tickets: 120m (2.0h) and unestimated (default 30m = 0.5h) -> 2.5 work h.
        _seed_ticket(conn, "T1", estimate_minutes=120, labels=("tier:high",))
        _seed_ticket(conn, "T2", estimate_minutes=None, labels=("tier:light",))
        # Excluded: repair, justiciar fault, vizier -> 0 delivered work, CPU still counted.
        _seed_ticket(conn, "TREP", repair=1, estimate_minutes=60)
        _seed_ticket(conn, "TFLT", estimate_minutes=60, labels=("justiciar",))
        _seed_ticket(conn, "TVIZ", estimate_minutes=60, labels=("vizier",))

        # Mac machine reports instructions: 10e12 instr over 1000s -> 10 B instr/s fleet rate.
        # Pitfall 1: one `ignite check` writes a build row + 2 check rows whose start times
        # (at - wall - queued) meet within 15s, so the build couples to `gate`.
        _seed_record(
            conn,
            1,
            session="s1",
            klass="agent",
            verb="build",
            wall_s=30.0,
            queued_s=5.0,
            cpu_s=200.0,
            instructions=2e12,
            at_time="2026-12-01T10:01:00Z",
        )
        _seed_record(
            conn,
            2,
            session="s1",
            klass="agent",
            verb="check",
            family="rust",
            wall_s=20.0,
            queued_s=5.0,
            cpu_s=100.0,
            instructions=1e12,
            at_time="2026-12-01T10:01:30Z",  # started 10:01:05, 5s after build ended
        )
        _seed_record(
            conn,
            3,
            session="s1",
            klass="agent",
            verb="check",
            family="client-test",
            wall_s=25.0,
            queued_s=5.0,
            cpu_s=100.0,
            instructions=1e12,
            at_time="2026-12-01T10:01:35Z",
        )
        # Landing gate via `ignite land`: 2.0 T instr.
        _seed_record(
            conn,
            4,
            ticket="by-t1",
            session="s1",
            klass="land",
            verb="land",
            cpu_s=200.0,
            instructions=2e12,
            at_time="2026-12-01T10:05:00Z",
        )
        # Dev loop: standalone build + test (well separated from any check): 2.0 T instr.
        _seed_record(
            conn,
            5,
            session="s2",
            klass="agent",
            verb="build",
            cpu_s=100.0,
            instructions=1e12,
            at_time="2026-12-01T10:20:00Z",
        )
        _seed_record(
            conn,
            6,
            session="s2",
            klass="agent",
            verb="test",
            cpu_s=100.0,
            instructions=1e12,
            at_time="2026-12-01T10:21:00Z",
        )
        # Tip verification: 2.0 T instr.
        _seed_record(
            conn,
            7,
            klass="tip",
            verb="tip",
            cpu_s=200.0,
            instructions=2e12,
            at_time="2026-12-01T11:00:00Z",
        )
        # Windows machine (no instructions): 250 cpu_s across idle + batch -> 2.5 T at 10 B/s.
        _seed_record(
            conn,
            8,
            host="cygnus",
            machine="m-win",
            klass="idle",
            verb="audit",
            cpu_s=150.0,
            instructions=None,
            at_time="2026-12-01T11:10:00Z",
        )
        _seed_record(
            conn,
            9,
            host="cygnus",
            machine="m-win",
            klass="batch",
            verb="fuzz",
            cpu_s=100.0,
            instructions=0.0,
            at_time="2026-12-01T11:20:00Z",
        )
    conn.close()

    # Total = 10.0 T (mac) + 2.5 T (win converted) = 12.5 T across 2.5 work h -> 5.0 T / work h.
    found = query(capsys, "cpu")
    assert found["total_t_instructions"] == 12.5
    assert found["converted_percent"] == 20.0
    assert found["fleet_b_instructions_per_second"] == 10.0
    assert found["delivered_work_hours"] == 2.5
    assert found["delivered_landings"] == 2
    assert found["excluded_landings"] == 3
    assert found["estimated_landings"] == 1
    assert found["t_instructions_per_work_hour"] == 5.0
    assert found["t_instructions_per_landing"] == 6.2
    parts = {p["name"]: p for p in found["parts"]}  # type: ignore[union-attr]
    assert parts["tip"]["t_instructions"] == 2.0
    assert parts["gate"]["t_instructions"] == 6.0  # build(2) + 2 checks(2) + land(2)
    assert parts["dev"]["t_instructions"] == 2.0  # standalone build(1) + test(1)
    assert parts["rest"]["t_instructions"] == 2.5  # idle(1.5) + batch(1.0)

    # Series registration: ignite.cpu-per-work reports the same 5.0 T / work h point.
    series = query(capsys, "metrics", "ignite.cpu-per-work")
    assert series["count"] == 1
    assert series["median"] == 5.0

    # Text rendering succeeds and prints decomposition + weekly trend.
    assert cli.main(["cpu", "--since", "all", "--no-ingest"]) == 0
    text = capsys.readouterr().out
    assert "fleet efficiency  5.0 T instr / est work h" in text
    assert "decomposition" in text
    assert "weekly trend" in text


def test_fleet_cpu_pitfall3_agent_rows_attributed_via_session_windows(
    tmp_path: Path, cache: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """Pitfall 3: `agent` rows carry no ticket, so cohort filtering attributes them via
    `windows` built from each session's `ignite start` commands."""
    conn = store.open_store(paths.store())
    with conn:
        _seed_ticket(conn, "THIGH", estimate_minutes=60, labels=("tier:high",))
        _seed_ticket(conn, "TLIGHT", estimate_minutes=60, labels=("tier:light",))
        # One session works on THIGH from 10:00..10:30, then TLIGHT from 10:30..11:00.
        conn.executemany(
            """INSERT INTO windows
            (host, provider, session, transcript, start, end, kind, bead)
            VALUES ('jarvis', 'claude', 'sess-1', 't1.jsonl', ?, ?, 'bead', ?)""",
            [
                ("2026-12-01T10:00:00Z", "2026-12-01T10:30:00Z", "by-thigh"),
                ("2026-12-01T10:30:00Z", "2026-12-01T11:00:00Z", "by-tlight"),
            ],
        )
        # Agent record with ticket=None inside THIGH's window: 4.0 T instr.
        _seed_record(
            conn,
            1,
            ticket=None,
            session="sess-1",
            klass="agent",
            verb="test",
            wall_s=30.0,
            cpu_s=400.0,
            instructions=4e12,
            at_time="2026-12-01T10:15:00Z",
        )
        # Agent record with ticket=None inside TLIGHT's window: 1.0 T instr.
        _seed_record(
            conn,
            2,
            ticket=None,
            session="sess-1",
            klass="agent",
            verb="test",
            wall_s=30.0,
            cpu_s=100.0,
            instructions=1e12,
            at_time="2026-12-01T10:45:00Z",
        )
    conn.close()

    high = query(capsys, "cpu", "--tier", "high")
    assert high["total_t_instructions"] == 4.0
    assert high["delivered_work_hours"] == 1.0
    assert high["t_instructions_per_work_hour"] == 4.0

    light = query(capsys, "cpu", "--tier", "light")
    assert light["total_t_instructions"] == 1.0
    assert light["t_instructions_per_work_hour"] == 1.0


def test_fleet_cpu_pitfall4_tip_cpu_is_per_round_not_per_landing(
    tmp_path: Path, cache: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """Pitfall 4: tip verification CPU runs per tip round, so when week 2 lands 5x as much
    work on the same tip CPU, `tip` per work-hour drops by 5x."""
    conn = store.open_store(paths.store())
    with conn:
        # Week 1 (2026-11-24): 1 tip round (10 T) and 1 delivered ticket (1.0 work h).
        _seed_ticket(conn, "W1A", landed_at="2026-11-24T12:00:00Z", estimate_minutes=60)
        _seed_record(
            conn,
            1,
            klass="tip",
            verb="tip",
            cpu_s=1000.0,
            instructions=10e12,
            at_time="2026-11-24T13:00:00Z",
        )
        # Week 2 (2026-12-01): same 1 tip round (10 T), but 5 delivered tickets (5.0 work h).
        for idx in range(5):
            _seed_ticket(
                conn,
                f"W2{idx}",
                landed_at=f"2026-12-01T1{idx}:00:00Z",
                estimate_minutes=60,
            )
        _seed_record(
            conn,
            2,
            klass="tip",
            verb="tip",
            cpu_s=1000.0,
            instructions=10e12,
            at_time="2026-12-01T16:00:00Z",
        )
    conn.close()

    found = query(capsys, "cpu")
    weeks = found["weeks"]
    assert isinstance(weeks, list) and len(weeks) == 2
    assert weeks[0]["tip"] == 10.0
    assert weeks[1]["tip"] == 2.0
    assert fleet_cpu.daily_points is metrics.METRICS["ignite.cpu-per-work"].points


def test_fleet_cpu_converts_undercounted_mac_test_rows(
    tmp_path: Path, cache: Path
) -> None:
    """A Mac `rust` test row of 40 CPU seconds with 0.01 T is converted at the machine's rate,
    which is learned from `build` rows only; a build row's own instructions are kept."""
    conn = store.open_store(paths.store())
    with conn:
        # The Mac's rate: 1e12 instructions in 100 CPU seconds is 10 G per second.
        _seed_record(
            conn, 1, verb="build", family="engine", cpu_s=100.0, instructions=1e12
        )
        _seed_record(conn, 2, verb="test", cpu_s=40.0, instructions=1e10)
    rates, fleet = fleet_cpu.instruction_rates(conn)
    assert rates["m-mac"] == pytest.approx(1e10)
    assert fleet == pytest.approx(1e10)
    assert fleet_cpu.record_t_instructions("m-mac", 40.0, 1e10, rates, fleet) == (
        pytest.approx(0.4),
        True,
    )
    assert fleet_cpu.record_t_instructions("m-mac", 100.0, 1e12, rates, fleet) == (
        pytest.approx(1.0),
        False,
    )
