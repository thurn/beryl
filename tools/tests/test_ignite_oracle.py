"""The oracle check families' adapter: check names, each check's own input, the seeds `next`
yields and how the oracles' reports become results. None of these tests needs the oracles.
"""

from __future__ import annotations

import json
import os
import subprocess
import sys
from pathlib import Path

import pytest

from vellum_tools.ignite import oracle as adapter


def repo_with_lists(root: Path, divergences: list[dict[str, str]]) -> Path:
    (root / "data").mkdir()
    (root / "data" / "oracle-divergences.json").write_text(json.dumps(divergences))
    (root / "data" / "oracle-exporter-gaps.json").write_text("[]")
    return root


ENTRIES: list[dict[str, object]] = [
    {"card": "Trinket Mage", "name": "finds an artifact"},
    {"card": "Trinket Mage", "name": "finds nothing"},
    {"card": "Dandân", "name": "attacks / blocks + more"},
]


def digests(root: Path, exports: dict[str, str]) -> dict[str, str]:
    return {
        str(line["check"]): str(line["digest"])
        for line in adapter.lines("oracle", ENTRIES, exports, root)
    }


def test_a_check_per_scenario_and_engine_whose_names_round_trip(tmp_path: Path) -> None:
    root = repo_with_lists(tmp_path, [])
    exports = {f"{e['card']} / {e['name']}": "x" for e in ENTRIES}
    names = list(digests(root, exports))
    assert len(names) == len(ENTRIES) * len(adapter.ENGINES)
    assert not any(c.isspace() for name in names for c in name)
    parsed = {adapter.parse_name(name) for name in names}
    assert parsed == {
        (str(e["card"]), str(e["name"]), engine)
        for e in ENTRIES
        for engine in adapter.ENGINES
    }


def test_a_digest_changes_with_its_own_export_and_list_entries_only(
    tmp_path: Path,
) -> None:
    root = repo_with_lists(tmp_path, [])
    exports = {f"{e['card']} / {e['name']}": "x" for e in ENTRIES}
    before = digests(root, exports)
    after = digests(root, {**exports, "Trinket Mage / finds nothing": "y"})
    changed = {name for name in before if before[name] != after[name]}
    assert {adapter.parse_name(n)[:2] for n in changed} == {
        ("Trinket Mage", "finds nothing")
    }
    assert len(changed) == 2

    (root / "data" / "oracle-divergences.json").write_text(
        json.dumps(
            [
                {
                    "oracle": "xmage",
                    "card": "Dandân",
                    "scenario": "attacks / blocks + more",
                    "cr": "CR 1",
                    "reason": "the oracle is wrong",
                }
            ]
        )
    )
    listed = digests(root, exports)
    assert {n for n in before if before[n] != listed[n]} == {
        "oracle:Dand%C3%A2n/attacks+%2F+blocks+%2B+more/xmage"
    }


def test_a_harness_edit_changes_only_its_own_engines_digests(tmp_path: Path) -> None:
    """An edit to the Forge harness once reran every XMage check too, since every harness
    file entered every digest."""
    root = repo_with_lists(tmp_path, [])
    for files in adapter.ENGINE_SIDES.values():
        for name in files:
            (root / name).parent.mkdir(parents=True, exist_ok=True)
            (root / name).write_text("class A {}")
    exports = {f"{e['card']} / {e['name']}": "x" for e in ENTRIES}
    before = digests(root, exports)
    (root / adapter.ENGINE_SIDES["forge"][0]).write_text("class B {}")
    after = digests(root, exports)
    changed = {adapter.parse_name(n)[2] for n in before if before[n] != after[n]}
    assert changed == {"forge"}
    assert len([n for n in before if before[n] != after[n]]) == len(ENTRIES)


def fake_oracles(monkeypatch: pytest.MonkeyPatch) -> list[tuple[int, int]]:
    """Stubs out the oracles and the dump: seed s gives "Generated s" unless s is a multiple of
    three, which the runner refuses. Returns the (count, seed) of each dump."""
    dumps: list[tuple[int, int]] = []

    def dump(
        repo: Path, count: int, seed: int | None = None
    ) -> list[dict[str, object]]:
        assert seed is not None
        dumps.append((count, seed))
        card: dict[str, object] = {"card": "Trinket Mage", "name": "finds nothing"}
        generated: list[dict[str, object]] = []
        for s in range(seed, seed + count):
            if s % 3:
                generated.append({"card": adapter.GENERATED, "name": f"Generated {s}"})
        return [card, *generated]

    monkeypatch.setattr(adapter.oracles, "require_built", lambda: None)
    monkeypatch.setattr(adapter, "dump", dump)
    monkeypatch.setattr(
        adapter,
        "exported",
        lambda entries: {f"{e['card']} / {e['name']}": "x" for e in entries},
    )
    return dumps


