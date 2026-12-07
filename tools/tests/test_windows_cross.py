"""The Windows cross-build's packaging and its missing-tools message."""

from __future__ import annotations

import subprocess
import tomllib
import zipfile
from pathlib import Path

import pytest

from beryl_tools import windows_cross
from beryl_tools.client import packaging
from beryl_tools.ignite import client as client_adapter
from beryl_tools.ignite import client_windows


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


def test_check_build_disables_debuginfo_and_opt_without_affecting_release() -> None:
    check_cmd = windows_cross.build_command(
        release=False,
        target_dir=Path("target/windows-build"),
        config=windows_cross.CHECK_PROFILE_CONFIG,
    )
    assert "profile.dev.debug=0" in check_cmd
    assert 'profile.dev.package."*".opt-level=0' in check_cmd
    assert "profile.dev.package.ctt-astcenc.opt-level=0" in check_cmd
    assert "profile.dev.package.beryl_card_store.opt-level=1" in check_cmd

    release_cmd = windows_cross.build_command(release=True)
    assert "--release" in release_cmd
    assert "--config" not in release_cmd


def test_client_windows_build_uses_dedicated_product_and_narrow_inputs(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    manifest_path = Path(__file__).resolve().parents[2] / "ignite/checks/client.toml"
    loaded = tomllib.loads(manifest_path.read_text())

    product = loaded["product"]["client-windows-build"]
    assert product["compiles"] is True
    assert product["dir"] == "client"
    assert product["outputs"] == ["client/target/windows-build"]
    assert str(product["build"]).endswith("client client-windows-build build")
    product_inputs = product["inputs"]
    assert isinstance(product_inputs, list)
    assert "crate-lib:beryl_client" in product_inputs
    assert "engine/crates/**" not in product_inputs
    assert "engine/cards/**" not in product_inputs

    family = loaded["family"]["client-windows-build"]
    assert family["needs"] == ["python-env", "client-windows-build"]
    assert family["list_needs"] == ["python-env"]
    family_inputs = family["inputs"]
    assert isinstance(family_inputs, list)
    assert "crate-lib:beryl_client" in family_inputs
    assert "engine/crates/**" not in family_inputs
    assert "engine/cards/**" not in family_inputs

    seen: list[tuple[list[str], object]] = []

    def fake_run(
        command: list[str], **options: object
    ) -> subprocess.CompletedProcess[str]:
        seen.append((command, options.get("cwd")))
        return subprocess.CompletedProcess(command, 0)

    monkeypatch.setattr(windows_cross, "missing", lambda: None)
    monkeypatch.setattr(windows_cross, "environment", lambda: {})
    monkeypatch.setattr(subprocess, "run", fake_run)
    assert client_adapter.main(["client-windows-build", "build"]) == 0
    assert seen == [
        (client_windows.command(client_adapter.WORKSPACE), client_adapter.WORKSPACE)
    ]
