"""Tests for `release_build`: the clean-tree checks, the cargo command and its environment, and
the image allowlist."""

from __future__ import annotations

import json
import subprocess
from collections.abc import Mapping
from pathlib import Path
from typing import Any

import pytest

from vellum_tools import linux_cross, windows_cross
from vellum_tools.client import paths, release_build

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
        # The bytes of the game library the fake build writes.
        self.library = b"lib-binary"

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
            if command[:2] == ["cargo", "xwin"]:
                return self.windows_artifact(command)
            if command[:2] == ["cargo", "zigbuild"]:
                return self.linux_artifact(command)
            release_dir = self.tree / "target" / "release"
            release_dir.mkdir(parents=True, exist_ok=True)
            if "vellum_desktop" in command:
                host = release_build.HOST_BUILD.artifact(self.tree / "target")
                host.write_bytes(b"host-binary")
                dsym = host.with_name(host.name + ".dSYM")
                dsym.mkdir(exist_ok=True)
                (dsym / "dwarf").write_bytes(b"host-dwarf")
            elif "vellum_client" in command:
                lib = release_build.LIBRARY_BUILD.artifact(self.tree / "target")
                lib.write_bytes(self.library)
                dsym = lib.with_name(lib.name + ".dSYM")
                dsym.mkdir(exist_ok=True)
                (dsym / "dwarf").write_bytes(b"lib-dwarf")
            out = ""
        return subprocess.CompletedProcess(command, 0, out, "")

    def linux_artifact(self, command: list[str]) -> subprocess.CompletedProcess[str]:
        target = self.tree / "target" / linux_cross.TARGET / "release"
        target.mkdir(parents=True, exist_ok=True)
        out = ""
        if "vellum_desktop" in command:
            artifact = target / "vellum_desktop"
        else:
            artifact = target / "deps" / "libvellum_client-abc.so"
            artifact.parent.mkdir(exist_ok=True)
            out = json.dumps(
                {
                    "reason": "compiler-artifact",
                    "target": {"name": "vellum_client"},
                    "filenames": [str(artifact)],
                }
            )
        artifact.write_bytes(b"Linux binary")
        return subprocess.CompletedProcess(command, 0, out, "")

    def windows_artifact(self, command: list[str]) -> subprocess.CompletedProcess[str]:
        target = self.tree / "target" / windows_cross.TARGET / "release"
        target.mkdir(parents=True, exist_ok=True)
        out = ""
        if "vellum_desktop" in command:
            artifact = target / "vellum_desktop.exe"
        else:
            artifact = target / "deps" / "vellum_client-abc.dll"
            artifact.parent.mkdir(exist_ok=True)
            out = json.dumps(
                {
                    "reason": "compiler-artifact",
                    "target": {"name": "vellum_client"},
                    "filenames": [str(artifact.with_suffix(".dll.lib")), str(artifact)],
                }
            )
        artifact.write_bytes(b"Windows binary")
        artifact.with_suffix(".pdb").write_bytes(b"Windows debug info")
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
        cross_linux=extra.pop("cross_linux", False),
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
        "VELLUM_BUNDLE_BUGS_REPO": "/repo",
        "VELLUM_BUNDLE_BUGS_UV": "/uv",
        "VELLUM_COMMIT": "unrelated",
        "VELLUM_CHANNEL": "canary",
        "RUSTFLAGS": "-C debug-assertions",
        "CARGO_ENCODED_RUSTFLAGS": "-Cpanic=abort",
        "RUSTC_WRAPPER": "/tmp/wrapper",
        "CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS": "true",
        "CARGO_HOME": "/cargo",
    }
    build(setup, runner, environ=environ)
    assert len(runner.cargo) == 2
    host_cmd, host_env = runner.cargo[0]
    lib_cmd, lib_env = runner.cargo[1]
    assert "-p" in host_cmd and "vellum_desktop" in host_cmd
    assert "rustc" in lib_cmd and "--crate-type" in lib_cmd and "cdylib" in lib_cmd
    assert "--no-default-features" in lib_cmd
    for command, env in (runner.cargo[0], runner.cargo[1]):
        assert "--locked" in command and "--release" in command
        assert 'profile.release.strip="symbols"' in command
        assert env == {"PATH": "/bin", "CARGO_HOME": "/cargo", "VELLUM_COMMIT": COMMIT}


def test_outputs_and_size_report(setup: Setup) -> None:
    runner = FakeRunner(setup[0])
    report = build(setup, runner)
    out = setup[0] / "out"
    host = release_build.host_name()
    lib = release_build.library_name()
    assert (out / host).read_bytes() == b"host-binary"
    assert (out / f"{host}.dSYM" / "dwarf").exists()
    assert (out / lib).read_bytes() == b"lib-binary"
    assert (out / f"{lib}.dSYM" / "dwarf").exists()
    assert report["data/store.tsv"]["raw"] == 5
    assert report["data/store.tsv"]["group"] == "base"
    assert json.loads((out / "size-report.json").read_text()) == report


