"""The shared script and native app check declarations, and the script adapter."""

from __future__ import annotations

import fnmatch
import functools
import json
import subprocess
import sys
import tomllib
from collections.abc import Callable
from pathlib import Path
from types import SimpleNamespace
from typing import Any

import pytest

from vellum_tools import android_sdk, paths
from vellum_tools.ignite import native_app
from vellum_tools.ignite import script as adapter

MANIFEST: Path = paths.REPO / "ignite" / "checks" / "script.toml"
FORBIDDEN: list[str] = [
    name
    for name in (
        "tokens lanes step_runner selection rust_fit python_fit runlog runstore verdicts budget "
        "hang flaky bisect slow_ci sweep nightly warm caches incidents deadline clock "
        "check_value checks"
    ).split()
]


def test_the_manifest_declares_the_families_and_their_products() -> None:
    families = tomllib.loads(MANIFEST.read_text())["family"]
    assert set(families) == {"script", *native_app.CHECKS}
    script = families["script"]
    assert script["needs"] == ["engine-bins", "python-env"]
    # Each fixture check declares `data/client/fixtures.json` in its own inputs, so the
    # family omits it and fixture edits do not invalidate card-moment checks.
    assert adapter.FIXTURES not in script["inputs"]
    for name, family in families.items():
        assert family["adapter"] == "jsonl"
        assert family["kind"] == "regression"
        module = "script" if name == "script" else "native_app"
        assert family["list"].endswith(f"vellum_tools.ignite.{module} list {name}")
        assert family["run"].endswith(
            f"vellum_tools.ignite.{module} run {name} {{checks}}"
        )
        assert family["inputs"]
    assert families["native-app"]["platforms"] == ["macos", "windows", "linux"]
    assert families["client-windows-smoke"]["platforms"] == ["linux"]
    assert families["client-windows-smoke"]["defer_platforms"] == ["linux"]
    assert families["client-windows-smoke"]["needs"] == [
        "python-env",
        "client-windows-build",
    ]
    assert families["native-ios"]["platforms"] == ["macos"]
    assert families["native-android"]["platforms"] == ["macos", "windows", "linux"]
    # A moment's check reads the engine only through its digest.
    assert not any(p.startswith("engine/") for p in script["inputs"])


def covered(path: str, patterns: list[str]) -> bool:
    """Whether a manifest path pattern in `patterns` names `path` or a folder holding it."""
    return any(fnmatch.fnmatch(path, p) or path.startswith(p + "/") for p in patterns)


@functools.cache
def built_from() -> frozenset[str]:
    """The directories, from the repository's root, of the engine packages `engine-bins` builds:
    each `crate-lib:` input of the product and the packages it depends on, development
    dependencies left out, as Ignite resolves `crate-lib:` (docs/ignite.md, "Declaring a
    family")."""
    out = subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--no-deps", "--offline"],
        cwd=paths.REPO / "engine",
        capture_output=True,
        text=True,
        check=True,
    ).stdout
    packages = json.loads(out)["packages"]
    root = paths.REPO.resolve()
    folder = {
        p["name"]: Path(p["manifest_path"])
        .parent.resolve()
        .relative_to(root)
        .as_posix()
        for p in packages
    }
    by_folder = {Path(p["manifest_path"]).parent.resolve(): p["name"] for p in packages}
    deps = {
        p["name"]: [
            by_folder[Path(d["path"]).resolve()]
            for d in p["dependencies"]
            if d.get("path") and d["kind"] != "dev"
        ]
        for p in packages
    }
    rust = tomllib.loads((MANIFEST.parent / "rust.toml").read_text())
    todo = [
        p.removeprefix("crate-lib:")
        for p in rust["product"]["engine-bins"]["inputs"]
        if p.startswith("crate-lib:")
    ]
    seen: set[str] = set()
    while todo:
        name = todo.pop()
        if name not in seen:
            seen.add(name)
            todo.extend(deps[name])
    return frozenset(folder[name] for name in seen)


