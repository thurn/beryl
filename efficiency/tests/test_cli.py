"""The command: `ingest`, `sql` and `coverage` against a store in a temporary cache."""

from __future__ import annotations

import json
from pathlib import Path

import pytest

from vellum_efficiency import cli, fleet, ignite, ingest, paths, store
from tests.hub_server import FleetHub
from tests.legacy_sources import Beads
from tests.synthetic import bead, listing

# The tables "The store" in docs/efficiency-dashboard.md lists, and those that serve them:
# labels for the tickets table, ingests for the tool's own cost, and the four that ticket
# windows are derived from.
TABLES = {
    "requests",
    "tool_calls",
    "windows",
    "beads",
    "labels",
    "commits",
    "ref_moves",
    "checks",
    "lane_runs",
    "notifications",
    "verdicts",
    "cpu",
    "cpu_minutes",
    "leases",
    "lock_waits",
    "sources",
    "ingests",
    "sessions",
    "schema_floor",
    "codex_marks",
    "prompts",
    "settings",
    "window_time",
    "window_dollars",
    "transcripts",
    "enact_events",
    "ticket_aliases",
    "ticket_session_events",
    "ticket_ci_events",
    "tool_results",
    "ignite_machines",
    "ignite_records",
    "ignite_build_units",
    "ignite_tickets",
    "ignite_tips",
    "ignite_tip_rounds",
    "ignite_handoffs",
    "ignite_workers",
    "ignite_regressions",
    "plan_usage",
    "codex_plan_usage",
}


@pytest.fixture(autouse=True)
def beads(monkeypatch: pytest.MonkeyPatch) -> None:
    output = listing(bead("by-a", labels=["tier:opus"]), bead("by-a.1", parent="by-a"))
    sources: list[ingest.Source] = [Beads(lambda: output)]
    monkeypatch.setattr(cli, "sources", lambda: sources)


def run(capsys: pytest.CaptureFixture[str], *argv: str) -> str:
    assert cli.main(list(argv)) == 0
    return capsys.readouterr().out


def test_ingest_then_count_the_beads(capsys: pytest.CaptureFixture[str]) -> None:
    run(capsys, "ingest")
    assert run(capsys, "sql", "--no-ingest", "select count(*) from beads").split() == [
        "count(*)",
        "2",
    ]
    second = json.loads(run(capsys, "ingest", "--json"))
    assert second["bytes_read"] == 0 and second["sources"]["beads"]["rows"] == 0


def test_a_query_ingests_a_stale_store_first(
    capsys: pytest.CaptureFixture[str],
) -> None:
    found = json.loads(run(capsys, "sql", "--json", "select id from beads order by id"))
    assert found["rows"] == [["by-a"], ["by-a.1"]]
    # Fresh now: the next query reads the store as it is.
    assert not ingest.stale(paths.store(), cli.MAX_AGE)


def test_sql_cannot_write(capsys: pytest.CaptureFixture[str]) -> None:
    """A cloud session's `sql` argument comes from a model, through the `efficiency`
    delegate, so only one SELECT or WITH query runs."""
    run(capsys, "ingest")
    for refused in [
        "delete from beads",
        "  update beads set id = 'x'",
        "attach database 'x.sqlite' as other",
        "pragma query_only = off",
        "select 1; delete from beads",
        "selected",
    ]:
        assert cli.main(["sql", "--no-ingest", refused]) == 2, refused
        assert "sql takes one" in capsys.readouterr().err
    for written in [
        "with gone as (select id from beads) delete from beads",
        "select * from pragma_table_info('beads')",
    ]:
        assert cli.main(["sql", "--no-ingest", written]) == 1, written
        assert "not authorized" in capsys.readouterr().err
    assert "2" in run(capsys, "sql", "--no-ingest", "select count(*) from beads;")
    assert "x;y" in run(capsys, "sql", "--no-ingest", "SELECT 'x;y' ; ")
    assert "3" in run(
        capsys,
        "sql",
        "--no-ingest",
        "with recursive n(i) as (select 1 union all select i + 1 from n where i < 3) "
        "select max(i) from n",
    )


