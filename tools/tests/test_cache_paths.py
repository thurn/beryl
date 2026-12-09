"""Where `default_cache` puts the per-machine cache on each operating system.

On Linux the cache used to default to `~/Library/Caches/vellum`, macOS's folder, because the
rule treated every system that was not Windows as macOS. These tests pin the Linux default to
`$XDG_CACHE_HOME/vellum`, else `~/.cache/vellum`, and check that macOS and Windows keep theirs.
"""

from pathlib import Path

import pytest

from vellum_tools import paths


def test_linux_uses_xdg_cache_home(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    monkeypatch.setattr(paths.sys, "platform", "linux")
    monkeypatch.setenv("XDG_CACHE_HOME", str(tmp_path / "xdg"))
    assert paths.default_cache() == tmp_path / "xdg" / "vellum"


def test_linux_falls_back_to_dot_cache(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    monkeypatch.setattr(paths.sys, "platform", "linux")
    monkeypatch.delenv("XDG_CACHE_HOME", raising=False)
    monkeypatch.setattr(Path, "home", staticmethod(lambda: tmp_path))
    assert paths.default_cache() == tmp_path / ".cache" / "vellum"


def test_macos_keeps_library_caches(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    monkeypatch.setattr(paths.sys, "platform", "darwin")
    monkeypatch.setenv("XDG_CACHE_HOME", str(tmp_path / "xdg"))
    monkeypatch.setattr(Path, "home", staticmethod(lambda: tmp_path))
    assert paths.default_cache() == tmp_path / "Library" / "Caches" / "vellum"


def test_windows_keeps_local_app_data(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    monkeypatch.setattr(paths.sys, "platform", "win32")
    monkeypatch.setenv("LOCALAPPDATA", str(tmp_path / "local"))
    assert paths.default_cache() == tmp_path / "local" / "vellum"
