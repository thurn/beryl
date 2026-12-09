"""Tests for `pack_linux`: tarball layout, determinism, and validation."""

from __future__ import annotations

import hashlib
import tarfile
from pathlib import Path

import pytest

from vellum_tools.client import release_build
from vellum_tools.publish import manifest, pack_linux
from vellum_tools.publish.manifest import FileEntry

COMMIT = "b" * 40
SIGNATURE = b"untrusted comment: test\nRWtest\ntrusted comment: test\nRWsig\n"


def _make_built(
    tmp_path: Path,
    *,
    host_bytes: bytes = b"host-binary",
    lib_bytes: bytes = b"lib-binary",
    include_optional: bool = False,
) -> tuple[Path, bytes]:
    built = tmp_path / "built"
    built.mkdir(exist_ok=True)
    host = built / release_build.host_name("linux")
    lib = built / release_build.library_name("linux")
    cards = built / "data" / "card-store.tsv"
    audio_file = built / "data" / "audio" / "a.m4a"
    cards.parent.mkdir(parents=True, exist_ok=True)
    audio_file.parent.mkdir(parents=True, exist_ok=True)
    host.write_bytes(host_bytes)
    lib.write_bytes(lib_bytes)
    cards.write_bytes(b"cards-data")
    audio_file.write_bytes(b"audio-data")

    entries = [
        FileEntry(
            release_build.library_name("linux"),
            hashlib.sha256(lib_bytes).hexdigest(),
            len(lib_bytes),
        ),
        FileEntry(
            "data/audio/a.m4a",
            hashlib.sha256(b"audio-data").hexdigest(),
            len(b"audio-data"),
        ),
        FileEntry(
            "data/card-store.tsv",
            hashlib.sha256(b"cards-data").hexdigest(),
            len(b"cards-data"),
        ),
    ]
    if include_optional:
        opt = built / "data" / "cards-ja.bin"
        opt.write_bytes(b"ja-cards")
        entries.append(
            FileEntry(
                "data/cards-ja.bin",
                hashlib.sha256(b"ja-cards").hexdigest(),
                len(b"ja-cards"),
                group="cards-ja",
            )
        )

    m = manifest.build(
        serial=7,
        sha=COMMIT,
        built_at="2026-12-06T12:00:00Z",
        platform="linux-x64",
        interface=(3, 1),
        save_format=16,
        files=entries,
        bad=[],
    )
    return built, manifest.to_bytes(m)


def test_pack_linux_layout_and_determinism(tmp_path: Path) -> None:
    built, manifest_bytes = _make_built(tmp_path, include_optional=True)

    pkg1 = pack_linux.pack(
        COMMIT, built, manifest_bytes, SIGNATURE, out_dir=tmp_path / "out1"
    )
    pkg2 = pack_linux.pack(
        COMMIT, built, manifest_bytes, SIGNATURE, out_dir=tmp_path / "out2"
    )

    assert pkg1.installer.name == f"vellum-{COMMIT}-linux-x64.tar.gz"
    assert pkg1.installer.read_bytes() == pkg2.installer.read_bytes()

    expected_files = (
        "vellum/seed/data/audio/a.m4a",
        "vellum/seed/data/card-store.tsv",
        "vellum/seed/libvellum_game.so",
        "vellum/seed/manifest.json",
        "vellum/seed/manifest.sig",
        "vellum/vellum_desktop",
    )
    assert pkg1.files == expected_files

    with tarfile.open(pkg1.installer, "r:gz") as tar:
        members = {m.name: m for m in tar.getmembers() if m.isfile()}
        assert tuple(sorted(members)) == expected_files
        assert members["vellum/vellum_desktop"].mode & 0o777 == 0o755
        assert members["vellum/seed/libvellum_game.so"].mode & 0o777 == 0o755
        assert members["vellum/seed/manifest.json"].mode & 0o777 == 0o644
        assert tar.extractfile("vellum/seed/manifest.json").read() == manifest_bytes  # type: ignore[union-attr]
        assert tar.extractfile("vellum/seed/manifest.sig").read() == SIGNATURE  # type: ignore[union-attr]


def test_pack_linux_rejects_bad_inputs(tmp_path: Path) -> None:
    built, manifest_bytes = _make_built(tmp_path)

    with pytest.raises(pack_linux.PackError):
        pack_linux.pack("not-a-sha", built, manifest_bytes, SIGNATURE)

    with pytest.raises(pack_linux.PackError):
        pack_linux.pack("c" * 40, built, manifest_bytes, SIGNATURE)

    (built / release_build.library_name("linux")).unlink()
    with pytest.raises(pack_linux.PackError):
        pack_linux.pack(COMMIT, built, manifest_bytes, SIGNATURE)


def test_validate_archive_rejects_non_executable_host(tmp_path: Path) -> None:
    archive = tmp_path / "bad.tar.gz"
    with tarfile.open(archive, "w:gz") as tar:
        pack_linux._add_dir(tar, "vellum")
        pack_linux._add_bytes(tar, "vellum/vellum_desktop", b"host", 0o644)
    with pytest.raises(pack_linux.PackError, match="not executable"):
        pack_linux.validate_archive(archive, {"vellum/vellum_desktop"})
