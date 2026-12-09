import subprocess
import sys
from pathlib import Path

import pytest

from vellum_tools import oracle_pack


def make_repo(root: Path, pin: str, build: str, harness: str) -> Path:
    (root / "tools/oracles").mkdir(parents=True)
    (root / "tools/src/vellum_tools").mkdir(parents=True)
    (root / oracle_pack.ORACLES).write_text(
        f'X = Oracle(\n    commit="{pin * 40}",\n    build=({build}),\n)\n'
    )
    (root / "tools/oracles/H.java").write_text(harness)
    return root


def test_key_follows_pins_and_build_arguments_but_not_harnesses(tmp_path: Path) -> None:
    build = '"-pl", "Mage.Tests", "install"'
    a = oracle_pack.key(make_repo(tmp_path / "a", "a", build, "class H {}"))
    assert len(a) == oracle_pack.KEY_LENGTH
    # Each oracle run compiles the harnesses, so the archive does not change with them.
    assert a == oracle_pack.key(
        make_repo(tmp_path / "b", "a", build, "class H { int x; }")
    )
    assert a != oracle_pack.key(make_repo(tmp_path / "c", "b", build, "class H {}"))
    other = '"-pl", "Mage.Tests", "-am", "install"'
    assert a != oracle_pack.key(make_repo(tmp_path / "d", "a", other, "class H {}"))


def test_the_key_reads_the_real_pins() -> None:
    assert len(oracle_pack.key()) == oracle_pack.KEY_LENGTH


def test_the_artifacts_address_comes_from_the_hub_settings(tmp_path: Path) -> None:
    (tmp_path / "ignite.toml").write_text(
        '[hub]\nurl = "http://x"\nproject = "by"\npublic_url = "https://h.example/"\n'
    )
    assert oracle_pack.artifacts_url(tmp_path) == "https://h.example/by/api/artifacts"
    (tmp_path / "ignite.toml").write_text('[hub]\nproject = "by"\n')
    assert oracle_pack.artifacts_url(tmp_path) is None


def test_a_linux_machine_unpacks_the_archive_for_its_key(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    repo = make_repo(tmp_path / "repo", "a", '"-q"', "class H {}")
    built = tmp_path / "built"
    (built / "xmage").mkdir(parents=True)
    (built / "xmage.built").write_text("stamp\n")
    served = tmp_path / "served"
    served.mkdir()
    archive = served / oracle_pack.archive_name(repo)
    subprocess.run(
        [
            "tar",
            "--use-compress-program",
            "zstd",
            "-cf",
            str(archive),
            "-C",
            str(built),
            ".",
        ],
        check=True,
    )
    cache = tmp_path / "cache"
    monkeypatch.setattr(sys, "platform", "darwin")
    assert not oracle_pack.fetch_prebuilt(cache, repo, f"file://{served}")
    monkeypatch.setattr(sys, "platform", "linux")
    assert oracle_pack.fetch_prebuilt(cache, repo, f"file://{served}")
    assert (cache / "xmage.built").read_text() == "stamp\n"
    assert (cache / f".oracles-{oracle_pack.key(repo)}").is_file()
    assert not list(cache.glob(".*.part"))
    archive.unlink()
    assert not oracle_pack.fetch_prebuilt(tmp_path / "empty", repo, f"file://{served}")
