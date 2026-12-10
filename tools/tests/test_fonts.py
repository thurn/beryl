"""Tests for `vellum_tools.fonts` using local file:// URLs."""

from __future__ import annotations

import hashlib
import json
from pathlib import Path

import pytest

from vellum_tools import fonts, paths


def _write_manifest(
    tmp_path: Path, payload: bytes, sha256: str | None = None
) -> tuple[Path, Path]:
    source = tmp_path / "upstream" / "Sample-VF.otf"
    source.parent.mkdir(parents=True, exist_ok=True)
    source.write_bytes(payload)
    digest = sha256 if sha256 is not None else hashlib.sha256(payload).hexdigest()
    manifest = tmp_path / "fonts.json"
    manifest.write_text(
        json.dumps(
            {
                "groups": {
                    "ja": {
                        "update_group": "font-ja",
                        "files": [
                            {
                                "name": "Sample-VF.otf",
                                "url": source.as_uri(),
                                "sha256": digest,
                            }
                        ],
                    }
                }
            }
        ),
        encoding="utf-8",
    )
    return source, manifest


def test_install_group_downloads_verifies_and_copies(tmp_path: Path) -> None:
    payload = b"OTTO-sample-font-bytes"
    source, manifest = _write_manifest(tmp_path, payload)
    cache = tmp_path / "cache"
    target = tmp_path / "data-fonts"

    installed = fonts.install_group(
        "ja",
        manifest_path=manifest,
        target_root=target,
        cache_root=cache,
    )

    expected_target = target / "ja" / "Sample-VF.otf"
    expected_cache = cache / "ja" / "Sample-VF.otf"
    assert installed == [expected_target]
    assert expected_cache.read_bytes() == payload
    assert expected_target.read_bytes() == payload

    # Once cached with a matching SHA-256, removing the upstream file still succeeds from cache.
    source.unlink()
    expected_target.unlink()
    reinstalled = fonts.install_group(
        "ja",
        manifest_path=manifest,
        target_root=target,
        cache_root=cache,
    )
    assert reinstalled == [expected_target]
    assert expected_target.read_bytes() == payload


def test_install_group_rejects_sha256_mismatch(tmp_path: Path) -> None:
    payload = b"OTTO-sample-font-bytes"
    _, manifest = _write_manifest(tmp_path, payload, sha256="0" * 64)
    cache = tmp_path / "cache"
    target = tmp_path / "data-fonts"

    with pytest.raises(ValueError, match="SHA-256 mismatch"):
        fonts.install_group(
            "ja",
            manifest_path=manifest,
            target_root=target,
            cache_root=cache,
        )

    assert not (cache / "ja" / "Sample-VF.otf").exists()
    assert not (target / "ja" / "Sample-VF.otf").exists()


def test_install_group_keeps_previous_file_if_staged_copy_is_truncated(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    payload = b"OTTO-sample-font-bytes"
    _, manifest = _write_manifest(tmp_path, payload)
    target = tmp_path / "data-fonts"
    installed = target / "ja" / "Sample-VF.otf"
    installed.parent.mkdir(parents=True)
    installed.write_bytes(b"previous install")

    def copy_short(source: Path, staged: Path) -> None:
        staged.write_bytes(source.read_bytes()[:-1])

    monkeypatch.setattr("shutil.copyfile", copy_short)
    with pytest.raises(ValueError, match="SHA-256 mismatch"):
        fonts.install_group(
            "ja",
            manifest_path=manifest,
            target_root=target,
            cache_root=tmp_path / "cache",
        )
    assert list(installed.parent.iterdir()) == [installed]
    assert installed.read_bytes() == b"previous install"


def test_install_group_rejects_unknown_group(tmp_path: Path) -> None:
    _, manifest = _write_manifest(tmp_path, b"font")
    with pytest.raises(KeyError, match="unknown font group"):
        fonts.install_group(
            "zz",
            manifest_path=manifest,
            target_root=tmp_path / "target",
            cache_root=tmp_path / "cache",
        )


def test_cloud_setup_runs_the_font_step_and_tolerates_failure() -> None:
    """`tools/cloud/setup.sh` downloads the `ja` pack with the code `vl fonts ja` runs, and a
    failed download must not fail the step, so one network failure keeps the session."""
    text = (paths.REPO / "tools/cloud/setup.sh").read_text(encoding="utf-8")
    assert 'step "fonts" ' in text
    body = text.split("fetch_fonts() {", 1)[1].split("\n}\n", 1)[0]
    assert "vl fonts ja" in body
    assert "return 1" not in body
