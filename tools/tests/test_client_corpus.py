"""A corpus sweep reports the recordings it cannot cover and resumes completed parts."""

import json
import subprocess
from collections.abc import Iterable
from pathlib import Path

import pytest

from vellum_tools.client import corpus, pack
from vellum_tools.ignite import client as adapter
from vellum_tools.ignite import recording_references
from .test_client_pack import encode


def test_a_renamed_scenario_requires_a_corpus_update(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    data: Path = tmp_path / "data/client"
    data.mkdir(parents=True)
    index: Path = data / "corpus.txt"
    previous = "damping-sphere/a-sphere-counts-earlier-spells-by-its-controller"
    generated: str = "damping-sphere/a-sphere-counts-itself-as-the-third-spell"
    index.write_text(f"{previous}\n{previous}-1\nopening\n", encoding="utf-8")
    monkeypatch.chdir(tmp_path)
    monkeypatch.delenv("CARGO_TARGET_DIR", raising=False)
    monkeypatch.delenv("IGNITE_RESULTS", raising=False)
    asked: list[list[str]] = []

    def generate(
        args: list[str], *, cwd: Path, **_: object
    ) -> subprocess.CompletedProcess[str]:
        assert Path(args[0]).parent == tmp_path / "engine/target/debug"
        assert args[1] == "corpus-names"
        assert args[3] == str(data / "fixtures.json")
        assert cwd == tmp_path / "engine"
        asked.append(Path(args[2]).read_text(encoding="utf-8").splitlines())
        return subprocess.CompletedProcess(args, 0, f"{generated}\nopening\n", "")

    monkeypatch.setattr(recording_references.subprocess, "run", generate)
    assert recording_references.main(["list"]) == 0
    listed = [json.loads(line) for line in capsys.readouterr().out.splitlines()]
    check = "recording-references:damping-sphere"
    assert [entry["check"] for entry in listed] == [
        check,
        "recording-references:fixture-lines",
    ]
    assert recording_references.main(["run", check]) == 1
    # The engine is asked only for the names of the lines the check covers.
    assert asked == [[previous, f"{previous}-1"]]
    failed = json.loads(capsys.readouterr().out)
    assert failed["check"] == check
    assert failed["outcome"] == "fail"
    assert failed["message"].splitlines() == [
        f"data/client/corpus.txt:1: no recording named '{previous}'",
        f"data/client/corpus.txt:2: no recording named '{previous}-1'",
    ]

    index.write_text(f"{generated}\nopening\n", encoding="utf-8")
    assert recording_references.main(["run", check]) == 0
    assert json.loads(capsys.readouterr().out) == {"check": check, "outcome": "pass"}


def test_sweep_fails_when_a_pack_has_an_unrepresented_signature(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    baseline_pack = tmp_path / "baseline.bin"
    baseline_pack.write_bytes(encode([("opening", 0, "[]")]))
    card_pack = tmp_path / "part.bin"
    card_pack.write_bytes(encode([("card/cast", 0, '[{"shape":"cast"}]')]))
    part = corpus.Part("cards_test", "test-inputs")
    inspected: list[Path] = []

    def inspect(
        _binary: Path, selected: Path, operation: str, baseline: str
    ) -> subprocess.CompletedProcess[str]:
        inspected.append(selected)
        entries = pack.read(selected.read_bytes())
        if operation == "--snapshot":
            Path(baseline).write_text(entries[0].messages())
            return subprocess.CompletedProcess[str]([], 0, "", "")
        signatures = Path(baseline).read_text()
        missing = [entry.name for entry in entries if entry.messages() != signatures]
        return subprocess.CompletedProcess[str](
            [],
            int(bool(missing)),
            json.dumps({"missing": missing, "faults": [], "tests": 2}),
            "",
        )

    monkeypatch.setattr(corpus.client_paths, "cache", lambda: tmp_path)
    monkeypatch.setattr(corpus, "parts", lambda _names: [part])
    monkeypatch.setattr(corpus.card_files, "implemented", lambda: {})
    monkeypatch.setattr(corpus, "inspect", inspect)
    monkeypatch.setattr(
        pack,
        "record",
        lambda _binary, *selection: card_pack if selection else baseline_pack,
    )
    args = ["--sweep", "--crate", part.crate]
    assert corpus.run(args, Path("client"), Path("record")) == 1
    printed = capsys.readouterr()
    assert "cards_test: 2 tests" in printed.out
    assert "card/cast" in printed.err
    assert "just client corpus --update" in printed.err
    assert corpus.run(args, Path("client"), Path("record")) == 1
    assert inspected == [baseline_pack, card_pack]


def test_exploration_lists_one_check_per_crate(
    monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    monkeypatch.setattr(corpus, "crates", lambda: ["cards_a", "cards_b"])
    monkeypatch.setattr(
        corpus, "parts", lambda names: [corpus.Part(n, f"hash-{n}") for n in names]
    )
    assert adapter.main(["client-corpus", "list"]) == 0
    assert [json.loads(line) for line in capsys.readouterr().out.splitlines()] == [
        {"check": "client-corpus:cards_a"},
        {"check": "client-corpus:cards_b"},
    ]
    assert adapter.main(["client-corpus", "next"]) == 0
    assert [json.loads(line) for line in capsys.readouterr().out.splitlines()] == [
        {"check": "client-corpus:cards_a", "digest": "hash-cards_a"},
        {"check": "client-corpus:cards_b", "digest": "hash-cards_b"},
    ]


def test_exploration_reports_each_requested_crate_as_it_finishes(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    results: Path = tmp_path / "results.jsonl"
    monkeypatch.setenv("IGNITE_RESULTS", str(results))
    monkeypatch.setattr(
        corpus, "parts", lambda names: [corpus.Part(n, f"hash-{n}") for n in names]
    )
    first_result: dict[str, str] = {"check": "client-corpus:cards_b", "outcome": "pass"}
    failed: corpus.Sweep = corpus.Sweep(missing=["card/cast"], faults=[], tests=2)

    def sweep(
        pending: Iterable[corpus.Part], _inspector: Path, _recorder: Path
    ) -> Iterable[tuple[corpus.Part, corpus.Sweep]]:
        first, second = pending
        assert [first.crate, second.crate] == ["cards_b", "cards_a"]
        yield first, corpus.Sweep(missing=[], faults=[], tests=2)
        assert [json.loads(line) for line in results.read_text().splitlines()] == [
            first_result
        ]
        yield second, failed

    monkeypatch.setattr(corpus, "sweep", sweep)
    checks = ["client-corpus:cards_b", "client-corpus:cards_a"]
    assert adapter.main(["client-corpus", "run", *checks]) == 1
    assert [json.loads(line) for line in results.read_text().splitlines()] == [
        first_result,
        {
            "check": "client-corpus:cards_a",
            "outcome": "fail",
            "message": failed.message(),
        },
    ]


def test_a_card_change_in_one_crate_invalidates_every_crate(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Each part is checked against a baseline recorded from every crate, so its digest must
    change when a card in another crate changes, and stay put when nothing does."""
    for crate in ("cards_a", "cards_b"):
        (tmp_path / "engine/cards" / crate / "set").mkdir(parents=True)
        (tmp_path / "engine/cards" / crate / "Cargo.toml").write_text("[package]\n")
        (tmp_path / "engine/cards" / crate / "set/card.rs").write_text(f"// {crate}\n")
    subprocess.run(["git", "init", "-q"], cwd=tmp_path, check=True)
    monkeypatch.setattr(corpus.paths, "REPO", tmp_path)
    monkeypatch.setattr(corpus, "CRATES", tmp_path / "engine/cards")

    before = {part.crate: part.digest for part in corpus.parts(corpus.crates())}
    assert set(before) == {"cards_a", "cards_b"}
    assert before["cards_a"] != before["cards_b"]
    assert {part.crate: part.digest for part in corpus.parts(corpus.crates())} == before
    assert corpus.parts(["cards_b"]) == [corpus.Part("cards_b", before["cards_b"])]

    (tmp_path / "engine/cards/cards_a/set/card.rs").write_text("// edited\n")
    after = {part.crate: part.digest for part in corpus.parts(corpus.crates())}
    assert after["cards_b"] != before["cards_b"]
    assert after["cards_a"] != before["cards_a"]


def test_write_atomic_text_cleans_up_temp_file_on_replace_failure(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    from vellum_tools import system

    target = tmp_path / "cache.json"

    def fail_replace(_src: object, _dst: object) -> None:
        raise PermissionError("held by reader")

    monkeypatch.setattr(system.os, "replace", fail_replace)
    monkeypatch.setattr(system.time, "sleep", lambda _s: None)
    with pytest.raises(PermissionError):
        system.write_atomic_text(target, "{}")
    assert not list(tmp_path.glob("*.tmp"))


def test_sweep_writes_progress_file_when_configured(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    baseline_pack = tmp_path / "baseline.bin"
    baseline_pack.write_bytes(encode([("opening", 0, "[]")]))
    card_pack = tmp_path / "part.bin"
    card_pack.write_bytes(encode([("card/cast", 0, '[{"shape":"cast"}]')]))
    parts = [
        corpus.Part("cards_cached", "cached-digest"),
        corpus.Part("cards_fresh", "fresh-digest"),
    ]
    (tmp_path / "corpus-cached-digest.json").write_text(
        json.dumps({"missing": [], "faults": [], "tests": 1}), encoding="utf-8"
    )

    def inspect(
        _binary: Path, _selected: Path, operation: str, baseline: str
    ) -> subprocess.CompletedProcess[str]:
        if operation == "--snapshot":
            Path(baseline).write_text("snap")
            return subprocess.CompletedProcess[str]([], 0, "", "")
        return subprocess.CompletedProcess[str](
            [], 0, json.dumps({"missing": [], "faults": [], "tests": 3}), ""
        )

    monkeypatch.setattr(corpus.client_paths, "cache", lambda: tmp_path)
    monkeypatch.setattr(corpus.card_files, "implemented", lambda: {})
    monkeypatch.setattr(corpus, "inspect", inspect)
    monkeypatch.setattr(
        pack,
        "record",
        lambda _binary, *selection: card_pack if selection else baseline_pack,
    )

    monkeypatch.delenv(corpus.PROGRESS_ENV, raising=False)
    assert [
        part.crate for part, _ in corpus.sweep(parts, Path("client"), Path("record"))
    ] == [
        "cards_cached",
        "cards_fresh",
    ]
    (tmp_path / "corpus-fresh-digest.json").unlink()

    progress = tmp_path / "progress.txt"
    monkeypatch.setenv(corpus.PROGRESS_ENV, str(progress))
    assert [
        part.crate for part, _ in corpus.sweep(parts, Path("client"), Path("record"))
    ] == [
        "cards_cached",
        "cards_fresh",
    ]
    lines = progress.read_text(encoding="utf-8").splitlines()
    assert len(lines) == 3
    assert "cards_cached" in lines[0]
    assert "baseline" in lines[1]
    assert "cards_fresh" in lines[2]


def test_sweep_reuses_cached_baseline_snapshot_across_invocations(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    baseline_pack = tmp_path / "baseline.bin"
    baseline_pack.write_bytes(encode([("opening", 0, "[]")]))
    card_pack = tmp_path / "part.bin"
    card_pack.write_bytes(encode([("card/cast", 0, "[]")]))
    inspector = tmp_path / "client"
    inspector.write_bytes(b"inspector-v1")
    snapshots = 0

    def inspect(
        _binary: Path, _selected: Path, operation: str, baseline: str
    ) -> subprocess.CompletedProcess[str]:
        nonlocal snapshots
        if operation == "--snapshot":
            snapshots += 1
            Path(baseline).write_bytes(b"snap")
            return subprocess.CompletedProcess[str]([], 0, "", "")
        assert Path(baseline).read_bytes() == b"snap"
        return subprocess.CompletedProcess[str](
            [], 0, json.dumps({"missing": [], "faults": [], "tests": 2}), ""
        )

    monkeypatch.setattr(corpus.client_paths, "cache", lambda: tmp_path)
    monkeypatch.setattr(corpus.card_files, "implemented", lambda: {})
    monkeypatch.setattr(corpus, "inspect", inspect)
    monkeypatch.setattr(
        pack,
        "record",
        lambda _binary, *selection: card_pack if selection else baseline_pack,
    )

    list(corpus.sweep([corpus.Part("cards_a", "digest-a")], inspector, Path("record")))
    list(corpus.sweep([corpus.Part("cards_b", "digest-b")], inspector, Path("record")))
    assert snapshots == 1

    # Rebuilding the inspector binary invalidates the cached baseline snapshot.
    inspector.write_bytes(b"inspector-v2")
    list(corpus.sweep([corpus.Part("cards_c", "digest-c")], inspector, Path("record")))
    assert snapshots == 2


def test_parts_ignores_unrelated_crates_tests_and_docs(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    for rel, text in (
        ("engine/cards/cards_a/Cargo.toml", "[package]\n"),
        ("engine/cards/cards_a/set/card.rs", "// card\n"),
        ("client/crates/vellum_desktop/src/lib.rs", "// desktop\n"),
        ("client/crates/app_client/src/lib.rs", "// app\n"),
        ("client/crates/app_client/tests/all/mod.rs", "// test\n"),
        ("client/crates/app_client/AGENTS.md", "# docs\n"),
        ("engine/crates/vellum_bench/src/lib.rs", "// bench\n"),
    ):
        target = tmp_path / rel
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(text, encoding="utf-8")
    subprocess.run(["git", "init", "-q"], cwd=tmp_path, check=True)
    monkeypatch.setattr(corpus.paths, "REPO", tmp_path)
    monkeypatch.setattr(corpus, "CRATES", tmp_path / "engine/cards")

    before = corpus.parts(["cards_a"])[0].digest

    (tmp_path / "client/crates/vellum_desktop/src/lib.rs").write_text("// changed\n")
    (tmp_path / "client/crates/app_client/tests/all/mod.rs").write_text("// changed\n")
    (tmp_path / "client/crates/app_client/AGENTS.md").write_text("# changed\n")
    (tmp_path / "engine/crates/vellum_bench/src/lib.rs").write_text("// changed\n")
    assert corpus.parts(["cards_a"])[0].digest == before

    (tmp_path / "client/crates/app_client/src/lib.rs").write_text("// changed\n")
    assert corpus.parts(["cards_a"])[0].digest != before
