"""The client's families for Ignite: what each check reads, how each tool's output becomes one
result per check, and that the adapter imports none of the orchestration the switch deletes.
Running the programs is left to the families' own runs, which need the `client` build.
"""

from __future__ import annotations

import fnmatch
import hashlib
import importlib.util
import json
import re
import subprocess
import sys
import tomllib
from pathlib import Path
from typing import cast

import pytest

from vellum_tools import calibration, paths
from vellum_tools.client import frame_profiles, gate, pack, trend
from vellum_tools.ignite import RESULTS_ENV, Result
from vellum_tools.ignite import client as adapter
from vellum_tools.ignite import client_windows

MANIFEST: Path = paths.REPO / "ignite" / "checks" / "client.toml"

FORBIDDEN: list[str] = str(
    "tokens lanes step_runner selection rust_fit python_fit runlog runstore verdicts budget "
    "hang flaky bisect slow_ci sweep nightly warm caches incidents deadline clock check_value "
    "checks"
).split()


def manifest() -> dict[str, dict[str, dict[str, object]]]:
    return tomllib.loads(MANIFEST.read_text())


@pytest.mark.parametrize(
    ("failure", "diagnostic"),
    [
        (
            "failures:\n\n---- bugs::capture stdout ----\n"
            "thread 'bugs::capture' panicked at bugs.rs:12:5:\n"
            "assertion failed: report contains the captured replay time\n\n"
            "failures:\n    bugs::capture\n\n"
            "test result: FAILED. 0 passed; 1 failed\n\n",
            "assertion failed: report contains the captured replay time",
        ),
        ("", "process didn't exit successfully: all.exe (exit code: 1)"),
    ],
)
def test_windows_runner_keeps_a_failed_target_before_later_passes(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
    failure: str,
    diagnostic: str,
) -> None:
    passed: str = "running 50 tests\n" + "a successful test printed this line\n" * 150
    output: str = (
        "     Running tests/all/main.rs (all.exe)\n"
        "running 1 test\n\n"
        + failure
        + "error: test failed, to rerun pass `-p vellum_client --test all`\n"
    )
    if not failure:
        output += f"\nCaused by:\n  {diagnostic}\n"
    output += (
        "     Running tests/peak_allocation.rs (peak_allocation.exe)\n"
        + passed
        + "test result: ok. 50 passed; 0 failed\n"
        "error: 1 target failed:\n    `-p vellum_client --test all`\n"
    )
    wine = tmp_path / "wine"
    monkeypatch.setattr(client_windows.windows_cross, "missing", lambda: None)
    monkeypatch.setattr(
        client_windows.windows_cross, "wine_ready", lambda: (wine, None)
    )
    monkeypatch.setattr(client_windows.windows_cross, "environment", dict)
    monkeypatch.setattr(
        client_windows.windows_cross, "wine_environment", lambda _, env: env
    )
    monkeypatch.setattr(pack, "record", lambda _: tmp_path / "recordings")
    monkeypatch.setattr(
        subprocess, "check_output", lambda *args, **kwargs: "recordings\n"
    )

    def run(command: list[str], **_options: object) -> subprocess.CompletedProcess[str]:
        if "vellum_client" in command:
            return subprocess.CompletedProcess(command, 1, output)
        assert "vellum_desktop" in command
        return subprocess.CompletedProcess(command, 0, passed)

    monkeypatch.setattr(subprocess, "run", run)
    check = "client-windows-test:vellum_client"
    desktop_check = "client-windows-test:vellum_desktop"
    failed, succeeded = client_windows.run_tests(tmp_path, [check, desktop_check])
    assert succeeded == Result(desktop_check, "pass")
    assert failed.check == check
    assert failed.outcome == "fail"
    assert "Running tests/all/main.rs (all.exe)" in failed.message
    assert diagnostic in failed.message
    if failure:
        assert "bugs::capture" in failed.message
    log = capsys.readouterr().err
    assert output + passed in log
    assert "\n".join(log.splitlines()[-40:]).endswith(
        f"{check} failed:\n{failed.message}"
    )


def test_the_adapter_imports_no_orchestration() -> None:
    code = (
        "import sys, vellum_tools.ignite.client; "
        "print(' '.join(m for m in sys.modules if m.startswith('vellum_tools.')))"
    )
    loaded = subprocess.run(
        [sys.executable, "-c", code], capture_output=True, text=True, check=True
    ).stdout.split()
    assert not [m for m in loaded if m.removeprefix("vellum_tools.") in FORBIDDEN]


def _python_module(command: object) -> str | None:
    match = re.search(r"python -m ([A-Za-z0-9_.]+)", str(command))
    return match.group(1) if match else None


def test_each_jsonl_family_is_listed_and_run_by_its_own_name() -> None:
    client_module = "vellum_tools.ignite.client"
    for name, family in manifest()["family"].items():
        if family["adapter"] != "jsonl":
            continue
        list_cmd = str(family["list"])
        run_cmd = str(family["run"])
        module = _python_module(list_cmd)
        assert module is not None, name
        assert importlib.util.find_spec(module) is not None, (name, module)
        assert _python_module(run_cmd) == module, name
        assert list_cmd.endswith(" list"), name
        assert run_cmd.endswith(" run {checks}"), name
        if family["kind"] == "exploration":
            next_cmd = str(family["next"])
            assert _python_module(next_cmd) == module, name
            assert next_cmd.endswith(" next"), name
        if module != client_module:
            continue
        if family["kind"] == "exploration":
            assert str(family["next"]).endswith(f"client {name} next")
        # The corpus streams results through its own command dispatch.
        if name != "client-corpus":
            assert name in adapter.LISTS and name in adapter.RUNS, name
        assert list_cmd == (
            f"uv run --quiet --project tools python -m {client_module} {name} list"
        )
        assert run_cmd.endswith(f"client {name} run {{checks}}")