def test_cross_build_uses_xwin_and_collects_windows_artifacts(
    setup: Setup, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(
        windows_cross, "environment", lambda env: {**env, "XWIN_ARCH": "x86_64"}
    )
    runner = FakeRunner(setup[0])
    report = build(setup, runner, cross_windows=True)
    assert {p for p in report if p.endswith((".dll", ".exe", ".pdb"))} == {
        "vellum_desktop.exe",
        "vellum_desktop.pdb",
        "vellum_game.dll",
        "vellum_client-abc.pdb",
    }
    for (command, env), subcommand in zip(
        runner.cargo, ("build", "rustc"), strict=True
    ):
        assert command[:5] == [
            "cargo",
            "xwin",
            subcommand,
            "--target",
            windows_cross.TARGET,
        ]
        assert "--locked" in command and "--release" in command
        assert 'profile.release.strip="symbols"' in command
        assert 'profile.release.split-debuginfo="packed"' not in command
        assert env["XWIN_ARCH"] == "x86_64"
        assert env["VELLUM_COMMIT"] == COMMIT


def test_linux_build_targets_glibc_2_31_with_zigbuild(
    setup: Setup, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(linux_cross, "missing", lambda: None)
    monkeypatch.setattr(linux_cross, "zig_bin", lambda: Path("/zig"))
    runner = FakeRunner(setup[0])
    report = build(setup, runner, cross_linux=True)
    assert {p for p in report if p.endswith(".so") or p == "vellum_desktop"} == {
        "vellum_desktop",
        "libvellum_game.so",
    }
    for (command, env), subcommand in zip(
        runner.cargo, ("build", "rustc"), strict=True
    ):
        assert command[:5] == [
            "cargo",
            "zigbuild",
            subcommand,
            "--target",
            "x86_64-unknown-linux-gnu.2.31",
        ]
        assert env["PATH"].startswith("/zig")


def test_linux_build_without_its_tools_is_refused(
    setup: Setup, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(linux_cross, "missing", lambda: "run `just linux-setup`")
    runner = FakeRunner(setup[0])
    with pytest.raises(release_build.Refused, match="linux-setup"):
        build(setup, runner, cross_linux=True)
    assert runner.cargo == []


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


def test_a_data_file_compiled_into_the_library_fails_the_build(setup: Setup) -> None:
    tree = setup[0]
    store = tree / "card-store.tsv"
    contents = bytes(range(256)) * (release_build.COMPILED_IN_MIN_BYTES // 256)
    store.write_bytes(contents)
    runner = FakeRunner(tree)
    runner.library = b"code" + contents + b"more code"
    with pytest.raises(release_build.Refused, match="card-store.tsv in "):
        build(setup, runner, data_files=[(store, "card-store.tsv")])


def test_a_large_data_file_beside_the_library_passes(setup: Setup) -> None:
    tree = setup[0]
    store = tree / "card-store.tsv"
    store.write_bytes(bytes(range(256)) * (release_build.COMPILED_IN_MIN_BYTES // 256))
    report = build(setup, FakeRunner(tree), data_files=[(store, "card-store.tsv")])
    assert report["card-store.tsv"]["raw"] == release_build.COMPILED_IN_MIN_BYTES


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


def test_optional_language_tables_and_japanese_font_staging_and_groups(
    setup: Setup,
) -> None:
    tree, _, allowlist = setup
    (tree / "data").mkdir(exist_ok=True)
    (tree / "data" / "card-store.tsv").write_text("base\n")
    (tree / "data" / "audio" / "assets").mkdir(parents=True, exist_ok=True)
    (tree / "data" / "audio" / "assets" / "a.m4a").write_bytes(b"audio")
    # One language table and the Japanese font exist; the other four tables are absent.
    (tree / "data" / "cards-ja.bin").write_bytes(b"ja-table")
    (tree / "data" / "fonts" / "ja").mkdir(parents=True, exist_ok=True)
    (tree / "data" / "fonts" / "ja" / "NotoSansJP-VF.ttf").write_bytes(b"ja-font")

    out = tree / "out"
    report = release_build.build_release_artifacts(
        COMMIT,
        out,
        run=FakeRunner(tree),
        environ={},
        root=tree,
        target_dir=tree / "target",
        data_files=release_build.default_data_files(tree),
        allowlist=allowlist,
        cross_linux=False,
    )
    assert (out / "data" / "cards-ja.bin").read_bytes() == b"ja-table"
    assert (
        out / "data" / "fonts" / "ja" / "NotoSansJP-VF.ttf"
    ).read_bytes() == b"ja-font"
    assert not (out / "data" / "cards-fr.bin").exists()
    assert report["card-store.tsv"]["group"] == "base"
    assert report["audio/a.m4a"]["group"] == "base"
    assert report["data/cards-ja.bin"]["group"] == "cards-ja"
    assert report["data/fonts/ja/NotoSansJP-VF.ttf"]["group"] == "font-ja"


def test_optional_groups_omitted_when_absent(setup: Setup) -> None:
    tree, _, _ = setup
    (tree / "data" / "audio" / "assets").mkdir(parents=True, exist_ok=True)
    (tree / "data" / "card-store.tsv").write_text("base\n")
    staged = release_build.default_data_files(tree)
    assert [name for _, name in staged] == ["card-store.tsv", "audio"]


def test_linux_icon_is_a_256_pixel_png_made_from_the_app_icon() -> None:
    import struct

    from vellum_tools.client import linux_icon

    png = linux_icon.make(release_build.MACOS_ICON.read_bytes())
    assert png.startswith(b"\x89PNG\r\n\x1a\n")
    assert struct.unpack(">II", png[16:24]) == (256, 256)
