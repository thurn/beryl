"""The Windows cross-build's packaging and its missing-tools message."""

from __future__ import annotations

import zipfile
from pathlib import Path

import pytest

from beryl_tools import windows_cross
from beryl_tools.client import packaging


def test_the_zip_holds_the_binary_and_audio(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    audio = tmp_path / "audio-out"
    audio.mkdir()
    (audio / "click.ogg").write_bytes(b"x")
    monkeypatch.setattr(packaging.audio, "OUTPUT", audio)
    binary = tmp_path / "beryl.exe"
    binary.write_bytes(b"MZ")
    folder = tmp_path / "out" / "Beryl"
    folder.parent.mkdir()

    packaging.package_windows(folder, binary)

    assert (folder / "beryl.exe").is_file()
    with zipfile.ZipFile(folder.with_name("Beryl.zip")) as archive:
        assert {"Beryl/beryl.exe", "Beryl/audio/click.ogg"} <= set(archive.namelist())


def test_missing_tools_name_the_setup_command(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setattr(windows_cross, "have_target", lambda: True)
    monkeypatch.setattr(windows_cross, "have_xwin", lambda: False)
    monkeypatch.setattr(windows_cross, "llvm_bin", lambda: None)

    message = windows_cross.missing()

    assert message is not None and "just windows-setup" in message
    assert "cargo-xwin" in message


def test_versioned_only_tools_are_linked_under_plain_names(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    system_bin = tmp_path / "bin"
    system_bin.mkdir()
    for name in ("clang", "lld-link-18", "llvm-lib-18"):
        tool = system_bin / name
        tool.write_text("")
        tool.chmod(0o755)
    monkeypatch.setenv("PATH", str(system_bin))
    monkeypatch.setattr(windows_cross, "tools_dir", lambda: tmp_path / "links")

    assert windows_cross.link_system_tools()

    links = tmp_path / "links"
    assert (links / "clang-cl").resolve() == (system_bin / "clang").resolve()
    assert (links / "lld-link").resolve() == (system_bin / "lld-link-18").resolve()