def test_the_programs_that_reread_their_grant_ask_for_one_that_grows() -> None:
    """The recorder, replay checks, autoplay games and Nextest's parallel replay tests follow
    growing grants."""
    loaded = manifest()
    assert loaded["product"]["client"].get("grows") is True
    growing = {n for n, f in loaded["family"].items() if f.get("grows")}
    assert growing == {
        "client-autoplay",
        "client-completion",
        "client-interface",
        adapter.FRAME_LIMITS_FAMILY,
        "client-test",
    }


def test_profile_changes_require_the_interface_and_native_tests_in_the_gate() -> None:
    families = manifest()["family"]
    interface = families["client-interface"]
    assert not interface.get("always")
    assert "always_when" not in interface
    native = families["client-test"]
    assert native["always"] is True
    assert native["always_when"] == ["data/client/profiles/*.json"]


def test_the_validations_use_the_shared_build_and_source_checks_run_anywhere() -> None:
    loaded = manifest()
    families = loaded["family"]
    assert families["client-source"]["platforms"] == "any"
    assert families["client-source"]["needs"] == ["python-env"]
    source_checks = {entry.check for entry in adapter.LISTS["client-source"]()}
    assert "client-source:data-names" in source_checks
    assert source_checks.isdisjoint({"client-source:b3d-data", "client-source:corpus"})
    assert families["client-validation"]["needs"] == ["python-env", "client"]
    assert {entry.check for entry in adapter.LISTS["client-validation"]()} == {
        "client-validation:tuning",
        "client-validation:corpus",
    }
    assert "{packages}" in str(loaded["product"]["client-tests"]["build"])
    assert families["client-test"]["needs"] == ["client", "client-tests"]
    assert families["client-test"]["list_needs"] == ["client-tests"]
    assert "{packages}" in str(families["client-test"]["list"])
    assert "{packages}" in str(families["client-test"]["run"])


def test_client_level_rules_have_their_own_listed_inputs() -> None:
    family = manifest()["family"]["client-source"]
    assert family["always"] is True
    inputs = family["inputs"]
    assert isinstance(inputs, list)
    assert {
        "client/**",
        "data/client/*.json",
        "data/client/levels.json",
    }.isdisjoint(inputs)
    listed = {entry.check: entry.inputs for entry in adapter.LISTS["client-source"]()}
    assert "client-source:levels" not in listed
    assert adapter.source_run(["client-source:levels"]) == []
    levels = "data/client/levels.json"
    manifests = "client/crates/*/Cargo.toml"
    assert listed["client-source:crate-dependencies"] == [
        levels,
        "Cargo.toml",
        manifests,
    ]
    assert listed["client-source:toolkit-vocabulary"] == [levels, "client/crates/**"]
    assert "client-source:crate-size" not in listed
    assert listed["client-source:profile-words"] == ["client/crates/**/*.rs"]


def test_locked_client_resolution_catches_transitive_path_changes(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    family = manifest()["family"]["client-source"]
    assert family["always"] is True and family["platforms"] == "any"
    assert family["needs"] == ["python-env"]
    inputs = {entry.check: entry.inputs for entry in adapter.LISTS["client-source"]()}
    assert inputs["client-source:lockfile"] == [
        "client/Cargo.lock",
        "Cargo.toml",
        "client/.cargo/config.toml",
        "client/crates/*/Cargo.toml",
        "engine/Cargo.toml",
        "engine/crates/*/Cargo.toml",
        "engine/cards/*/Cargo.toml",
        ".cargo/config.toml",
        "rust-toolchain.toml",
    ]

    def write(name: str, content: str) -> None:
        path = tmp_path / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content)

    def crate(name: str, dependencies: str = "") -> None:
        write(
            f"{name}/Cargo.toml",
            f'[package]\nname = "{Path(name).name}"\nversion = "0.1.0"\n'
            f'edition = "2021"\n{dependencies}',
        )
        write(f"{name}/src/lib.rs", "")

    write("engine/Cargo.toml", '[workspace]\nmembers = ["crates/*"]\nresolver = "2"\n')
    crate("engine/crates/base")
    crate("engine/crates/extra")
    crate("client", '[dependencies]\nbase = { path = "../engine/crates/base" }\n')
    monkeypatch.setattr(adapter.paths, "REPO", tmp_path)
    monkeypatch.setenv("CARGO_NET_OFFLINE", "true")
    subprocess.run(
        ["cargo", "generate-lockfile", "--offline"],
        cwd=tmp_path / "client",
        check=True,
        capture_output=True,
    )
    assert adapter.source_run(["client-source:lockfile"])[0].outcome == "pass"
    crate("engine/crates/base", '[dependencies]\nextra = { path = "../extra" }\n')
    stale = adapter.source_run(["client-source:lockfile"])[0]
    assert stale.outcome == "fail" and "client/Cargo.lock" in stale.message
    subprocess.run(
        ["cargo", "generate-lockfile", "--offline"],
        cwd=tmp_path / "client",
        check=True,
        capture_output=True,
    )
    assert adapter.source_run(["client-source:lockfile"])[0].outcome == "pass"
    assert not (tmp_path / "client/target").exists()


def test_frame_budgets_are_advisory_and_client_expectations_are_test_paths() -> None:
    families = manifest()["family"]
    for name in (adapter.FRAME_LIMITS_FAMILY, "client-gate"):
        assert families[name]["kind"] == "exploration", name
    config = tomllib.loads((paths.REPO / "ignite.toml").read_text())
    assert {
        "data/client/budgets.json",
        "data/client/gates.json",
        "data/client/conventions/**",
        "data/client/screens.json",
    } <= set(config["repository"]["test_paths"])


def test_recording_families_inherit_the_clients_runtime_crate_inputs() -> None:
    checks = manifest()
    product = cast(list[str], checks["product"]["client"]["inputs"])
    for name in adapter.RECORDING_FAMILIES:
        family = checks["family"][name]
        assert "client" in cast(list[str], family["needs"]), name
        inputs = cast(list[str], family["inputs"])
        # A raw crate tree overrides the library selector and hashes its integration tests.
        assert not any(
            pattern.startswith("crate:")
            or re.fullmatch(r"engine/crates(?:/[^/*]+)?(?:/\*\*)?", pattern)
            for pattern in [*product, *inputs]
        ), name
        assert {
            pattern for pattern in inputs if pattern.startswith("engine/cards/")
        } == {
            "engine/cards/*/Cargo.toml",
            "engine/cards/*/build.rs",
            "engine/cards/*/lib.rs",
        }