def reaches(path: str) -> str | None:
    """How an edit to `path` reaches the `script` family's moment checks: `"inputs"` when it is
    in the family's own inputs or its Python environment, which every check hashes whole;
    `"digest"` when only through `digest_inputs`, so the family is listed again and only the
    moments whose play changed run; or `None` when the gate leaves the family out of scope.
    `engine-bins`' own inputs are the same crates and data files as `digest_inputs`, which the
    first test checks."""
    script = tomllib.loads(MANIFEST.read_text())["family"]["script"]
    python = tomllib.loads((MANIFEST.parent / "python.toml").read_text())
    if covered(path, script["inputs"] + python["product"]["python-env"]["inputs"]):
        return "inputs"
    digested = [p for p in script["digest_inputs"] if not p.startswith("crate")]
    library = not any(
        path.startswith(f"{folder}/{part}/")
        for folder in built_from()
        for part in ("tests", "benches", "examples")
    )
    if covered(path, digested) or (library and covered(path, sorted(built_from()))):
        return "digest"
    # A crate pattern also reads its workspace's manifest and lock file.
    if path in ("engine/Cargo.toml", "engine/Cargo.lock"):
        return "digest"
    return None


def test_digest_inputs_name_what_engine_bins_is_built_from() -> None:
    """A moment's check hashes its products' inputs less what `digest_inputs` names, so every
    input of `engine-bins` must be named there too, or an edit to it would give every moment's
    check a new key. Naming the product's crates, not `engine/**`, keeps an edit to a package
    the build never reads out of the family's scope."""
    script = tomllib.loads(MANIFEST.read_text())["family"]["script"]
    rust = tomllib.loads((MANIFEST.parent / "rust.toml").read_text())
    digested = script["digest_inputs"]
    for pattern in rust["product"]["engine-bins"]["inputs"]:
        assert pattern in digested or reaches(pattern) == "digest", pattern
    assert "engine/**" not in digested


def test_a_client_ignite_or_docs_change_reaches_no_script_check() -> None:
    for path in [
        "client/crates/vellum_client/src/lib.rs",
        "ignite/crates/ignite_core/src/lib.rs",
        "ignite/checks/rust.toml",
        "docs/ignite.md",
        "tools/src/vellum_tools/client/app.py",
        "data/client/input.json",
        "engine/AGENTS.md",
        "engine/crates/vellum_bench/src/lib.rs",
        "engine/crates/vellum_rules/tests/rules.rs",
    ]:
        assert reaches(path) is None, path


def test_a_card_file_edit_reaches_moment_checks_only_through_their_digests() -> None:
    """A card file is in its set's crate, which `vellum_cards` depends on. Editing it lists the
    family again, and a moment whose play it did not change keeps its digest and so its result
    (`test_an_engine_edit_that_changes_no_play_keeps_every_checks_line`): only the edited card's
    moments run, and any other card's moment whose play the edit changed."""
    for path in [
        "engine/cards/cards_2018/dom/damping_sphere.rs",
        "engine/cards/cards_2018/build.rs",
    ]:
        assert reaches(path) == "digest", path


def test_an_engine_crate_or_data_edit_relists_every_moment() -> None:
    for path in [
        "engine/crates/vellum_rules/src/lib.rs",
        "engine/crates/vellum_kernel/src/lib.rs",
        "engine/crates/vellum_card/src/lib.rs",
        "engine/crates/vellum_session/src/lib.rs",
        "engine/crates/vellum_scenario/src/lib.rs",
        "engine/crates/vellum_cli/src/lib.rs",
        "engine/Cargo.toml",
        "data/card-store.tsv",
        "data/words/en/cards.ftl",
        "docs/sample-decks/legacy-jeskai-control.txt",
    ]:
        assert reaches(path) == "digest", path
    assert reaches("tools/src/vellum_tools/ignite/script.py") == "inputs"


def test_the_adapter_imports_no_orchestration_module() -> None:
    source = (Path(adapter.__file__)).read_text()
    for name in FORBIDDEN:
        assert f"from . import {name}" not in source
        assert f"vellum_tools.{name}" not in source.replace("vellum_tools.ignite", "")


def test_slugs_follow_the_checker() -> None:
    assert adapter.slug("Currency Converter") == "currency-converter"
    assert adapter.slug("Jace, Vryn's Prodigy") == "jace-vryns-prodigy"
    assert adapter.slug("Dandân") == "dandn"


