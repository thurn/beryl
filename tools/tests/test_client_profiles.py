"""Exercise the native Cargo profiles across a separate workspace's path dependencies."""

import os
import shutil
import subprocess
import tomllib
from pathlib import Path

import pytest

from vellum_tools.client import cli, paths


def crate(root: Path, name: str, dependencies: dict[str, Path], source: str) -> Path:
    directory = root / "crates" / name
    (directory / "src").mkdir(parents=True)
    lines = ["[package]", f'name = "{name}"', 'version = "0.1.0"', "[dependencies]"]
    lines.extend(
        f'{key} = {{ path = "{value.as_posix()}" }}'
        for key, value in dependencies.items()
    )
    (directory / "Cargo.toml").write_text("\n".join(lines) + "\n")
    (directory / "src" / "lib.rs").write_text(source)
    return directory


@pytest.mark.parametrize("nextest", [False, True])
def test_cargo_test_selects_packages_and_either_name_filter(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, nextest: bool
) -> None:
    nextest_path = shutil.which("cargo-nextest") if nextest else None
    if nextest and nextest_path is None:
        pytest.skip("cargo-nextest is not installed")
    monkeypatch.setattr(cli.shutil, "which", lambda _name: nextest_path)
    monkeypatch.setattr(cli, "record", lambda: 0)
    monkeypatch.setattr(paths, "WORKSPACE", tmp_path)
    monkeypatch.setenv("CARGO_TARGET_DIR", str(tmp_path / "target"))
    (tmp_path / "Cargo.toml").write_text(
        '[workspace]\nresolver = "3"\nmembers = ["crates/*"]\n'
    )
    selected = """
        #[test]
        fn pose_one() { std::fs::write("pose-ran", "").unwrap(); }
        #[test]
        fn turn_two() { std::fs::write("turn-ran", "").unwrap(); }
        #[test]
        fn other() { panic!("name filter leaked"); }
    """
    host = crate(tmp_path, "vellum_host", {}, selected)
    space = crate(tmp_path, "kit_space", {}, selected)
    crate(
        tmp_path,
        "ignored",
        {},
        '#[test] fn pose_three() { panic!("package filter leaked"); }\n',
    )

    assert (
        cli.main(["cargo-test", "-p", "vellum_host", "-p", "kit_space", "pose", "turn"])
        == 0
    )
    for directory in (host, space):
        assert (directory / "pose-ran").is_file()
        assert (directory / "turn-ran").is_file()


@pytest.mark.parametrize("profile", ["dev", "test"])
def test_native_profiles_relink_changed_path_dependencies_without_incremental_reuse(
    tmp_path: Path, profile: str
) -> None:
    # Use the real profiles, not a second declaration of their intended settings. This
    # catches Cargo's inheritance and named-package overrides as well as the wildcard.
    manifest = (paths.WORKSPACE.parent / "Cargo.toml").read_text()
    profiles = manifest[manifest.index("[profile.dev]") :]
    main = tmp_path / "main"
    main.mkdir()
    (main / "Cargo.toml").write_text('[workspace]\nmembers = ["crates/*"]\n')
    kernel = crate(main, "vellum_kernel", {}, "pub fn value() -> u32 { 1 }\n")
    rules = crate(
        main,
        "vellum_rules",
        {"vellum_kernel": kernel},
        "pub fn value() -> u32 { vellum_kernel::value() }\n",
    )
    scenario = crate(
        main,
        "vellum_scenario",
        {"vellum_rules": rules},
        "pub fn value() -> u32 { vellum_rules::value() }\n",
    )
    client = crate(
        main,
        "vellum_cli",
        {"vellum_scenario": scenario},
        "pub fn value() -> u32 { vellum_scenario::value() }\n",
    )
    store = crate(main, "vellum_card_store", {}, "pub fn value() -> u32 { 1 }\n")
    native: Path = main / "native"
    scene = crate(
        native,
        "app_client",
        {"vellum_card_store": store},
        "pub fn value() -> u32 { vellum_card_store::value() }\n",
    )
    inspect = crate(
        native, "vellum_inspect", {"vellum_cli": client, "app_client": scene}, ""
    )
    (inspect / "src" / "main.rs").write_text(
        'fn main() { println!("{}", vellum_cli::value() + app_client::value()); }\n'
    )
    (native / "Cargo.toml").write_text(
        '[workspace]\nresolver = "3"\nmembers = ["crates/*"]\n' + profiles
    )
    target: Path = tmp_path / "target"
    env: dict[str, str] = {
        key: value
        for key, value in os.environ.items()
        if key != "CARGO_INCREMENTAL" and not key.startswith("CARGO_PROFILE_")
    }

    def build_and_run() -> str:
        built = subprocess.run(
            [
                "cargo",
                "build",
                "--offline",
                "--workspace",
                "--profile",
                profile,
                "--target-dir",
                str(target),
                # Unpacked debug info is a native Mac setting. The incremental policy
                # can be checked on Windows too, with its supported debug-info format.
                "--config",
                'profile.dev.split-debuginfo="off"',
            ],
            cwd=native,
            env=env,
            capture_output=True,
            text=True,
            check=False,
        )
        assert built.returncode == 0, built.stderr
        binary = (
            target
            / "debug"
            / ("vellum_inspect.exe" if os.name == "nt" else "vellum_inspect")
        )
        return subprocess.check_output([str(binary)], text=True).strip()

    assert build_and_run() == "2"
    incremental = target / "debug" / "incremental"
    caches = {path.name.rsplit("-", 1)[0] for path in incremental.iterdir()}
    # The wildcard keeps the card store non-incremental, while native workspace members
    # keep their caches. Other dependencies may opt into incremental compilation.
    assert "vellum_card_store" not in caches
    assert {"app_client", "vellum_inspect"} <= caches
    # Both non-incremental and incremental dependencies must rebuild and relink after edits.
    (store / "src" / "lib.rs").write_text("pub fn value() -> u32 { 2 }\n")
    (kernel / "src" / "lib.rs").write_text("pub fn value() -> u32 { 20 }\n")
    (rules / "src" / "lib.rs").write_text(
        "pub fn value() -> u32 { vellum_kernel::value() + 3 }\n"
    )
    (scene / "src" / "lib.rs").write_text(
        "pub fn value() -> u32 { vellum_card_store::value() + 4 }\n"
    )
    assert build_and_run() == "29"
    assert "vellum_card_store" not in {
        path.name.rsplit("-", 1)[0] for path in incremental.iterdir()
    }