def test_recording_input_source_check_reports_missing_runtime_build_inputs(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    config = tmp_path / "ignite/checks/client.toml"
    config.parent.mkdir(parents=True)
    config.write_text(
        MANIFEST.read_text()
        .replace('  "crate-lib:vellum_record",\n', "", 1)
        .replace('needs = ["python-env", "client"]', 'needs = ["python-env"]')
    )
    monkeypatch.setattr(adapter.paths, "REPO", tmp_path)
    (result,) = adapter.source_run(["client-source:recording-inputs"])
    assert result.outcome == "fail"
    assert "product.client is missing crate-lib:vellum_record" in result.message
    for name in adapter.RECORDING_FAMILIES:
        assert f"{name} must need the client product" in result.message


def test_recording_input_source_check_accepts_current_declarations() -> None:
    assert adapter.recording_inputs(paths.REPO) == []
    checks = {entry.check for entry in adapter.LISTS["client-source"]()}
    assert "client-source:recording-inputs" in checks


def test_a_recording_reads_the_cards_either_seat_saw_and_no_other() -> None:
    names = {
        "Counterspell": "engine/cards/a/lea/counterspell.rs",
        "Island": "engine/cards/a/lea/island.rs",
        "Fable of the Mirror-Breaker": "engine/cards/b/neo/fable_of_the_mirror_breaker.rs",
        "Double Major": "engine/cards/c/stx/double_major.rs",
    }
    exported = {
        "counterspell/cast": [
            '{"objects":[{"name":"Counterspell"}]}',
            '{"hand":[{"name":"Island"},{"name":"Counterspell"}]}',
        ],
        "verbs-zones": ['{"text":"no card here"}'],
    }
    seen = {
        recording: set().union(*(pack.names_in(text, names) for text in texts))
        for recording, texts in exported.items()
    }
    found = adapter.recording_cards(seen, names, {})
    assert found == {
        "counterspell/cast": [
            "engine/cards/a/lea/counterspell.rs",
            "engine/cards/a/lea/island.rs",
        ],
        "verbs-zones": [],
    }
    assert not any("double_major" in c for cards in found.values() for c in cards)


def test_an_agents_fixture_reads_its_whole_deck_and_a_fuzz_deck_every_card() -> None:
    files = ["engine/cards/a/lea/counterspell.rs", "engine/cards/a/lea/island.rs"]
    defined: list[dict[str, object]] = [
        {
            "name": "opening-play",
            "decks": ["legacy-jeskai-control", "legacy-jeskai-control"],
        },
        {"name": "fuzzed", "decks": ["fuzz:3", "legacy-jeskai-control"]},
        {"name": "table-opening", "table": {"deck": "small.txt"}},
        {"name": "game-over", "board": "game-over"},
    ]
    decks = {
        "legacy-jeskai-control": "Deck\n4 Counterspell\n",
        "small.txt": "2 Island\n",
    }
    found = adapter.fixture_decks(defined, decks, files)
    assert found == {
        "opening-play": {"engine/cards/a/lea/counterspell.rs"},
        "fuzzed": set(files),
        "table-opening": {"engine/cards/a/lea/island.rs"},
    }
    cards = adapter.recording_cards({"opening-play": set()}, {}, found)
    assert cards == {"opening-play": ["engine/cards/a/lea/counterspell.rs"]}


def test_interface_results_follow_each_tests_outcome() -> None:
    output: dict[str, object] = {
        "results": [
            {"test": "client:a/you/1440x900", "outcome": "pass"},
            {"test": "client:b/you/1440x900", "outcome": "fail"},
        ],
        "faults": [{"test": "client:b/you/1440x900", "rule": "reachable"}],
        "deferred": 0,
        "over_limits": ["a/you/1440x900 drew 900 frames, over `most_frames` 800"],
    }
    wanted = ["a/you/1440x900", "b/you/1440x900", "c/you/1440x900"]
    results = adapter.interface_results(output, wanted)
    outcomes = {r.check: r.outcome for r in results}
    assert outcomes == {
        "client-interface:a/you/1440x900": "pass",
        "client-interface:b/you/1440x900": "fail",
    }
    assert "reachable" in results[1].message


INTERFACE_TESTS = (
    "spec/moment/you/1440x900",
    "spec/moment/you/1440x900/japanese",
    "spec/moment/opponent/375x647/doubled",
    "spec/moment/opponent/852x393@1.2345679",
)


@pytest.fixture
def interface_checkout(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> Path:
    data = tmp_path / "data/client"
    (data / "profiles").mkdir(parents=True)
    (data / "test-faults").mkdir(parents=True)
    monkeypatch.setattr(adapter.paths, "REPO", tmp_path)
    monkeypatch.setattr(adapter, "cards_by_recording", lambda: {})
    examples = [
        ("desktop", [1440.0, 900, 1.0], {}),
        ("phone", [375, 647, 1], {"shorter_side_below": 500, "touch": True}),
        (
            "landscape",
            [852, 393, 1.23456789],
            {"shorter_side_below": 500, "orientation": "landscape"},
        ),
    ]
    for name, window, conditions in examples:
        profile = {
            "name": name,
            "hud": {"padding": 12},
            "test_matrix": {"usual_window": 0, "windows": [window]},
            **conditions,
        }
        (data / "profiles" / f"{name}.json").write_text(json.dumps(profile))
    monkeypatch.setattr(adapter, "test_names", lambda: list(INTERFACE_TESTS))
    return data


def interface_digests() -> dict[str, str]:
    return {item.check: item.digest for item in adapter.interface_list()}


def test_interface_listing_keys_cards_by_recording(
    interface_checkout: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    unrelated = "spec/other/you/1440x900"
    monkeypatch.setattr(adapter, "test_names", lambda: [*INTERFACE_TESTS, unrelated])
    card = "engine/cards/cards_1993/lea/counterspell.rs"
    monkeypatch.setattr(adapter, "cards_by_recording", lambda: {"spec/moment": [card]})
    inputs = {item.check: item.inputs for item in adapter.interface_list()}
    assert all(inputs[f"client-interface:{name}"] == [card] for name in INTERFACE_TESTS)
    assert inputs[f"client-interface:{unrelated}"] == []


def test_interface_fault_digests_follow_only_each_scenes_allowance(
    interface_checkout: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    faults_dir: Path = interface_checkout / "test-faults"
    monkeypatch.setattr(
        adapter, "test_names", lambda: [f"{name}/you/1440x900" for name in "abc"]
    )

    def listing(entries: dict[str, object]) -> dict[str, str]:
        (faults_dir / "1440x900.json").write_text(json.dumps({"tests": entries}))
        return interface_digests()

    first = listing(
        {"client:a/you/1440x900": {"z": 2, "a": 1}, "client:b/you/1440x900": {"x": 1}}
    )
    reordered = listing(
        {"client:b/you/1440x900": {"x": 1}, "client:a/you/1440x900": {"a": 1, "z": 2}}
    )
    assert first == reordered
    profile = {
        "name": "desktop",
        "hud": {"padding": 12},
        "test_matrix": {"usual_window": 0},
    }
    conditions = [
        ["landscape", 500, "landscape", False, None],
        ["phone", 500, None, True, [[375, 647, 1]]],
        ["desktop", None, None, False, None],
    ]
    for name, allowance in [("a", {"a": 1, "z": 2}), ("c", None)]:
        expected = json.dumps(
            [allowance, "desktop", profile, conditions],
            sort_keys=True,
            separators=(",", ":"),
        )
        assert (
            first[f"client-interface:{name}/you/1440x900"]
            == hashlib.sha256(expected.encode("utf-8")).hexdigest()
        )
    removed = listing({"client:b/you/1440x900": {"x": 1}})
    assert {name for name in first if first[name] != removed[name]} == {
        "client-interface:a/you/1440x900"
    }
    changed = listing(
        {"client:b/you/1440x900": {"x": 2}, "client:c/you/1440x900": {"x": 1}}
    )
    assert {name for name in removed if removed[name] != changed[name]} == {
        "client-interface:b/you/1440x900",
        "client-interface:c/you/1440x900",
    }


def test_adding_a_desktop_window_keeps_existing_digests(
    interface_checkout: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    first = interface_digests()
    desktop = interface_checkout / "profiles/desktop.json"
    profile = json.loads(desktop.read_text())
    profile["test_matrix"]["windows"].append([1680, 900, 2.0])
    desktop.write_text(json.dumps(profile))
    added = "spec/moment/you/1680x900@2"
    monkeypatch.setattr(adapter, "test_names", lambda: [*INTERFACE_TESTS, added])
    after = interface_digests()
    assert (
        after.pop(f"client-interface:{added}")
        == first["client-interface:spec/moment/you/1440x900"]
    )
    assert after == first


def test_a_window_with_its_own_safe_area_keys_its_checks_by_it(
    interface_checkout: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    first = interface_digests()
    desktop = interface_checkout / "profiles/desktop.json"
    profile = json.loads(desktop.read_text())
    profile["test_matrix"]["windows"].append(
        {"window": [1728, 1117, 2], "safe_area": [32, 0, 0, 0]}
    )
    desktop.write_text(json.dumps(profile))
    added = "spec/moment/you/1728x1117@2"
    monkeypatch.setattr(adapter, "test_names", lambda: [*INTERFACE_TESTS, added])
    after = interface_digests()
    notched = after.pop(f"client-interface:{added}")
    assert notched != first["client-interface:spec/moment/you/1440x900"]
    assert after == first

    profile["test_matrix"]["windows"][-1]["safe_area"] = [38, 0, 0, 0]
    desktop.write_text(json.dumps(profile))
    moved = interface_digests()
    assert moved.pop(f"client-interface:{added}") != notched
    assert moved == first


def test_desktop_tuning_changes_only_desktop_digests(interface_checkout: Path) -> None:
    first = interface_digests()
    desktop = interface_checkout / "profiles/desktop.json"
    profile = json.loads(desktop.read_text())
    profile["hud"]["padding"] = 24
    desktop.write_text(json.dumps(profile))
    after = interface_digests()
    assert {name for name in first if first[name] != after[name]} == {
        f"client-interface:{name}" for name in INTERFACE_TESTS[:2]
    }


@pytest.mark.parametrize(
    "field,value",
    [("shorter_side_below", 550), ("orientation", "portrait"), ("touch", False)],
)
def test_profile_selection_changes_every_digest(
    interface_checkout: Path, field: str, value: object
) -> None:
    first = interface_digests()
    phone = interface_checkout / "profiles/phone.json"
    profile = json.loads(phone.read_text())
    profile[field] = value
    phone.write_text(json.dumps(profile))
    after = interface_digests()
    assert {name for name in first if first[name] != after[name]} == set(first)


def test_touch_windows_affect_profile_selection(interface_checkout: Path) -> None:
    first = interface_digests()
    phone = interface_checkout / "profiles/phone.json"
    profile = json.loads(phone.read_text())
    profile["test_matrix"]["windows"].append([600, 1000, 1])
    phone.write_text(json.dumps(profile))
    after = interface_digests()
    assert {name for name in first if first[name] != after[name]} == set(first)


def test_interface_digest_inputs_are_required_in_the_gate() -> None:
    family = manifest()["family"]["client-interface"]
    assert family["digest_changes_run_in_gate"] is True
    assert family["digest_inputs"] == [
        "data/client/test-faults/*.json",
        "data/client/profiles/*.json",
        "engine/cards/*/*/*.rs",
    ]


def test_interface_shared_inputs_exclude_faults_and_cover_other_client_json() -> None:
    families = manifest()["family"]
    faults = "data/client/test-faults/1024x640.json"
    for name in ("client-interface", adapter.FRAME_LIMITS_FAMILY):
        inputs = cast(list[str], families[name]["inputs"])
        assert not any(fnmatch.fnmatchcase(faults, pattern) for pattern in inputs), name

    inputs = cast(list[str], families["client-interface"]["inputs"])
    for file in (paths.REPO / "data/client").glob("*.json"):
        path = file.relative_to(paths.REPO).as_posix()
        assert any(fnmatch.fnmatchcase(path, pattern) for pattern in inputs), path


def test_frame_limits_have_a_separate_native_family_with_all_card_inputs(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    families = manifest()["family"]
    aggregate = families[adapter.FRAME_LIMITS_FAMILY]
    interface = families["client-interface"]
    assert aggregate["needs"] == interface["needs"]
    aggregate_inputs = set(cast(list[str], aggregate["inputs"]))
    interface_inputs = set(cast(list[str], interface["inputs"]))
    assert aggregate_inputs - interface_inputs == {"data/client/profiles/**"}
    assert interface_inputs - aggregate_inputs == {
        "tools/src/vellum_tools/ignite/client_profile_digests.py"
    }
    config = tomllib.loads((paths.REPO / "ignite.toml").read_text())
    # The family's frame limits are calibrated per GPU, so some machine whose OS the family
    # lists must enroll it, or no tip ever runs it.
    platforms = aggregate["platforms"]
    assert isinstance(platforms, list)
    assert any(
        machine["os"] in platforms
        and adapter.FRAME_LIMITS_FAMILY in machine.get("families", [])
        for machine in config["machine"].values()
    )
    monkeypatch.setattr(
        adapter,
        "test_names",
        lambda: ["a/you/1440x900", "a/you/393x759", "b/you/1440x900"],
    )
    monkeypatch.setattr(
        adapter,
        "cards_by_recording",
        lambda: {"a": ["card-a"], "b": ["card-a", "card-b"], "c": ["card-c"]},
    )
    assert [entry.check for entry in adapter.LISTS["client-interface"]()] == [
        "client-interface:a/you/1440x900",
        "client-interface:a/you/393x759",
        "client-interface:b/you/1440x900",
    ]
    assert adapter.LISTS[adapter.FRAME_LIMITS_FAMILY]() == [
        adapter.Listed(adapter.FRAME_LIMITS, ["card-a", "card-b"])
    ]


@pytest.mark.parametrize(
    ("family", "suite", "runner", "checks", "outcome"),
    [
        (
            adapter.FRAME_LIMITS_FAMILY,
            "corpus",
            "frame_limits_run",
            [adapter.FRAME_LIMITS],
            "pass",
        ),
        (
            "client-gate",
            "boards",
            "gate_run",
            ["client-gate:pay-default", "client-gate:stress-255"],
            "fail",
        ),
    ],
)
def test_budget_exploration_runs_only_its_verified_checkout(
    family: str,
    suite: str,
    runner: str,
    checks: list[str],
    outcome: str,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
    tmp_path: Path,
) -> None:
    output = tmp_path / "results.jsonl"
    monkeypatch.setenv(RESULTS_ENV, str(output))
    monkeypatch.setattr(trend, "current_commit", lambda: "a" * 40)
    assert adapter.main([family, "next"]) == 0
    (listing,) = capsys.readouterr().out.splitlines()
    check = json.loads(listing)["check"]
    assert check == f"{family}:{suite}/" + "a" * 40

    def run(wanted: list[str]) -> list[Result]:
        assert wanted == checks
        return [
            Result(name, outcome if index == len(wanted) - 1 else "pass", "over budget")
            for index, name in enumerate(wanted)
        ]

    monkeypatch.setattr(adapter, runner, run)
    monkeypatch.setattr(adapter, "gate_boards", lambda: ["pay-default", "stress-255"])
    assert adapter.main([family, "run", check]) == int(outcome == "fail")

    monkeypatch.setattr(trend, "current_commit", lambda: "b" * 40)
    assert adapter.main([family, "run", check]) == 0
    measured, skipped = [json.loads(line) for line in output.read_text().splitlines()]
    assert measured["check"] == skipped["check"] == check
    assert measured["outcome"] == outcome
    if outcome == "fail":
        assert measured["message"] == "client-gate:stress-255: over budget"
    assert skipped["outcome"] == "incomplete"
    assert "b" * 40 in skipped["message"]


@pytest.mark.parametrize(
    "native_report,expected",
    [
        ({"tests": 2, "over_limits": []}, "pass"),
        ({"tests": 2, "over_limits": ["median exceeded"]}, "fail"),
        ({"tests": 0, "over_limits": []}, ""),
        ({}, ""),
    ],
)
def test_frame_limits_publish_only_a_complete_native_verdict(
    native_report: dict[str, object],
    expected: str,
    monkeypatch: pytest.MonkeyPatch,
    tmp_path: Path,
) -> None:
    output = tmp_path / "results.jsonl"
    monkeypatch.setenv(RESULTS_ENV, str(output))

    def fake(command: list[str]) -> subprocess.CompletedProcess[str]:
        assert command[1:] == ["test", "--frame-limits", "--json"]
        return subprocess.CompletedProcess(
            command, int(expected != "pass"), json.dumps(native_report), ""
        )

    monkeypatch.setattr(adapter, "run_out", fake)
    status = adapter.main([adapter.FRAME_LIMITS_FAMILY, "run", adapter.FRAME_LIMITS])
    assert status == int(expected == "fail")
    verdicts = [json.loads(line) for line in output.read_text().splitlines()]
    if expected:
        assert len(verdicts) == 1
        assert verdicts[0]["check"] == adapter.FRAME_LIMITS
        assert verdicts[0]["outcome"] == expected
        if expected == "fail":
            assert verdicts[0]["message"] == "median exceeded"
    else:
        assert verdicts == []


def test_a_batch_runs_in_one_client_process_with_its_names_on_stdin(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    calls: list[tuple[list[str], str | None]] = []

    def fake(
        command: list[str], cwd: Path = adapter.WORKSPACE, input: str | None = None
    ) -> subprocess.CompletedProcess[str]:
        calls.append((command[1:], input))
        return subprocess.CompletedProcess(command, 0, json.dumps({"results": []}), "")

    monkeypatch.setattr(adapter, "run_out", fake)
    names = ["a/you/1440x900", "b/opponent/375x647/doubled"]
    assert adapter.interface_run([f"client-interface:{n}" for n in names]) == []
    assert calls == [(["test", "--tests-file", "-", "--json"], "\n".join(names))]


def test_a_batch_across_recordings_runs_only_its_recordings(
    monkeypatch: pytest.MonkeyPatch,
    tmp_path: Path,
) -> None:
    universe: list[str] = [
        f"{r}/{s}/1440x900" for r in "abc" for s in ("you", "opponent")
    ]
    played: list[str] = []

    def fake(
        command: list[str], cwd: Path = adapter.WORKSPACE, input: str | None = None
    ) -> subprocess.CompletedProcess[str]:
        assert command[1:4] == ["test", "--tests-file", "-"]
        names = [t for t in universe if t in (input or "").split("\n")]
        played.extend(names)
        rows = [{"test": f"client:{t}", "outcome": "pass"} for t in names]
        return subprocess.CompletedProcess(
            command, 0, json.dumps({"results": rows}), ""
        )

    monkeypatch.setattr(adapter, "run_out", fake)
    output = tmp_path / "results.jsonl"
    monkeypatch.setenv(RESULTS_ENV, str(output))
    checks = ["client-interface:a/you/1440x900", "client-interface:c/opponent/1440x900"]
    assert adapter.main(["client-interface", "run", *checks]) == 0
    assert sorted(played) == ["a/you/1440x900", "c/opponent/1440x900"]
    assert [json.loads(line) for line in output.read_text().splitlines()] == [
        {"check": check, "outcome": "pass"} for check in checks
    ]


def test_pseudo_locale_checks_share_the_batch_process(
    monkeypatch: pytest.MonkeyPatch,
    tmp_path: Path,
) -> None:
    assert adapter.recording_of("a/you/1440x900/doubled") == "a"
    assert adapter.recording_of("card/moment/opponent/375x647/doubled") == "card/moment"
    assert (
        adapter.recording_of("card/moment/opponent/375x647/japanese") == "card/moment"
    )
    assert adapter.recording_of("a/you/1440x900/@150") == "a"
    assert adapter.recording_of("card/moment/opponent/375x647/@150") == "card/moment"
    seen: list[tuple[list[str], str | None]] = []

    def fake(
        command: list[str], cwd: Path = adapter.WORKSPACE, input: str | None = None
    ) -> subprocess.CompletedProcess[str]:
        seen.append((command[1:], input))
        rows = [
            {"test": f"client:{t}", "outcome": "pass"}
            for t in (input or "").split("\n")
        ]
        return subprocess.CompletedProcess(
            command, 0, json.dumps({"results": rows}), ""
        )

    monkeypatch.setattr(adapter, "run_out", fake)
    output = tmp_path / "results.jsonl"
    monkeypatch.setenv(RESULTS_ENV, str(output))
    checks = [
        "client-interface:a/you/1440x900",
        "client-interface:a/you/1440x900/doubled",
        "client-interface:a/you/1440x900/japanese",
        "client-interface:a/you/1440x900/@150",
    ]
    assert adapter.main(["client-interface", "run", *checks]) == 0
    assert seen == [
        (
            ["test", "--tests-file", "-", "--json"],
            "a/you/1440x900\na/you/1440x900/doubled\na/you/1440x900/japanese\na/you/1440x900/@150",
        )
    ]
    assert [json.loads(line) for line in output.read_text().splitlines()] == [
        {"check": check, "outcome": "pass"} for check in checks
    ]


def frame(index: int, **counts: float) -> dict[str, object]:
    keys = [
        *gate.COUNTERS,
        *gate.LOAD,
        *gate.BLENDED_AREA,
        *gate.BLENDED_AREAS_BY_BAND,
        "frame_allocations",
    ]
    every = {c: 1.0 for c in keys}
    every["frame_allocations"] = 0
    return {"frame": index, "ms": index * 16, "phase": "rest", **every, **counts}


@pytest.fixture
def frame_profile(monkeypatch: pytest.MonkeyPatch) -> None:
    profile = calibration.Profile(
        "fixture", "a" * 40, "client-frame-native/v1", {}, {"base": "budgets.json"}
    )
    monkeypatch.setattr(frame_profiles, "native", lambda: profile)


@pytest.mark.usefixtures("frame_profile")
def test_gate_reports_budget_failures_and_missing_boards(
    monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    output: str = json.dumps(
        {
            "boards": [
                {
                    "name": name,
                    "frames": [frame(0, resolved=1), frame(1, elements=3, resolved=1)],
                    "handle_allocations": 0,
                    "first_frame_allocation": None,
                }
                for name in ("held", "over", "baseline-only")
            ],
            "enhanced": [
                {
                    "name": f"{name} enhanced",
                    "frames": [
                        frame(0, particles=1, resolved=1),
                        frame(1, particles=1, resolved=1),
                    ],
                }
                for name in ("held", "over")
            ],
        }
    )
    board = gate.parse(output)[0]
    held: dict[str, gate.Budget] = {
        m.key: gate.Budget(max=gate.number(m.key, m.value) + 1, why="test budget")
        for m in gate.measure(board)
        if m.key != "frame_allocations"
    }
    budgets: gate.Budgets = {
        "boards": {
            "held": held,
            "over": {**held, "worst_frame_elements": {"max": 2, "why": "test budget"}},
            "baseline-only": held,
        },
        "enhanced": {"particles": {"max": 2, "why": "test budget"}},
        "scaling": {},
        "trend": {"adjacent_percent": 5, "weekly_percent": 10},
    }

    def run(command: list[str]) -> subprocess.CompletedProcess[str]:
        return subprocess.CompletedProcess[str](command, 0, output, "")

    monkeypatch.setattr(adapter, "run_out", run)
    monkeypatch.setattr(gate, "read_budgets", lambda: budgets)
    results = adapter.gate_run(
        [f"client-gate:{name}" for name in ("held", "over", "absent", "baseline-only")]
    )
    assert [(r.check, r.outcome) for r in results] == [
        ("client-gate:held", "pass"),
        ("client-gate:over", "fail"),
        ("client-gate:absent", "incomplete"),
        ("client-gate:baseline-only", "incomplete"),
    ]
    assert "over its budget 2" in results[1].message
    assert "status 0 without a complete" in results[2].message
    assert "client-gate:over: over" in capsys.readouterr().err


@pytest.mark.parametrize(
    ("returncode", "stdout", "stderr", "evidence"),
    [
        (1, "", "", "without a complete"),
        (2, "runner progress", "runner error", "without a complete"),
        (0, "truncated report", "", "invalid board output"),
    ],
)
@pytest.mark.usefixtures("frame_profile")
def test_gate_runner_failures_report_incomplete_rows(
    returncode: int,
    stdout: str,
    stderr: str,
    evidence: str,
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    def run(command: list[str]) -> subprocess.CompletedProcess[str]:
        return subprocess.CompletedProcess(command, returncode, stdout, stderr)

    def budgets() -> gate.Budgets:
        return {
            "boards": {},
            "enhanced": {},
            "scaling": {},
            "trend": {"adjacent_percent": 5, "weekly_percent": 10},
        }

    monkeypatch.setattr(adapter, "run_out", run)
    monkeypatch.setattr(gate, "read_budgets", budgets)
    target = tmp_path / "results.jsonl"
    monkeypatch.setenv(RESULTS_ENV, str(target))
    checks = ["client-gate:pay-default", "client-gate:stress-verbs"]
    assert adapter.main(["client-gate", "run", *checks]) == 0
    rows = [json.loads(line) for line in target.read_text().splitlines()]
    assert [(row["check"], row["outcome"]) for row in rows] == [
        (check, "incomplete") for check in checks
    ]
    assert all(f"status {returncode}" in row["message"] for row in rows)
    assert all(evidence in row["message"] for row in rows)
    log = capsys.readouterr().err
    assert f"gate exited with status {returncode}" in log
    assert stdout in log and stderr in log


def test_native_gate_without_a_profile_cannot_pass(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setenv("IGNITE_MACHINE", "unknown-test-verifier")
    monkeypatch.setattr(adapter, "cards_by_recording", lambda: {})
    monkeypatch.setattr(adapter, "gate_boards", lambda: ["stress-255"])
    (listed,) = adapter.gate_list()
    assert listed.check == "client-gate:stress-255"
    assert not listed.digest
    (result,) = adapter.gate_run([listed.check])
    assert result.outcome == "incomplete"
    assert "unknown-test-verifier" in result.message


def test_b3d_clippy_preserves_diagnostics_after_an_unsuccessful_exit(
    monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    output: str = "\n".join(
        json.dumps(row)
        for row in [
            {
                "reason": "compiler-artifact",
                "package_id": "path+file:///w/crates/kit_scene#0.1.0",
            },
            {
                "reason": "compiler-message",
                "package_id": "path+file:///w/crates/app_client#0.1.0",
                "message": {
                    "level": "error",
                    "rendered": "error: mismatched types",
                    "spans": [
                        {
                            "file_name": "crates/app_client/src/lib.rs",
                            "line_start": 17,
                            "is_primary": True,
                        }
                    ],
                },
            },
        ]
    )

    def run(command: list[str], **options: object) -> subprocess.CompletedProcess[str]:
        assert options["cwd"] == adapter.WORKSPACE
        print("Finished `dev` profile", file=sys.stderr)
        return subprocess.CompletedProcess(command, 1, output)

    monkeypatch.setattr(subprocess, "run", run)
    results = adapter.clippy_run(
        ["client-clippy:kit_scene", "client-clippy:app_client"]
    )
    assert results == [
        Result(
            "client-clippy:kit_scene",
            "incomplete",
            "cargo clippy exited with status 1 before confirming the package result",
        ),
        Result(
            "client-clippy:app_client",
            "fail",
            "error: mismatched types",
            "client/crates/app_client/src/lib.rs:17",
        ),
    ]
    log = capsys.readouterr().err
    assert "Finished `dev` profile" in log
    assert "client-clippy:kit_scene: cargo clippy exited with status 1" in log
    assert "client-clippy:app_client: error: mismatched types" in log


def test_format_results_blame_the_package_that_holds_the_file() -> None:
    root = paths.REPO / "client" / "crates"
    output = f"Diff in {root}/app_client/src/lib.rs:12:\n-a\n+b\n"
    dirs = {
        "app_client": "client/crates/app_client",
        "vellum_inspect": "client/crates/vellum_inspect",
    }
    results = adapter.format_results(1, output, dirs, ["app_client", "vellum_inspect"])
    assert results == [
        Result(
            "client-format:app_client",
            "fail",
            "not formatted (run `just fmt`):\nclient/crates/app_client/src/lib.rs",
            "client/crates/app_client/src/lib.rs:12",
        ),
        Result("client-format:vellum_inspect", "pass"),
    ]


def test_native_audio_manifests_are_inputs_to_the_native_build_checks() -> None:
    """the client names its shared inputs by hand, including JSON read at compile time."""
    pattern = re.compile(r"data/audio/[A-Za-z0-9_./-]+\.json")
    read: set[str] = set()
    for source in (paths.REPO / "client" / "crates").rglob("*.rs"):
        if "target" in source.parts:
            continue
        for line in source.read_text().splitlines():
            if (
                source.name == "build.rs"
                or "include_str!" in line
                or "include_bytes!" in line
            ):
                read.update(pattern.findall(line))
    assert read == {"data/audio/manifest.json", "data/audio/loops.json"}
    declared = manifest()
    families = declared["family"]
    assert {
        "b3d-timeline",
        "b3d-timeline-drift",
        "b3d-web-match",
        "b3d-web-drift",
    }.isdisjoint(families)
    for name, entry in (declared["product"] | families).items():
        inputs = entry.get("inputs", [])
        assert isinstance(inputs, list)
        assert not any(str(path).startswith("ui/") for path in inputs), name
        if name in {"client-format", "client-source"}:
            continue
        if name == client_windows.TEST_FAMILY:
            suites = {
                check.check: check.inputs for check in client_windows.test_checks()
            }
            for crate in ("vellum_client", "vellum_host"):
                assert read.issubset(suites[f"{name}:{crate}"]), crate
            continue
        if name == "client-test":
            # Its tests' builds embed these files with `include_str!` and `build.rs`, and
            # Ignite observes those reads from Cargo's dep-info, so the family declares no
            # data files by hand (the comment on its `inputs` in client.toml).
            assert not any(str(path).startswith("data/") for path in inputs), name
            continue
        if any(str(path).startswith("client/") for path in inputs):
            assert read.issubset(inputs), name


def test_cygnus_counts_client_frames_natively_with_its_own_profile() -> None:
    family = cast(dict[str, list[str]], manifest()["family"]["client-frame-counts"])
    assert "linux" in family["platforms"] and "linux" in family["defer_platforms"]
    machines = cast(
        dict[str, dict[str, list[str]]],
        tomllib.loads((paths.REPO / "ignite.toml").read_text())["machine"],
    )
    assert "client-frame-counts" in machines["cygnus"]["families"]
    assert "client-frame-counts" in machines["cygnus"]["tip_families"]
    profiles = cast(
        dict[str, dict[str, dict[str, dict[str, str]]]],
        json.loads((paths.REPO / "data/client/frame-calibration.json").read_text())[
            "instructions"
        ],
    )
    own = profiles["m-7502c9a2"]
    assert own["runtime"]["backend"] == "native"
    assert "sharers" not in profiles["m-1d943bdd"]


def test_shared_build_enables_dev_only_workspace_features() -> None:
    """`[product.client]` builds all four binaries in one workspace invocation with the features
    that `[dev-dependencies]` activate in `[product.client-tests]`, so both products share
    identical library units in `client/target/debug`.
    """
    idx = adapter.SHARED_BUILD.index("--features")
    features = set(adapter.SHARED_BUILD[idx + 1].split(","))
    assert features == {"game_play/driver", "vellum_host/drive", "tools"}
    assert "vellum" in adapter.SHARED_BUILD
    assert not hasattr(adapter, "VELLUM_BUILD")


def test_client_product_uses_crate_lib_inputs_without_broad_globs() -> None:
    inputs = manifest()["product"]["client"]["inputs"]
    assert isinstance(inputs, list)
    for broad in (
        "client/**",
        "engine/crates/**",
        "engine/cards/**",
        "tools/src/vellum_tools/ignite/client_validation.py",
        "tools/src/vellum_tools/ignite/client_windows.py",
        "tools/src/vellum_tools/windows_cross.py",
    ):
        assert broad not in inputs, broad
    for required in (
        "crate-lib:vellum_client",
        "crate-lib:vellum_inspect",
        "crate-lib:vellum_record",
        "crate-lib:vellum_desktop",
        "crate-lib:vellum_pictures",
        "crate-lib:client_workspace_hack",
        "client/.cargo/config.toml",
    ):
        assert required in inputs, required


def test_client_clippy_uses_dedicated_product_and_unoptimized_profile(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    loaded = manifest()
    product = loaded["product"]["client-clippy"]
    assert product["compiles"] is True
    assert product["dir"] == "client"
    assert product["outputs"] == ["client/target/clippy"]
    assert str(product["build"]).endswith("client client-clippy build")

    family = loaded["family"]["client-clippy"]
    assert family["needs"] == ["python-env", "client-clippy"]
    assert family["list_needs"] == ["python-env"]
    family_inputs = family["inputs"]
    assert isinstance(family_inputs, list)
    assert "engine/crates/**" not in family_inputs
    assert "engine/cards/**" not in family_inputs

    assert "profile.dev.debug=0" in adapter.CLIPPY
    assert 'profile.dev.package."*".opt-level=0' in adapter.CLIPPY

    seen: list[tuple[list[str], object]] = []

    def fake_run(
        command: list[str], **options: object
    ) -> subprocess.CompletedProcess[str]:
        seen.append((command, options.get("cwd")))
        return subprocess.CompletedProcess(command, 0)

    monkeypatch.setattr(subprocess, "run", fake_run)
    assert adapter.main(["client-clippy", "build"]) == 0
    assert seen == [(adapter.CLIPPY, adapter.WORKSPACE)]


def test_client_test_keys_hash_runtime_only_data_in_its_readers_alone() -> None:
    """A corpus edit must not rerun packages that never read the corpus.

    `data/client/corpus.txt` names the default recordings pack and the recordings the inspector
    tests, and `data/client/conventions/**` is read at run time by one inspector test file.
    Neither is a compile-time read, so observed reads do not cover them: each package that reads
    one declares it in `package_inputs`, and the family's own `inputs` leave both out.
    """
    family = manifest()["family"]["client-test"]
    inputs = cast(list[str], family["inputs"])
    package_inputs = cast(dict[str, list[str]], family["package_inputs"])
    assert "data/client/corpus.txt" not in inputs
    assert "data/client/conventions/**" not in inputs
    readers = {
        package
        for package, extra in package_inputs.items()
        if "data/client/corpus.txt" in extra
    }
    assert readers == {
        "vellum_client",
        "vellum_inspect",
        "vellum_inspect_tests",
        "vellum_pictures",
    }
    for package, extra in package_inputs.items():
        assert ("data/client/conventions/**" in extra) == (
            package == "vellum_inspect_tests"
        )