def card(name: str, cost: str = "") -> str:
    return (
        "// Generated from the card store by `just card header`.\n"
        f"//! {name}{' ' + cost if cost else ''}\n//! Creature\n"
        "// End of the generated card header.\n"
    )


CHECKER = """\
import os
import sys
from pathlib import Path

if sys.argv[1] == 'specs-check':
    assert sys.argv[2] == '--digests'
    for card in sys.argv[3:] or ['alpha', 'beta']:
        print(f'ok    {card} / start  (Start)')
        # What a moment's play produced; a test changes it through the environment.
        played = os.environ.get('PLAYED_' + card.upper().replace('-', '_'), '0')
        for seat in ('yours', 'theirs'):
            print(f'digest {card} / start / {seat} {played}{len(seat):015x}')
    for card in sys.argv[3:] or ['alpha', 'beta']:
        # A candidate whose play panicked, which a test asks for through the environment.
        if os.environ.get('PANIC_' + card.upper()):
            print(f'digest {card} / probe / yours 00000000000000ff')
            print(f'panic {card} / probe / yours thread panicked:   bad view')
    print('2 moments, 0 candidates skipped')
elif sys.argv[1] == 'script-check':
    with Path(os.environ['VELLUM_CHECK_RESULTS']).open('a') as out:
        print('{"check":"script:alpha/start/yours","outcome":"pass","seconds":0.1}', file=out)
        print('{"check":"script:beta/start/yours","outcome":"fail","seconds":0.2}', file=out)
    print('FAILED: script:beta/start/yours')
    print('    thread panicked: boom')
    sys.exit(1)
"""


def repository(root: Path) -> None:
    cards = root / "engine" / "cards" / "cards_1" / "set"
    cards.mkdir(parents=True)
    (cards / "alpha.rs").write_text(card("Alpha", "{U}"))
    (cards / "beta.rs").write_text(card("Beta"))
    (root / "data" / "client").mkdir(parents=True)
    (root / "data/client/fixtures.json").write_text(
        json.dumps(
            {
                "fixtures": [
                    {"name": "table-opening", "table": {}},
                    {"name": "second", "until": "first target decision for seat 1"},
                ]
            }
        )
    )
    binary = adapter.binary(root)
    binary.parent.mkdir(parents=True)
    binary.write_text(CHECKER)


