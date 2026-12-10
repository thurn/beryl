"""The shared script and native app check declarations, and the script adapter."""

from __future__ import annotations

import fnmatch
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


def test_an_engine_edit_reaches_moment_checks_only_through_their_digests() -> None:
    """A moment's check hashes its family's `inputs` and, since it has a digest, its products'
    inputs less what `digest_inputs` names (docs/ignite.md, "Declaring a family"). So an edit
    to the engine, a card or the data `vellum_cli` reads must match no family input and be
    covered by `digest_inputs`, and so must every path `engine-bins` reads."""
    script = tomllib.loads(MANIFEST.read_text())["family"]["script"]
    rust = tomllib.loads((MANIFEST.parent / "rust.toml").read_text())
    product = rust["product"]["engine-bins"]["inputs"]
    digested = script["digest_inputs"]
    edits = [
        "engine/crates/vellum_rules/src/lib.rs",
        "engine/crates/vellum_kernel/src/lib.rs",
        "engine/cards/cards_2018/dom/damping_sphere.rs",
        "engine/cards/cards_2018/build.rs",
        "data/card-store.tsv",
        "data/words/en/cards.ftl",
        "docs/sample-decks/wu-control.txt",
    ]
    for path in edits:
        assert not covered(path, script["inputs"]), path
        assert covered(path, digested), path
    # A crate pattern names a package under engine/, which `engine/**` covers.
    for pattern in product:
        if not pattern.startswith("crate"):
            assert covered(pattern, digested), pattern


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
