"""Path grammar validation in `vellum_tools.publish.manifest`."""

from __future__ import annotations

import pytest

from vellum_tools.publish import manifest

SHA = "5cfc8c2573a1d0e4b6f2c9e8a7d6b5c4f3e2d1c0"
HASH = "9f2b6c1d8e4a7f3b0c5d2e9a6b1f4c8d7e3a0b5c2d9f6e1a4b8c7d3e0f5a2b6c"


def _build(paths: list[tuple[str, str]]) -> manifest.Manifest:
    return manifest.build(
        serial=1,
        sha=SHA,
        built_at="2026-12-02T10:00:00Z",
        platform="macos-arm64",
        interface=(1, 0),
        save_format=16,
        files=[
            manifest.FileEntry(path, HASH, 10, group=group) for path, group in paths
        ],
        bad=[],
    )


@pytest.mark.parametrize(
    "bad_path",
    [
        "",
        "/etc/passwd",
        "../outside",
        "cards/../outside",
        "cards//ja.table",
        "cards/",
        "cards\\ja.table",
        "C:vellum.dll",
        "cards/ja.table.",
        "cards/ja.table ",
        "cards/caf\u00e9.table",
        "manifest.json",
        "MANIFEST.SIG",
        "manifest.json/nested",
        "CON",
        "cards/NUL.bin",
        "cards/COM1/ja.table",
        "LPT9.dat",
        "a" * 256,
    ],
)
def test_rejects_unsafe_paths(bad_path: str) -> None:
    with pytest.raises(manifest.ManifestError):
        _build([("libvellum_game.dylib", "base"), (bad_path, "cards-ja")])


def test_rejects_case_aliases_and_cross_group_file_dir_conflicts() -> None:
    with pytest.raises(manifest.ManifestError):
        _build([("cards/ja.table", "cards-ja"), ("CARDS/JA.TABLE", "base")])
    with pytest.raises(manifest.ManifestError):
        _build([("data/cards", "base"), ("DATA/cards/ja.bin", "cards-ja")])


def test_accepts_linux_x64_platform() -> None:
    assert "linux-x64" in manifest.PLATFORMS
    assert manifest.LIBRARY_NAMES["linux-x64"] == "libvellum_game.so"
    built = manifest.build(
        serial=1,
        sha=SHA,
        built_at="2026-12-02T10:00:00Z",
        platform="linux-x64",
        interface=(1, 0),
        save_format=16,
        files=[manifest.FileEntry("libvellum_game.so", HASH, 10, group="base")],
        bad=[],
    )
    assert built.platform == "linux-x64"


def test_a_manifest_over_512_kib_is_refused() -> None:
    paths = [(f"cards/{n:06}.table", "base") for n in range(5000)]
    with pytest.raises(manifest.ManifestError, match="limit"):
        _build(paths)
    assert len(manifest.to_bytes(_build(paths[:100]))) < manifest.MAX_MANIFEST_BYTES