def test_next_never_yields_a_scenario_it_yielded_before(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    fake_oracles(monkeypatch)
    root = repo_with_lists(tmp_path, [])
    state = tmp_path / "state.json"
    seen: set[str] = set()
    for _ in range(3):
        found = [
            str(line["check"])
            for line in adapter.next_checks("oracle-generated", root, state, 7)
        ]
        assert found, "a batch yields some scenarios"
        assert all(name.startswith("oracle-generated:") for name in found)
        assert not seen & set(found)
        seen |= set(found)
    assert adapter.list_checks("oracle-generated", root) == []


def test_run_plays_the_seeds_its_checks_name(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    dumps = fake_oracles(monkeypatch)
    entries, wanted = adapter.selected(
        "oracle-generated",
        ["oracle-generated:41/xmage", "oracle-generated:44/forge"],
        tmp_path,
    )
    assert dumps == [(4, 41)]
    assert [e["name"] for e in entries] == ["Generated 41", "Generated 44"]
    assert wanted == {
        "Generated / Generated 41": {"xmage"},
        "Generated / Generated 44": {"forge"},
    }


def scenario(name: str, **fields: object) -> dict[str, object]:
    return {"card": "Trinket Mage", "name": name, **fields}


def test_reports_become_results_for_the_checks_named_only() -> None:
    result: dict[str, object] = {
        "scenarios": [
            scenario("passes", status="pass"),
            scenario("stale", status="pass", stale_allowlist=True),
            scenario(
                "known", status="allowlisted", cr="CR 701.23b", reason="XMage is wrong"
            ),
            scenario("cannot", status="unsupported", reason="XMage lacks Mind Bend"),
            scenario("breaks", status="fail", failures=["life 20, expected 18"]),
            scenario("not named", status="fail", failures=["x"]),
        ]
    }
    names = ["passes", "stale", "known", "cannot", "breaks", "missing"]
    wanted = {f"Trinket Mage / {n}": {"forge"} for n in names}
    lines = adapter.report("oracle", "forge", result, wanted)
    by_name = {adapter.parse_name(line["check"])[1]: line for line in lines}
    assert set(by_name) == {"passes", "stale", "known", "cannot", "breaks"}
    assert by_name["passes"] == {
        "check": "oracle:Trinket+Mage/passes/forge",
        "outcome": "pass",
    }
    assert by_name["stale"]["outcome"] == "pass"
    assert "oracle-divergences.json" in by_name["stale"]["message"]
    assert by_name["known"]["outcome"] == "pass"
    assert "XMage is wrong" in by_name["known"]["message"]
    assert by_name["cannot"] == {
        "check": "oracle:Trinket+Mage/cannot/forge",
        "outcome": "pass",
        "message": "unsupported: XMage lacks Mind Bend",
    }
    assert by_name["breaks"]["outcome"] == "fail"
    assert by_name["breaks"]["message"] == "life 20, expected 18"
    # The xmage checks were not named, so the forge report gives none of them.
    assert adapter.report("oracle", "xmage", result, wanted) == []


def test_a_stale_exporter_gap_is_reported_without_failing() -> None:
    line = adapter.verdict(scenario("x", status="pass"), stale_gap=True)
    assert line["outcome"] == "pass"
    assert "oracle-exporter-gaps.json" in line["message"]


def test_a_random_scenario_lists_the_card_files_it_draws(tmp_path: Path) -> None:
    root = repo_with_lists(tmp_path, [])
    generated: dict[str, object] = {
        "card": adapter.GENERATED,
        "name": "Generated 27",
        "setup": {
            "step": "PrecombatMain",
            "players": [
                {
                    "hand": ["Ugin's Labyrinth"],
                    "battlefield": [{"card": "Island", "tapped": False}],
                    "library": ["Island", "Island"],
                },
                {"hand": ["A card with no file"], "graveyard": []},
            ],
        },
    }
    files = {
        "Ugin's Labyrinth": "engine/cards/c/mh3/ugins_labyrinth.rs",
        "Island": "engine/cards/c/lea/island.rs",
        "Trinket Mage": "engine/cards/c/fd/trinket_mage.rs",
    }
    entries = [ENTRIES[0], generated]
    exports = {f"{e['card']} / {e['name']}": "x" for e in entries}
    found = {
        str(line["check"]): line.get("inputs")
        for line in adapter.lines("oracle", entries, exports, root, files)
    }
    for engine in adapter.ENGINES:
        assert found[f"oracle:Generated/Generated+27/{engine}"] == [
            "engine/cards/c/lea/island.rs",
            "engine/cards/c/mh3/ugins_labyrinth.rs",
        ]
        # A card's own scenario names no inputs of its own.
        assert found[f"oracle:Trinket+Mage/finds+an+artifact/{engine}"] is None


def test_dump_caches_by_binary_digest_and_prunes(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    repo = tmp_path / "repo"
    exe = repo / "engine" / "target" / "debug" / "vellum_scenario"
    exe.parent.mkdir(parents=True)
    exe.write_bytes(b"binary-v1")
    cache_dir = tmp_path / "cache"
    cache_dir.mkdir()
    monkeypatch.setattr(adapter, "binary", lambda _repo: exe)
    monkeypatch.setattr(adapter, "dump_cache_dir", lambda: cache_dir)
    monkeypatch.setattr(adapter, "DUMP_CACHE_LIMIT", 2)

    calls: list[list[str]] = []

    def fake_run(
        cmd: list[str], capture_output: bool = False, text: bool = False
    ) -> subprocess.CompletedProcess[str]:
        calls.append(cmd)
        out_path = Path(cmd[2])
        payload = [{"card": "Island", "name": f"call-{len(calls)}"}]
        out_path.write_text(json.dumps(payload))
        return subprocess.CompletedProcess[str](cmd, 0, "", "")

    monkeypatch.setattr(subprocess, "run", fake_run)

    first = adapter.dump(repo, 100)
    second = adapter.dump(repo, 100)
    assert first == second == [{"card": "Island", "name": "call-1"}]
    assert len(calls) == 1

    # Explicit seed bypasses the regression cache.
    seeded = adapter.dump(repo, 5, seed=42)
    assert seeded == [{"card": "Island", "name": "call-2"}]
    assert len(calls) == 2

    # Updating the binary invalidates the cache and prunes past DUMP_CACHE_LIMIT.
    exe.write_bytes(b"binary-v2")
    third = adapter.dump(repo, 100)
    assert third == [{"card": "Island", "name": "call-3"}]
    exe.write_bytes(b"binary-v3")
    fourth = adapter.dump(repo, 100)
    assert fourth == [{"card": "Island", "name": "call-4"}]
    assert len(calls) == 4
    assert len(list(cache_dir.glob("*.json"))) == 2


def test_compile_forge_harness_caches_until_source_changes(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    from vellum_tools import oracle_runner

    java_home = tmp_path / "jdk"
    jar = tmp_path / "forge.jar"
    jar.write_bytes(b"jar-bytes")
    harness = tmp_path / "VellumForgeHarness.java"
    harness.write_text("class VellumForgeHarness {}\n")
    out: Path = tmp_path / "classes"

    invocations: list[list[str]] = []

    def fake_run(cmd: list[str], **_kwargs: object) -> subprocess.CompletedProcess[str]:
        invocations.append(cmd)
        cls = out / "vellum" / "VellumForgeHarness.class"
        cls.parent.mkdir(parents=True, exist_ok=True)
        cls.write_bytes(b"bytecode")
        return subprocess.CompletedProcess[str](cmd, 0, "", "")

    monkeypatch.setattr(oracle_runner.subprocess, "run", fake_run)

    oracle_runner.compile_forge_harness(java_home, jar, harness, out)
    oracle_runner.compile_forge_harness(java_home, jar, harness, out)
    assert len(invocations) == 1

    harness.write_text("class VellumForgeHarness { int x; }\n")
    oracle_runner.compile_forge_harness(java_home, jar, harness, out)
    assert len(invocations) == 2


def test_run_xmage_tests_reuses_cached_classpath_and_parses_results(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    from vellum_tools import oracle_runner

    java_home = tmp_path / "jdk"
    xmage = tmp_path / "xmage"
    (xmage / "Mage.Tests").mkdir(parents=True)
    root: Path = tmp_path / "root"
    root.mkdir()
    src_dir = tmp_path / "src"
    src_dir.mkdir()
    (src_dir / "VellumScenarioTest.java").write_text("class VellumScenarioTest {}\n")
    (src_dir / "BoltVellumTest.java").write_text("class BoltVellumTest {}\n")
    log = tmp_path / "xmage.log"
    log.write_text("")

    # Seed a cached classpath so Maven is not invoked.
    junit: Path = tmp_path / "junit.jar"
    junit.write_bytes(b"")
    (root / "xmage-test.cp").write_text(f"{junit}\n")
    # The stamp names the pin and both directories, as `xmage_classpath` writes it.
    (root / "xmage-test.cp.stamp").write_text(f"pin-1 {xmage} {root}\n")

    calls: list[list[str]] = []

    def fake_run(cmd: list[str], **_kwargs: object) -> subprocess.CompletedProcess[str]:
        calls.append(cmd)
        argfile = Path(cmd[-1].removeprefix("@"))
        args = [line.strip().strip('"') for line in argfile.read_text().splitlines()]
        if cmd[0].endswith("javac"):
            out_dir = Path(args[args.index("-d") + 1])
            if out_dir == root / "xmage-base":
                pkg = out_dir / "org" / "mage" / "test" / "vellum"
                pkg.mkdir(parents=True, exist_ok=True)
                (pkg / "VellumScenarioTest.class").write_bytes(b"1")
                (pkg / "VellumXmageRunner.class").write_bytes(b"2")
        else:
            results_path = Path(args[args.index(oracle_runner.XMAGE_RUNNER_CLASS) + 1])
            results_path.write_text(
                json.dumps(
                    {
                        "BoltVellumTest.s01_pass": None,
                        "BoltVellumTest.s02_fail": "life 20, expected 17",
                    }
                )
            )
        return subprocess.CompletedProcess[str](cmd, 0, "", "")

    monkeypatch.setattr(oracle_runner.subprocess, "run", fake_run)

    outcomes = oracle_runner.run_xmage_tests(
        java_home,
        xmage,
        "pin-1",
        root,
        lambda *a: ["mvn", *a],
        src_dir,
        ["BoltVellumTest"],
        log,
    )
    assert outcomes == {
        ("BoltVellumTest", "s01_pass"): None,
        ("BoltVellumTest", "s02_fail"): "life 20, expected 17",
    }
    # 1 base javac + 1 test javac + 1 java run; no mvn call.
    assert len(calls) == 3

    # Second run reuses the compiled base classes (only 1 test javac + 1 java run).
    outcomes2 = oracle_runner.run_xmage_tests(
        java_home,
        xmage,
        "pin-1",
        root,
        lambda *a: ["mvn", *a],
        src_dir,
        ["BoltVellumTest"],
        log,
    )
    assert outcomes2 == outcomes
    assert len(calls) == 5


def test_xmage_classpath_naming_a_moved_cache_is_resolved_again(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    """A cached classpath whose paths no longer exist (the cache directory moved) is resolved
    again with Maven, even though the XMage pin is unchanged."""
    from vellum_tools import oracle_runner

    xmage = tmp_path / "xmage"
    (xmage / "Mage.Tests").mkdir(parents=True)
    root = tmp_path / "root"
    root.mkdir()
    log = tmp_path / "xmage.log"
    (root / "xmage-test.cp").write_text(f"{tmp_path / 'old-cache' / 'junit.jar'}\n")
    (root / "xmage-test.cp.stamp").write_text(f"pin-1 {xmage} {root}\n")
    junit: Path = tmp_path / "junit.jar"
    junit.write_bytes(b"")

    def fake_run(cmd: list[str], **_kwargs: object) -> subprocess.CompletedProcess[str]:
        output = next(a for a in cmd if a.startswith("-Dmdep.outputFile="))
        Path(output.removeprefix("-Dmdep.outputFile=")).write_text(str(junit))
        return subprocess.CompletedProcess[str](cmd, 0, "", "")

    monkeypatch.setattr(oracle_runner.subprocess, "run", fake_run)
    cp = oracle_runner.xmage_classpath(
        xmage, "pin-1", root, lambda *a: ["mvn", *a], tmp_path / "jdk", log
    )
    assert cp.split(os.pathsep)[-1] == str(junit)
    assert (root / "xmage-test.cp").read_text().strip() == cp


def test_oracle_manifest_digest_inputs_cover_engine_bins() -> None:
    import tomllib

    manifest = tomllib.loads(
        (
            Path(__file__).resolve().parents[2] / "ignite" / "checks" / "oracle.toml"
        ).read_text()
    )
    digest_inputs = set(manifest["family"]["oracle"]["digest_inputs"])
    assert "engine/**" in digest_inputs
    assert "data/card-store.tsv" in digest_inputs
    assert "tools/oracles/**" in digest_inputs


def test_xmage_classpath_cache_ignores_unbuilt_maven_target_directories(
    tmp_path: Path,
) -> None:
    """The cached classpath starts with `Mage.Tests/target` directories that only a Maven build
    makes. A run that never builds with Maven used to find them missing, discard the cache and
    run `mvn` again every time."""
    from vellum_tools import oracle_runner

    xmage = tmp_path / "xmage"
    root = tmp_path / "root"
    root.mkdir()
    jar = tmp_path / "dep.jar"
    jar.write_bytes(b"")
    unbuilt = [xmage / "Mage.Tests" / "target" / d for d in ("test-classes", "classes")]
    cp = os.pathsep.join([*map(str, unbuilt), str(jar)])
    (root / "xmage-test.cp").write_text(cp + "\n")
    (root / "xmage-test.cp.stamp").write_text(f"pin {xmage} {root}\n")

    def no_mvn(*_args: str) -> list[str]:
        raise AssertionError("the cached classpath should have been reused")

    found = oracle_runner.xmage_classpath(
        xmage, "pin", root, no_mvn, tmp_path, tmp_path / "log"
    )
    assert found == cp