@pytest.fixture
def repo(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> Path:
    monkeypatch.delenv("CARGO_TARGET_DIR", raising=False)
    repository(tmp_path)
    binary: str = str(adapter.binary(tmp_path))
    run: Callable[..., subprocess.CompletedProcess[Any]] = subprocess.run

    def launch(command: list[str], **kwargs: Any) -> subprocess.CompletedProcess[Any]:
        if command[0] == binary:
            command = [sys.executable, *command]
        return run(command, **kwargs)

    monkeypatch.setattr(subprocess, "run", launch)
    return tmp_path


def test_a_card_asked_for_lists_its_checks_with_their_digests(repo: Path) -> None:
    listed = adapter.script_checks(repo, ["Alpha"])
    assert listed == [
        {"check": "script:alpha/start/yours", "digest": "0000000000000005"},
        {"check": "script:alpha/start/theirs", "digest": "0000000000000006"},
    ]


def test_an_engine_edit_that_changes_no_play_keeps_every_checks_line(
    repo: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A check's key is its family's inputs, its own inputs and its digest. An edit to the
    engine and a card that leaves every moment's play as it was lists the same lines, so no
    moment's check reruns; one that changes a moment's play changes only that moment's
    digests."""
    before = adapter.script_checks(repo, [])
    rules = repo / "engine/crates/vellum_rules/src/lib.rs"
    rules.parent.mkdir(parents=True)
    rules.write_text("pub fn resolve() {}\n")
    beta = repo / "engine/cards/cards_1/set/beta.rs"
    beta.write_text(beta.read_text() + "const X: u8 = 1;\n")
    assert adapter.script_checks(repo, []) == before

    monkeypatch.setenv("PLAYED_BETA", "1")
    after = adapter.script_checks(repo, [])
    changed = [c["check"] for c, b in zip(after, before, strict=True) if c != b]
    assert changed == ["script:beta/start/yours", "script:beta/start/theirs"]


def test_a_split_card_slug_maps_to_its_card_file(repo: Path) -> None:
    folder = repo / "engine/cards/cards_1/set"
    (folder / "fire_ice.rs").write_text(card("Fire", "{1}{R}"))
    alpha = folder / "alpha.rs"
    alpha.write_text(alpha.read_text() + "const OTHER: &str = Card::FireIce;\n")

    assert [c["check"] for c in adapter.script_checks(repo, ["Fire // Ice"])] == [
        "script:fire-ice/start/yours",
        "script:fire-ice/start/theirs",
    ]
    files = adapter.card_files(repo)
    assert adapter.used_files(repo, "alpha", files) == [
        "engine/cards/cards_1/set/alpha.rs",
        "engine/cards/cards_1/set/fire_ice.rs",
    ]


def test_every_card_and_fixture_is_listed_without_a_card(repo: Path) -> None:
    names = [c["check"] for c in adapter.script_checks(repo, [])]
    assert "script:beta/start/theirs" in names
    assert "script:fixtures/table-opening/yours" in names
    assert "script:fixtures/second/theirs" in names


def test_an_unknown_card_is_an_error(repo: Path) -> None:
    with pytest.raises(ValueError):
        adapter.script_checks(repo, ["gamma"])


def test_run_reports_each_result_with_the_panic_of_a_failure(repo: Path) -> None:
    results = repo / "results.jsonl"
    adapter.run_script(
        ["script:alpha/start/yours", "script:beta/start/yours"],
        repo,
        results,
    )
    lines = [json.loads(line) for line in results.read_text().splitlines()]
    assert lines == [
        {"check": "script:alpha/start/yours", "outcome": "pass"},
        {
            "check": "script:beta/start/yours",
            "outcome": "fail",
            "message": "thread panicked: boom",
        },
    ]


def results_of(path: Path) -> list[dict[str, Any]]:
    return [json.loads(line) for line in path.read_text().splitlines()]


def test_run_answers_moment_checks_from_the_listing_and_runs_fixtures(
    repo: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """The listing played every moment in the build the checks run, so a moment's check takes
    the verdict of its listing's play. `script-check`, which the fake fails `beta` in, runs
    only for the checks the listing did not play: here the fixture."""
    monkeypatch.setenv("PANIC_ALPHA", "1")
    listed = [c["check"] for c in adapter.script_checks(repo, [])]
    assert "script:alpha/probe/yours" in listed
    results = repo / "results.jsonl"
    adapter.run_script(
        [
            "script:alpha/probe/yours",
            "script:beta/start/yours",
            "script:fixtures/second/theirs",
        ],
        repo,
        results,
    )
    assert results_of(results) == [
        {
            "check": "script:alpha/probe/yours",
            "outcome": "fail",
            "message": "thread panicked: bad view",
        },
        {"check": "script:beta/start/yours", "outcome": "pass"},
        # What the fake `script-check` reports once it runs, for the fixture.
        {"check": "script:alpha/start/yours", "outcome": "pass"},
        {
            "check": "script:beta/start/yours",
            "outcome": "fail",
            "message": "thread panicked: boom",
        },
    ]


@pytest.mark.parametrize("change", ["binary", "data"])
def test_a_listing_kept_with_another_build_or_data_answers_nothing(
    repo: Path, change: str
) -> None:
    """A rebuilt `vellum_cli`, or a changed data file it reads at run time, may play
    differently, so the checks run `script-check` again."""
    adapter.script_checks(repo, ["beta"])
    assert adapter.answered(["script:beta/start/yours"], repo)[1] == []
    if change == "binary":
        built = adapter.binary(repo)
        built.write_text(built.read_text() + "\n")
    else:
        words = repo / "data/words/en-US/game.ftl"
        words.parent.mkdir(parents=True)
        words.write_text("pass = Pass\n")
    assert adapter.answered(["script:beta/start/yours"], repo) == (
        [],
        ["script:beta/start/yours"],
    )


def test_listing_one_card_keeps_the_plays_of_the_others(repo: Path) -> None:
    adapter.script_checks(repo, [])
    adapter.script_checks(repo, ["alpha"])
    assert sorted(adapter.load_listing(repo)) == [
        "alpha/start/theirs",
        "alpha/start/yours",
        "beta/start/theirs",
        "beta/start/yours",
    ]


def test_runtime_data_is_the_paths_digest_inputs_name() -> None:
    """A kept listing is valid while the binary and the data files it reads are unchanged:
    those files are the paths in `digest_inputs` that are not crates."""
    script = tomllib.loads(MANIFEST.read_text())["family"]["script"]
    named = [p.removesuffix("/**") for p in script["digest_inputs"] if ":" not in p]
    assert sorted(named) == sorted(adapter.RUNTIME_DATA)


def test_android_uses_the_pinned_windows_tools(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    sdk = tmp_path / "Android SDK"
    monkeypatch.setattr(android_sdk, "sys", SimpleNamespace(platform="win32"))
    monkeypatch.setenv("ANDROID_HOME", str(sdk))
    monkeypatch.setenv("NDK_HOME", str(sdk / "ndk" / "other"))
    env = android_sdk.ndk_env()
    tools = sdk / "ndk/28.2.13676358/toolchains/llvm/prebuilt/windows-x86_64/bin"
    assert Path(env["CC_aarch64_linux_android"]) == tools / "clang.exe"
    assert Path(env["AR_aarch64_linux_android"]) == tools / "llvm-ar.exe"
    assert env["CFLAGS_aarch64_linux_android"] == "--target=aarch64-linux-android24"


def test_a_card_whose_scenarios_use_another_card_lists_that_cards_file_too(
    repo: Path,
) -> None:
    alpha = repo / "engine/cards/cards_1/set/alpha.rs"
    alpha.write_text(
        alpha.read_text() + 'Scenario::new("steals").hand(P1, &[Card::Beta]);\n'
    )
    files = adapter.card_files(repo)
    assert adapter.used_files(repo, "alpha", files) == [
        "engine/cards/cards_1/set/alpha.rs",
        "engine/cards/cards_1/set/beta.rs",
    ]
    # Beta's checks do not read Alpha's file.
    assert adapter.used_files(repo, "beta", files) == [
        "engine/cards/cards_1/set/beta.rs"
    ]


def test_a_card_named_by_its_spelled_out_name_or_through_another_card_is_read(
    repo: Path,
) -> None:
    folder = repo / "engine/cards/cards_1/set"
    (folder / "gamma.rs").write_text(
        card("Gamma") + "const FOUND: &str = names::DELTA;\n"
    )
    (folder / "delta.rs").write_text(card("Delta"))
    (folder / "omega.rs").write_text(card("Omega"))
    # Beta's scenarios name Omega, which Alpha's scenarios never play.
    beta = folder / "beta.rs"
    beta.write_text(
        beta.read_text()
        + 'pub mod scenarios {\n  Scenario::new("x").hand(P0, &[Card::Omega]);\n}\n'
    )
    alpha = folder / "alpha.rs"
    alpha.write_text(
        alpha.read_text()
        + 'Scenario::new("Alpha meets Beta").hand(P1, &["Beta", Token::Gamma]);\n'
    )
    assert adapter.used_files(repo, "alpha", adapter.card_files(repo)) == [
        f"engine/cards/cards_1/set/{name}.rs"
        for name in ("alpha", "beta", "delta", "gamma")
    ]


def test_card_references_match_names_variants_and_constants() -> None:
    assert adapter.letters("Jace, Vryn's Prodigy") == adapter.letters(
        "JaceVrynsProdigy"
    )
    assert adapter.letters("MANA_CRYPT") == adapter.letters("Mana Crypt")


def test_a_fixture_check_reads_native_definitions_and_every_card_file(
    repo: Path,
) -> None:
    checks = {c["check"]: c for c in adapter.script_checks(repo, [])}
    assert checks["script:fixtures/table-opening/yours"] == {
        "check": "script:fixtures/table-opening/yours",
        "inputs": [
            "data/client/fixtures.json",
            "engine/cards",
            "data/table-commands.json",
            "docs/sample-decks",
        ],
    }


def test_a_card_named_only_in_a_comment_is_not_a_reference() -> None:
    text = (
        '/// Copies "Mana Crypt" like Card::Ponder would.\n'
        "const A: &str = Card::Opt; // Card::Brainstorm\n"
        '/* Card::Divination */ const B: &str = "Lightning // Bolt";\n'
    )
    assert adapter.references(text) == {"opt", "lightningbolt"}
