import os
import re
import subprocess
import tomllib
from pathlib import Path
from typing import Any

from beryl_tools import cloud_pack

REPO: Path = Path(__file__).resolve().parents[2]

CHECKS: str = """
[product.rust-tests]
build = "cargo nextest run --no-run --locked {packages}"
exclude = ["slow_crate"]
dir = "engine"
outputs = ["engine/target"]

[product.lints]
build = "cargo clippy"
outputs = ["engine/target/clippy"]

[product.ignite-tests]
build = "cargo test --no-run"
dir = "ignite"
outputs = ["ignite/target"]

[product.app]
build = "cargo build"
dir = "client"
outputs = ["client/target"]

[product.python-env]
build = "uv sync"
outputs = ["tools/.venv"]

[product.mac-only]
build = "cargo build -p mac"
dir = "engine"
outputs = ["engine/target"]

[product.skipped-only]
build = "cargo build -p skipped"
dir = "engine"
outputs = ["engine/target"]

[family.rust]
platforms = "any"
needs = ["rust-tests", "python-env"]

[family.clippy]
platforms = ["macos", "linux"]
needs = ["lints"]

[family.ignite]
platforms = "any"
needs = ["ignite-tests"]

[family.client-test]
platforms = ["macos", "linux"]
needs = ["app"]

[family.mac]
platforms = ["macos", "windows"]
needs = ["mac-only"]

[family.skipped]
platforms = "any"
needs = ["skipped-only"]

[family.commit]
platforms = "any"
"""


def test_builds_are_the_linux_target_products_of_families_the_cloud_runs() -> None:
    declared = tomllib.loads(CHECKS)
    skips = {"skipped": "too slow in a container", "client-test": "deferred"}
    got = cloud_pack.builds(declared["product"], declared["family"], skips)
    assert got == [
        cloud_pack.Build("ignite-tests", "ignite", ["cargo", "test", "--no-run"]),
        cloud_pack.Build("lints", ".", ["cargo", "clippy"]),
        cloud_pack.Build(
            "rust-tests",
            "engine",
            ["cargo", "nextest", "run", "--no-run", "--locked"]
            + ["--workspace", "--exclude", "slow_crate"],
        ),
    ]


def test_declared_builds_cover_the_engine_tests() -> None:
    names = [b.product for b in cloud_pack.declared_builds(REPO)]
    assert "rust-tests" in names and "ignite-tests" in names
    assert "client" not in names


def git(root: Path, *args: str) -> None:
    subprocess.run(["git", *args], cwd=root, check=True, capture_output=True)


def test_times_list_tracked_files_and_directories_but_not_targets(
    tmp_path: Path,
) -> None:
    root = tmp_path / "repo"
    (root / "engine/cards/set").mkdir(parents=True)
    (root / "engine/target/debug").mkdir(parents=True)
    (root / "engine/cards/set/card.rs").write_text("card")
    (root / "engine/Cargo.toml").write_text("[workspace]")
    (root / "engine/target/debug/out").write_text("built")
    (root / "notes.txt").write_text("untracked")
    git(root, "init", "-q")
    git(root, "add", "engine/cards", "engine/Cargo.toml")
    os.utime(root / "engine/cards/set", ns=(1, 1_700_000_000_123_456_789))

    got = dict(cloud_pack.times(root))
    assert list(got) == sorted(got)
    assert set(got) == {
        "engine",
        "engine/Cargo.toml",
        "engine/cards",
        "engine/cards/set",
        "engine/cards/set/card.rs",
    }
    assert got["engine/cards/set"] == 1_700_000_000_123_456_789
    assert got["engine/Cargo.toml"] == (root / "engine/Cargo.toml").stat().st_mtime_ns


def test_cargo_environment_matches_the_container_config() -> None:
    """The pack must be built with the profile settings a container's Cargo config holds, or
    every fingerprint differs and the container rebuilds everything."""
    text = (REPO / "tools/cloud/setup.sh").read_text()
    block = re.search(r"CARGO_SETTINGS='(.*?)'", text, re.S)
    assert block is not None
    config = tomllib.loads(block.group(1))
    expected: dict[str, str] = {}

    def walk(table: dict[str, Any], prefix: str) -> None:
        for key, value in table.items():
            name = f"{prefix}_{key.upper().replace('-', '_')}"
            if isinstance(value, dict):
                walk(value, name)
            else:
                expected[name] = value

    walk(config, "CARGO")
    assert cloud_pack.CARGO_ENV == expected


def test_builds_run_as_batch_class_runs() -> None:
    assert cloud_pack.batch(["cargo", "build"]) == [
        "ignite", "run", "--class", "batch", "--", "cargo", "build",
    ]  # fmt: skip


def test_setup_downloads_the_name_the_producer_uploads() -> None:
    """`fetch_ignite` in setup.sh asks the mirror for the artifact `ignite_name` names, and
    the hub keeps only the newest of them."""
    assert cloud_pack.ignite_name("abc") == "ignite-linux-abc.tar.zst"
    setup = (REPO / "tools/cloud/setup.sh").read_text()
    assert 'fetch_mirrored "ignite-linux-$commit.tar.zst"' in setup
    config = tomllib.loads((REPO / "ignite.toml").read_text())
    assert config["hub"]["artifact_keep"]["ignite-linux"] == 2