def test_a_cloud_session_with_no_hub_data_is_told_to_delegate(
    capsys: pytest.CaptureFixture[str], tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    cloud = tmp_path / "cloud"
    cloud.mkdir()
    (cloud / "session.json").write_text("{}")
    monkeypatch.setenv("IGNITE_CLOUD_DIR", str(cloud))
    assert cli.main(["sql", "--no-ingest", "select count(*) from beads"]) == 0
    err = capsys.readouterr().err
    assert len(err.splitlines()) == 1
    assert "ignite delegate efficiency" in err


def test_a_bad_since_is_a_usage_error(capsys: pytest.CaptureFixture[str]) -> None:
    assert cli.main(["summary", "--no-ingest", "--since", "2026-11-15T21:10"]) == 2
    assert "--since takes" in capsys.readouterr().err


def test_coverage_reports_rows_skips_and_its_own_cost(
    capsys: pytest.CaptureFixture[str],
) -> None:
    run(capsys, "ingest")
    run(capsys, "ingest")
    found = json.loads(run(capsys, "coverage", "--json", "--no-ingest"))
    assert set(found["tables"]) == TABLES
    assert found["tables"]["beads"] == 2 and found["tables"]["labels"] == 1
    assert found["skipped"] == {"beads": 0}
    assert found["ingest_cost"]["count"] == 2
    assert [i["bytes_read"] > 0 for i in found["ingests"]] == [False, True]
    text = run(capsys, "coverage", "--no-ingest")
    assert (
        "wall" in text
        and "cpu" in text
        and text.rstrip().splitlines()[-1].startswith("more: ")
    )


def test_an_empty_store_answers(capsys: pytest.CaptureFixture[str]) -> None:
    found = json.loads(run(capsys, "coverage", "--json", "--no-ingest"))
    assert found["tables"]["beads"] == 0 and found["ingest_cost"]["count"] == 0


def test_a_store_newer_code_migrated_compatibly_still_opens(tmp_path: Path) -> None:
    path = tmp_path / "store.sqlite"
    db = store.open_store(path)
    db.execute(f"PRAGMA user_version = {store.version() + 1}")
    db.close()
    reopened = store.open_store(path)
    assert reopened.execute("PRAGMA user_version").fetchone()[0] == store.version() + 1


def test_a_store_newer_code_migrated_incompatibly_is_refused(tmp_path: Path) -> None:
    path = tmp_path / "store.sqlite"
    db = store.open_store(path)
    newer = store.version() + 1
    db.execute(f"PRAGMA user_version = {newer}")
    db.execute(f"UPDATE schema_floor SET floor = {newer}")
    db.commit()
    db.close()
    with pytest.raises(RuntimeError, match=f"at least {newer} migrations"):
        store.open_store(path)


def test_the_listing_names_every_query(capsys: pytest.CaptureFixture[str]) -> None:
    listed = run(capsys)
    for name in cli.QUERIES:
        public_name = "ticket" if name == "bead" else name
        assert f"  {public_name} " in listed


def test_query_auto_ingests_the_mirrors_aliases(
    ignite_daemon: Path,
    cache: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    monkeypatch.setattr(cli, "sources", lambda: ignite.ticket_sources(cache))
    found = json.loads(
        run(
            capsys,
            "sql",
            "--json",
            "select bead from ticket_aliases where alias = 't.1'",
        )
    )
    assert found["rows"] == [["by-older.1"]]


def test_ingest_reads_the_hub_and_reports_when_it_is_unreachable(
    fleet_hub: FleetHub,
    cache: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    monkeypatch.setattr(
        cli,
        "sources",
        lambda: [
            *ignite.ticket_sources(cache),
            *fleet.sources(fleet_hub.checkout, cache, "cygnus"),
        ],
    )
    found = json.loads(run(capsys, "ingest", "--json"))
    assert found["sources"]["ignite-fleet-records"]["rows"] > 0
    assert all(not s["error"] for s in found["sources"].values())
    fleet_hub.stop()
    found = json.loads(run(capsys, "ingest", "--json"))
    assert "cannot reach the hub" in found["sources"]["ignite-fleet-state"]["error"]
    assert found["rows"] == 0
    # Queries answer from what the store already holds.
    ci = json.loads(run(capsys, "ci", "--since", "all", "--no-ingest", "--json"))
    assert ci["total"]["runs"] == 4
