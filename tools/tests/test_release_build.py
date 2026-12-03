"""Tests for `release_build`: the clean-tree checks, the cargo command and its environment, and
the image allowlist."""

from __future__ import annotations

import json
import subprocess
from collections.abc import Mapping
from pathlib import Path
from typing import Any

import pytest

from beryl_tools.client import paths, release_build

COMMIT = "a" * 40
# The tree, a data file and the image allowlist.
Setup = tuple[Path, Path, Path]


class FakeRunner:
    """Answers git with a status and a HEAD, and records each cargo command and environment."""

    def __init__(self, tree: Path, status: str = "", head: str = COMMIT) -> None:
        self.tree = tree
        self.status = status
        self.head = head
        self.cargo: list[tuple[list[str], dict[str, str]]] = []
        self.status_after: str | None = None
        self.builds = 0

    def __call__(
        self, command: list[str], env: Mapping[str, str] | None, cwd: Path
    ) -> subprocess.CompletedProcess[str]:
        if command[:2] == ["git", "status"]:
            out = (
                self.status_after
                if self.builds and self.status_after is not None
                else self.status
            )
        elif command[:2] == ["git", "rev-parse"]:
            out = self.head + "\n"
        else:
            assert env is not None
            self.cargo.append((command, dict(env)))
            self.builds += 1
            binary = self.tree / "target" / "release" / "beryl"
            binary.parent.mkdir(parents=True, exist_ok=True)
            binary.write_bytes(b"binary")
            dsym = binary.with_name("beryl.dSYM")
            dsym.mkdir(exist_ok=True)
            (dsym / "dwarf").write_bytes(b"dwarf")
            out = ""
        return subprocess.CompletedProcess(command, 0, out, "")


@pytest.fixture
def setup(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> Setup:
    monkeypatch.setattr(paths, "build_lock", lambda: tmp_path / "build.lock")
    monkeypatch.setattr(paths, "WORKSPACE", tmp_path)
    tree = tmp_path
    data = tmp_path / "store.tsv"
    data.write_text("card\n")
    allowlist = tmp_path / "images.json"
    allowlist.write_text(
        json.dumps({"allowed": [{"name": "icon.icns", "reason": "x"}]})
    )
    return tree, data, allowlist


def build(setup: Setup, runner: FakeRunner, **extra: Any) -> dict[str, dict[str, int]]:
    tree, data, allowlist = setup
    return release_build.build_release_artifacts(
        COMMIT,
        tree / "out",
        run=runner,
        environ=extra.pop("environ", {}),
        root=tree,
        target_dir=tree / "target",
        data_files=extra.pop("data_files", [(data, "data/store.tsv")]),
        allowlist=allowlist,
        **extra,
    )


def test_dirty_tree_is_refused(setup: Setup) -> None:
    runner = FakeRunner(setup[0], status=" M src/lib.rs\n")
    with pytest.raises(release_build.Refused, match="uncommitted or untracked"):
        build(setup, runner)
    assert runner.cargo == []


def test_untracked_file_is_refused(setup: Setup) -> None:
    runner = FakeRunner(setup[0], status="?? notes.txt\n")
    with pytest.raises(release_build.Refused, match="notes.txt"):
        build(setup, runner)


def test_wrong_head_is_refused(setup: Setup) -> None:
    runner = FakeRunner(setup[0], head="b" * 40)
    with pytest.raises(release_build.Refused, match="HEAD is b+, not the commit"):
        build(setup, runner)
    assert runner.cargo == []


def test_tree_changed_by_the_build_is_refused(setup: Setup) -> None:
    runner = FakeRunner(setup[0])
    runner.status_after = "?? generated.rs\n"
    with pytest.raises(release_build.Refused, match="after the build"):
        build(setup, runner)


def test_cargo_is_locked_release_and_without_developer_variables(setup: Setup) -> None:
    runner = FakeRunner(setup[0])
    environ = {
        "PATH": "/bin",
        "BERYL_BUNDLE_BUGS_REPO": "/repo",
        "BERYL_BUNDLE_BUGS_UV": "/uv",
        "BERYL_COMMIT": "unrelated",
    }
    build(setup, runner, environ=environ)
    ((command, env),) = runner.cargo
    assert "--locked" in command and "--release" in command
    assert 'profile.release.strip="symbols"' in command
    assert not [name for name in env if name.startswith("BERYL_BUNDLE_BUGS_")]
    assert env["BERYL_COMMIT"] == COMMIT
    assert env["PATH"] == "/bin"


def test_outputs_and_size_report(setup: Setup) -> None:
    runner = FakeRunner(setup[0])
    report = build(setup, runner)
    out = setup[0] / "out"
    assert (out / "beryl").read_bytes() == b"binary"
    assert (out / "beryl.dSYM" / "dwarf").exists()
    assert report["data/store.tsv"]["raw"] == 5
    assert json.loads((out / "size-report.json").read_text()) == report


def test_image_off_the_allowlist_fails_the_build(setup: Setup) -> None:
    tree, data, _ = setup
    planted = tree / "card.bin"
    planted.write_bytes(b"\xff\xd8\xff\xe0" + b"jpeg data")
    runner = FakeRunner(tree)
    with pytest.raises(release_build.Refused, match="card.bin"):
        build(setup, runner, data_files=[(planted, "data/card.bin")])


def test_allowlisted_image_passes(setup: Setup) -> None:
    tree = setup[0]
    icon = tree / "icon.icns"
    icon.write_bytes(b"icns")
    report = build(setup, FakeRunner(tree), data_files=[(icon, "icon.icns")])
    assert "icon.icns" in report


def test_image_kinds_by_first_bytes(tmp_path: Path) -> None:
    samples = {
        "png": b"\x89PNG\r\n\x1a\n",
        "jpeg": b"\xff\xd8\xff\xdb",
        "webp": b"RIFF\0\0\0\0WEBP",
    }
    file = tmp_path / "x.dat"
    for kind, head in samples.items():
        file.write_bytes(head + b"rest")
        assert release_build.image_kind(file) == kind
    file.write_bytes(b"plain text")
    assert release_build.image_kind(file) is None


def test_commit_must_be_a_full_hash(setup: Setup) -> None:
    with pytest.raises(release_build.Refused, match="full commit hash"):
        release_build.build_release_artifacts("abc", setup[0] / "out")


def test_the_real_allowlist_names_each_entry_with_a_reason() -> None:
    entries = json.loads(release_build.IMAGE_ALLOWLIST.read_text())["allowed"]
    assert entries and all(e["name"] and e["reason"] for e in entries)
