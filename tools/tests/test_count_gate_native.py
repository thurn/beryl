"""The count gate on a Linux host, with no VM, and its relative mode."""

import argparse
import json
import subprocess
import tomllib
from pathlib import Path

import pytest

from vellum_tools import (
    bench,
    calibration,
    cloud_count_setup,
    count_gate,
    count_relative,
)
from vellum_tools.ignite import rest

GATE = count_gate.Gate("lucca_counts::decide::*", 0, 1.0)


@pytest.fixture
def native(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(bench.vm_host, "NATIVE", True)


def summary(benchmark: str, instructions: int) -> str:
    module, _, id_ = benchmark.rpartition("::")
    metrics = {"Ir": {"values": {"new": instructions}}}
    profile = {"tool": "Callgrind", "data": {"total": {"metrics": metrics}}}
    return json.dumps({"module_path": module, "id": id_, "profiles": [profile]})


def run_output(rollout: int) -> str:
    return "\n".join(
        [
            summary("lucca_counts::decide::pairing::deck_a_deck_a", rollout),
            json.dumps({"pairing": "deck-a--deck-a", "steps": 100}),
        ]
    )


def counts(out: str) -> count_relative.Counts:
    found = count_relative.read_counts(out, GATE.benchmark)
    assert isinstance(found, count_relative.Counts)
    return found


def test_a_linux_host_runs_the_guest_script_in_a_local_shell_from_the_checkout(
    native: None, tmp_path: Path
) -> None:
    command = bench.vm_command("pwd", workdir=str(tmp_path))
    assert command[:2] == ["bash", "-c"]
    assert command[2].startswith(f"cd {tmp_path}\n")
    assert bench.vm_ensure() == 0
    # With no VM to blame, a failed script's code is the count's own.
    assert bench.vm_host.vm_failed(255, bench.VM) == 255


def test_lima_builds_with_one_job(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(bench.vm_host, "NATIVE", False)
    monkeypatch.setattr(bench.system, "WINDOWS", False)
    script = bench.count_script("", ["cargo", "bench"], "gate", "/repo", [])
    assert "CARGO_BUILD_JOBS=1\n" in script


def test_a_linux_host_builds_with_the_ignite_grant(
    native: None, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setenv("IGNITE_CORES", "4")
    assert bench.count_jobs() == 4
    script = bench.count_script("", ["cargo", "bench"], "gate", "/repo", [])
    assert "CARGO_BUILD_JOBS=4" in script


def test_provisioning_needs_no_sudo_as_root_and_keeps_a_rustup_on_the_path() -> None:
    script = bench.provision_script("1.98.1", "0.20.0")
    assert 'if [ "$(id -u)" = 0 ]; then sudo=; fi' in script
    assert "$sudo apt-get" in script and "\n  sudo apt-get" not in script
    assert "! command -v rustup" in script
    assert 'if [ -f "$HOME/.cargo/env" ]; then . "$HOME/.cargo/env"; fi' in script


def test_a_vm_counts_no_other_checkout(tmp_path: Path) -> None:
    if bench.vm_host.NATIVE:
        pytest.skip("a Linux host counts any checkout")
    assert bench.run_count(["cargo", "bench"], "gate", root=tmp_path) == (2, "")


def test_relative_mode_runs_only_on_a_linux_host(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setattr(bench.vm_host, "NATIVE", False)
    assert count_relative.relative_gate("HEAD") == 2


def test_a_small_rise_passes_and_reports_both_counts() -> None:
    before = counts(run_output(1_000_000))
    after = counts(run_output(1_004_000))
    ok, lines = count_relative.judge_relative(GATE, before, after)
    assert ok
    assert "1,000,000 instructions before, 1,004,000 after, +0.400%" in lines[0]
    assert "deck-a: 10,000 instructions per step before, 10,040 after" in lines[1]


def test_a_rise_past_the_tolerance_fails() -> None:
    before = counts(run_output(1_000_000))
    ok, lines = count_relative.judge_relative(
        GATE, before, counts(run_output(1_010_001))
    )
    assert not ok and "over the 1.0% tolerance" in lines[0]


def test_a_side_with_no_count_says_what_is_missing() -> None:
    assert "no count" in str(count_relative.read_counts("", GATE.benchmark))


def gate_args(*args: str) -> argparse.Namespace:
    parser = argparse.ArgumentParser()
    count_gate.register(parser.add_subparsers())
    return parser.parse_args(["count-gate", *args])


def test_relative_defaults_to_where_the_work_started(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    calls: list[str | None] = []
    monkeypatch.setattr(
        count_relative, "relative_gate", lambda base: calls.append(base) or 0
    )
    assert count_gate.count_gate(gate_args("--relative")) == 0
    assert count_gate.count_gate(gate_args("--relative", "abc123")) == 0
    assert calls == [None, "abc123"]


def no_calibration(_root: Path) -> count_gate.CalibratedGate:
    raise count_gate.calibration.SetupError("no calibration for verifier cloud-x")


def test_an_uncalibrated_linux_host_compares_with_where_the_work_started(
    native: None, monkeypatch: pytest.MonkeyPatch
) -> None:
    calls: list[str | None] = []
    monkeypatch.setattr(count_gate, "load_gate", no_calibration)
    monkeypatch.setattr(
        count_relative, "relative_gate", lambda base: calls.append(base) or 1
    )
    assert count_gate.count_gate(gate_args()) == 1
    assert calls == [None]
    # Ignite's counts family needs the calibrated verdict, so it gets no stand-in.
    assert (
        count_gate.count_gate(gate_args("--measure", "m.json")) == count_gate.CANNOT_RUN
    )
    assert len(calls) == 1


def test_an_uncalibrated_vm_reports_that_it_cannot_run(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setattr(bench.vm_host, "NATIVE", False)
    monkeypatch.setattr(count_gate, "load_gate", no_calibration)
    assert count_gate.count_gate(gate_args()) == count_gate.CANNOT_RUN


def git(repo: Path, *args: str) -> str:
    return subprocess.run(
        ["git", "-C", str(repo), *args], capture_output=True, text=True, check=True
    ).stdout.strip()


def test_the_work_starts_where_the_branch_meets_the_landing_branch(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    git(tmp_path, "init", "-q")
    commit = [
        "-c",
        "user.name=t",
        "-c",
        "user.email=t@t",
        "commit",
        "-q",
        "--allow-empty",
    ]
    git(tmp_path, *commit, "-m", "start")
    start = git(tmp_path, "rev-parse", "HEAD")
    git(tmp_path, *commit, "-m", "work")
    monkeypatch.setattr(count_relative.paths, "REPO", tmp_path)
    assert count_relative.started_from() is None
    git(tmp_path, "update-ref", "refs/remotes/origin/master", start)
    assert count_relative.started_from() == start


SHARED_GATE = """
fixture = "test-decks/v1"
benchmark = "lucca_counts::decide::*"
tolerance_percent = 1.0
[profile.cygnus]
revision = "ffffffffffffffffffffffffffffffffffffffff"
fixture = "test-decks/v1"
runtime = { backend = "wsl", guest = "ubuntu 24.04", rustc = "1" }
limits = { instructions = 100 }
[profile.cygnus.sharers.cloud]
valgrind = "1:3.22.0-0ubuntu3"
"""

CLOUD_RUNTIME = {
    "backend": "native",
    "guest": "ubuntu 24.04",
    "rustc": "1",
    "dpkg:valgrind": "1:3.22.0-0ubuntu3",
}


def test_a_cloud_container_judges_against_the_profile_it_shares(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    gate = tmp_path / count_gate.GATE_FILE
    gate.parent.mkdir(parents=True)
    gate.write_text(SHARED_GATE)
    monkeypatch.setattr(count_gate, "observe_runtime", lambda root: CLOUD_RUNTIME)

    # Ignite names a container's pseudo-machine `cloud-<session>`.
    monkeypatch.setenv("IGNITE_MACHINE", "cloud-cse_1")
    setup = count_gate.load_gate(tmp_path)
    assert setup.rollout.instructions == 100
    assert (setup.profile.verifier, setup.profile.sharer) == ("cygnus", "cloud")

    # A command run by hand in a container has only `CLAUDE_CODE_REMOTE`.
    monkeypatch.delenv("IGNITE_MACHINE")
    monkeypatch.setenv("IGNITE_HOME", str(tmp_path / "no-registration"))
    monkeypatch.setenv("CLAUDE_CODE_REMOTE", "true")
    assert count_gate.load_gate(tmp_path).profile.sharer == "cloud"

    # An Ubuntu update to a shared package leaves the container without a calibration.
    updated = {**CLOUD_RUNTIME, "dpkg:valgrind": "1:3.22.0-0ubuntu4"}
    monkeypatch.setattr(count_gate, "observe_runtime", lambda root: updated)
    with pytest.raises(
        count_gate.calibration.SetupError,
        match=r"cloud \(sharing cygnus's\).*dpkg:valgrind",
    ):
        count_gate.load_gate(tmp_path)
    monkeypatch.setattr(count_gate.paths, "REPO", tmp_path)
    assert (
        count_gate.count_gate(gate_args("--measure", "unused")) == count_gate.CANNOT_RUN
    )

    # The tools must still match the owner's, other than how the guest is reached.
    other = {**CLOUD_RUNTIME, "guest": "ubuntu 26.04"}
    monkeypatch.setattr(count_gate, "observe_runtime", lambda root: other)
    with pytest.raises(count_gate.calibration.SetupError, match="guest"):
        count_gate.load_gate(tmp_path)

    # The owner itself is judged on its tools alone, whatever packages its guest reports.
    monkeypatch.setenv("IGNITE_MACHINE", "cygnus")
    owner = {**CLOUD_RUNTIME, "backend": "wsl", "dpkg:valgrind": "1:3.22.0-0ubuntu1"}
    monkeypatch.setattr(count_gate, "observe_runtime", lambda root: owner)
    setup = count_gate.load_gate(tmp_path)
    assert (setup.profile.verifier, setup.profile.sharer) == ("cygnus", None)


def test_the_checked_in_cloud_sharer_names_every_probed_package() -> None:
    data = tomllib.loads((bench.paths.REPO / count_gate.GATE_FILE).read_text())
    shared = [
        found["sharers"]["cloud"]
        for found in data["profile"].values()
        if "cloud" in found.get("sharers", {})
    ]
    assert len(shared) == 1
    assert set(shared[0]) == set(count_gate.PROBED_PACKAGES)
    debian = [
        found["sharers"]["cloud:debian 13"]
        for found in data["profile"].values()
        if "cloud:debian 13" in found.get("sharers", {})
    ]
    assert len(debian) == 1
    assert set(debian[0]) - {"runtime"} == set(count_gate.PROBED_PACKAGES)
    assert debian[0]["runtime"]["guest"] == "debian 13"
    assert debian[0]["runtime"]["valgrind"].startswith("valgrind-")


@pytest.fixture
def cloud_profile(monkeypatch: pytest.MonkeyPatch) -> calibration.Profile:
    gate = tomllib.loads((bench.paths.REPO / count_gate.GATE_FILE).read_text())
    monkeypatch.setenv("IGNITE_MACHINE", "cloud-test")
    monkeypatch.setattr(cloud_count_setup.platform, "machine", lambda: "x86_64")
    monkeypatch.setattr(
        cloud_count_setup.platform,
        "freedesktop_os_release",
        lambda: {"ID": "ubuntu", "VERSION_ID": "24.04"},
    )
    return calibration.registered(gate["profile"], gate["fixture"])


def test_codex_refuses_an_unsupported_image_before_reading_packages(
    tmp_path: Path, cloud_profile: calibration.Profile, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(
        cloud_count_setup.platform,
        "freedesktop_os_release",
        lambda: {"ID": "alpine", "VERSION_ID": "3.20"},
    )
    packages: list[str] = []
    monkeypatch.setattr(cloud_count_setup, "installed_version", packages.append)
    with pytest.raises(calibration.SetupError, match="alpine 3.20.*ubuntu 24.04"):
        cloud_count_setup.provision(tmp_path, cloud_profile)
    assert packages == []


def test_codex_accepts_debian_13_with_pinned_valgrind(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    gate = tomllib.loads((bench.paths.REPO / count_gate.GATE_FILE).read_text())
    monkeypatch.setenv("IGNITE_MACHINE", "cloud-test")
    monkeypatch.setenv("VELLUM_CODEX_HOME", str(tmp_path))
    monkeypatch.setenv("CARGO_HOME", str(tmp_path))
    monkeypatch.setattr(calibration.sys, "platform", "linux")
    monkeypatch.setattr(
        calibration.platform,
        "freedesktop_os_release",
        lambda: {"ID": "debian", "VERSION_ID": "13"},
    )
    monkeypatch.setattr(
        cloud_count_setup.platform,
        "freedesktop_os_release",
        lambda: {"ID": "debian", "VERSION_ID": "13"},
    )
    monkeypatch.setattr(cloud_count_setup.platform, "machine", lambda: "x86_64")
    profile = calibration.registered(gate["profile"], gate["fixture"])
    assert profile.packages == {"valgrind": "1:3.24.0-3"}
    assert profile.sharer_runtime == {
        "guest": "debian 13",
        "valgrind": "valgrind-3.24.0",
    }

    (tmp_path / "valgrind").mkdir()
    (tmp_path / "valgrind/version").write_text("1:3.24.0-3\n")
    (tmp_path / "engine").mkdir()
    (tmp_path / "engine/Cargo.lock").write_text(
        '[[package]]\nname = "gungraun"\nversion = "0.99.1"\n'
        '[[package]]\nname = "gungraun-runner"\nversion = "0.99.1"\n'
    )
    (tmp_path / "rust-toolchain.toml").write_text('[toolchain]\nchannel = "1.99.1"\n')
    monkeypatch.setattr(
        bench,
        "output",
        lambda *args: (
            ""
            if args[0] == "dpkg-query"
            else (
                "x86_64-unknown-linux-musl\n"
                if args[0] == "rustup"
                else "gungraun-runner 0.99.1\n"
            )
        ),
    )
    monkeypatch.setattr(
        cloud_count_setup.shutil,
        "which",
        lambda _: str(tmp_path / "bin/gungraun-runner"),
    )
    cloud_count_setup.provision(tmp_path, profile)

    live = {
        "backend": "native",
        "guest": "debian 13",
        "arch": "x86_64",
        "valgrind": "valgrind-3.24.0",
        "rustc": profile.runtime["rustc"],
        "gungraun": profile.runtime["gungraun"],
        "dpkg:valgrind": "1:3.24.0-3",
    }
    calibration.require_runtime(profile, live)

    with pytest.raises(calibration.SetupError, match="dpkg:valgrind"):
        calibration.require_runtime(profile, {**live, "dpkg:valgrind": "1:3.24.0-4"})


def test_codex_installs_the_locked_tools_only_when_missing(
    tmp_path: Path, cloud_profile: calibration.Profile, monkeypatch: pytest.MonkeyPatch
) -> None:
    pins = cloud_profile.packages
    assert pins is not None
    installed = {**pins, "valgrind": ""}
    runner = tmp_path / "bin/gungraun-runner"
    commands: list[list[str]] = []
    installed_targets = ""
    monkeypatch.setenv("CARGO_HOME", str(tmp_path))
    monkeypatch.setattr(cloud_count_setup, "installed_version", installed.__getitem__)
    monkeypatch.setattr(cloud_count_setup.shutil, "which", lambda _: None)
    monkeypatch.setattr(cloud_count_setup.os, "geteuid", lambda: 0, raising=False)
    monkeypatch.setattr(cloud_count_setup.os, "access", lambda *_: True)
    monkeypatch.setattr(subprocess, "run", lambda argv, **_: commands.append(argv))
    monkeypatch.setattr(
        bench,
        "output",
        lambda *args: (
            installed_targets if args[0] == "rustup" else "gungraun-runner 0.99.1\n"
        ),
    )
    (tmp_path / "engine").mkdir()
    (tmp_path / "engine/Cargo.lock").write_text(
        '[[package]]\nname = "gungraun"\nversion = "0.99.1"\n'
        '[[package]]\nname = "gungraun-runner"\nversion = "0.99.1"\n'
    )
    (tmp_path / "rust-toolchain.toml").write_text('[toolchain]\nchannel = "1.99.1"\n')

    cloud_count_setup.provision(tmp_path, cloud_profile)
    helper = cloud_count_setup.PACKAGE_INSTALLER
    assert commands[:2] == [
        [helper, "update"],
        [helper, "install", *(f"{p}={v}" for p, v in pins.items())],
    ]
    assert commands[2] == [
        "rustup",
        "target",
        "add",
        "--toolchain",
        "1.99.1",
        "x86_64-unknown-linux-musl",
    ]
    assert commands[3] == [
        "cargo",
        "+1.99.1",
        "install",
        "--locked",
        "--force",
        "--root",
        str(tmp_path),
        "--version",
        "=0.99.1",
        "gungraun-runner",
    ]

    commands.clear()
    installed.update(pins)
    installed_targets = "x86_64-unknown-linux-gnu\nx86_64-unknown-linux-musl\n"
    monkeypatch.setattr(cloud_count_setup.shutil, "which", lambda _: str(runner))
    cloud_count_setup.provision(tmp_path, cloud_profile)
    assert commands == []

    installed["valgrind"] += ".1"
    with pytest.raises(
        calibration.SetupError, match="incompatible calibration for valgrind"
    ):
        cloud_count_setup.provision(tmp_path, cloud_profile)
    assert commands == []