def test_client_test_profile_keeps_hot_crates_optimized_and_upper_crates_unoptimized() -> (
    None
):
    profiles = tomllib.loads((paths.WORKSPACE.parent / "Cargo.toml").read_text())[
        "profile"
    ]
    assert profiles["test"]["opt-level"] == 1
    assert profiles["test"]["lto"] is False
    for hot in ("app_client", "vellum_inspect"):
        assert profiles["dev"]["package"][hot]["opt-level"] == 2, hot
    upper = profiles["test"]["package"]
    for name in (
        "app_client_tests",
        "game_play_tests",
        "game_probe_tests",
        "game_table_tests",
        "kit_base_tests",
        "kit_probe_tests",
        "vellum_assets",
        "vellum_client",
        "vellum_desktop",
        "vellum_inspect_tests",
        "vellum_record",
        "vellum_telemetry",
        "vellum_update",
    ):
        assert upper[name]["opt-level"] == 0, name
    for kept_optimized in ("vellum_host", "vellum_pictures", "vellum_render"):
        assert kept_optimized not in upper, kept_optimized
    assert profiles["dev"]["build-override"] == {"opt-level": 1, "debug": 0}
    assert profiles["dev"]["package"]["*"]["debug"] == 0
    for core_engine in (
        "vellum_kernel",
        "vellum_rules",
        "vellum_protocol",
        "vellum_session",
        "vellum_search",
    ):
        assert profiles["dev"]["package"][core_engine]["debug"] == "line-tables-only"


def test_build_script_dependencies_share_the_test_profiles_units() -> None:
    # A client crate that a build script uses (`app_client`'s story compiler links `game_probe`)
    # is compiled for the host with `[profile.dev.build-override]` (`debug = 0`) wherever its own
    # package override leaves a setting out, and for the tests with the profile's line tables.
    # The two units then differ, so every edit below `game_probe` compiled the game and kit crates
    # twice. With `debug` named in each such override the host and test units are one.
    manifest = tomllib.loads((paths.WORKSPACE.parent / "Cargo.toml").read_text())
    crates = paths.WORKSPACE / "crates"
    members = {
        directory.name: tomllib.loads((directory / "Cargo.toml").read_text())
        for directory in crates.iterdir()
        if (directory / "Cargo.toml").is_file()
    }
    pending = [
        name
        for package in members.values()
        for name in package.get("build-dependencies", {})
        if name in members
    ]
    host: set[str] = set()
    while pending:
        name = pending.pop()
        if name not in host:
            host.add(name)
            pending.extend(
                d for d in members[name].get("dependencies", {}) if d in members
            )
    assert "game_probe" in host
    profiles = manifest["profile"]
    debug = profiles["dev"]["debug"]
    for name in sorted(host):
        override = profiles["test"]["package"].get(name)
        if override is not None:
            assert override.get("debug") == debug, name
