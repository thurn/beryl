"""The count gate on a Linux host, with no VM, and its relative mode."""

import argparse
import json
import subprocess
import tomllib
from pathlib import Path

import pytest

from beryl_tools import (
    bench,
    calibration,
    cloud_count_guest,
    cloud_count_setup,
    count_gate,
    count_relative,
)
from beryl_tools.ignite import rest

GATE = count_gate.Gate("rollout_counts::cube_rollout::rollouts", 0, 1.0)
BARS = {"surveil": count_gate.FamilyBar("surveil", 1.25)}


@pytest.fixture
def native(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(bench.vm_host, "NATIVE", True)


def summary(benchmark: str, instructions: int) -> str:
    module, _, id_ = benchmark.rpartition("::")
    metrics = {"Ir": {"values": {"new": instructions}}}
    profile = {"tool": "Callgrind", "data": {"total": {"metrics": metrics}}}
    return json.dumps({"module_path": module, "id": id_, "profiles": [profile]})


def run_output(rollout: int, present: int, control: int, skipped: int = 0) -> str:
    return "\n".join(
        [
            summary(GATE.benchmark, rollout),
            summary(count_gate.family_benchmark("present", "surveil"), present),
            summary(count_gate.family_benchmark("control", "surveil"), control),
            json.dumps({"family": "surveil", "paired": 100, "skipped": skipped}),
        ]
    )


def counts(out: str) -> count_relative.Counts:
    found = count_relative.read_counts(out, GATE.benchmark, ["surveil"])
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
    assert count_relative.relative_gate("HEAD", []) == 2


def test_a_small_rise_passes_and_reports_both_counts_and_ratios() -> None:
    before = counts(run_output(1_000_000, 120, 100))
    after = counts(run_output(1_004_000, 124, 100))
    ok, lines = count_relative.judge_relative(GATE, BARS, before, after)
    assert ok
    assert "1,000,000 instructions before, 1,004,000 after, +0.400%" in lines[0]
    assert "ratio 1.240" in lines[1] and "ratio before 1.200" in lines[1]
    assert lines[2] == "verdict surveil: pass"


def test_a_rise_past_the_tolerance_or_a_family_over_its_ratio_fails() -> None:
    before = counts(run_output(1_000_000, 120, 100))
    ok, lines = count_relative.judge_relative(
        GATE, BARS, before, counts(run_output(1_010_001, 120, 100))
    )
    assert not ok and "over the 1.0% tolerance" in lines[0]
    ok, lines = count_relative.judge_relative(
        GATE, BARS, before, counts(run_output(1_000_000, 126, 100))
    )
    assert not ok and lines[-1] == "verdict surveil: fail"


def test_a_side_with_a_count_missing_says_what_is_missing() -> None:
    found = count_relative.read_counts(
        summary(GATE.benchmark, 5), GATE.benchmark, ["surveil"]
    )
    assert isinstance(found, str) and "surveil" in found
    assert "no count" in str(count_relative.read_counts("", GATE.benchmark, []))


def gate_args(*args: str) -> argparse.Namespace:
    parser = argparse.ArgumentParser()
    count_gate.register(parser.add_subparsers())
    return parser.parse_args(["count-gate", *args])


def test_relative_defaults_to_where_the_work_started_and_takes_families(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    calls: list[tuple[str | None, list[str]]] = []
    monkeypatch.setattr(
        count_relative,
        "relative_gate",
        lambda base, fams: calls.append((base, fams)) or 0,
    )
    assert count_gate.count_gate(gate_args("--relative", "--family", "surveil")) == 0
    assert count_gate.count_gate(gate_args("--relative", "abc123")) == 0
    assert calls == [(None, ["surveil"]), ("abc123", [])]
    assert count_gate.count_gate(gate_args("--relative", "--subgame")) == 2


def no_calibration(_root: Path) -> count_gate.CalibratedGate:
    raise count_gate.calibration.SetupError("no calibration for verifier cloud-x")


def test_an_uncalibrated_linux_host_compares_with_where_the_work_started(
    native: None, monkeypatch: pytest.MonkeyPatch
) -> None:
    calls: list[tuple[str | None, list[str]]] = []
    monkeypatch.setattr(count_gate, "load_gate", no_calibration)
    monkeypatch.setattr(
        count_relative,
        "relative_gate",
        lambda base, fams: calls.append((base, fams)) or 1,
    )
    assert count_gate.count_gate(gate_args()) == 1
    assert count_gate.count_gate(gate_args("--family", "surveil")) == 1
    assert calls == [(None, []), (None, ["surveil"])]
    # Ignite's counts family needs the calibrated verdict, so it gets no stand-in.
    assert (
        count_gate.count_gate(gate_args("--measure", "m.json")) == count_gate.CANNOT_RUN
    )
    assert len(calls) == 2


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
fixture = "wu-control/v1"
benchmark = "rollout_counts::cube_rollout::rollouts::corpus"
tolerance_percent = 1.0
[profile.cygnus]
revision = "ffffffffffffffffffffffffffffffffffffffff"
fixture = "wu-control/v1"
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
    family = tmp_path / count_gate.FAMILY_DIR / "blank.toml"
    family.parent.mkdir(parents=True)
    family.write_text(
        "[present-cost]\nratio = 1.25\n[present-cost.limits]\ncygnus = 1.20\n"
    )
    monkeypatch.setattr(count_gate, "observe_runtime", lambda root: CLOUD_RUNTIME)

    # Ignite names a container's pseudo-machine `cloud-<session>`.
    monkeypatch.setenv("IGNITE_MACHINE", "cloud-cse_1")
    setup = count_gate.load_gate(tmp_path)
    assert setup.rollout.instructions == 100
    assert setup.families["blank"].ratio == 1.20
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


def test_cloud_counts_probe_and_measure_in_the_same_guest(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    gate = tmp_path / count_gate.GATE_FILE
    gate.parent.mkdir(parents=True)
    gate.write_text(
        SHARED_GATE.replace(
            'rustc = "1" }',
            'rustc = "1", arch = "x86_64", valgrind = "v", gungraun = "gungraun-runner 0.99.1" }',
        )
    )
    (tmp_path / "rust-toolchain.toml").write_text('[toolchain]\nchannel = "1"\n')
    (tmp_path / "engine/Cargo.lock").write_text(
        '[[package]]\nname = "gungraun"\nversion = "0.99.1"\n'
    )
    monkeypatch.setenv("IGNITE_MACHINE", "cloud-test")
    monkeypatch.setenv("BERYL_CODEX_HOME", str(tmp_path))
    monkeypatch.setattr(count_gate.paths, "REPO", tmp_path)
    monkeypatch.setattr(bench.vm_host, "NATIVE", True)
    monkeypatch.setattr(bench.paths, "worktree_names", list)
    monkeypatch.setattr(cloud_count_guest, "enabled", lambda: True)
    calls: list[Path] = []
    runtime: dict[str, str] = {
        **CLOUD_RUNTIME,
        "arch": "x86_64",
        "valgrind": "v",
        "gungraun": "gungraun-runner 0.99.1",
    }

    def run(
        root: Path,
        channel: str,
        runner: str,
        script: str,
        *,
        workdir: Path,
        capture: bool = True,
        seed_target: str | None = None,
    ) -> subprocess.CompletedProcess[str]:
        assert root == tmp_path
        assert (channel, runner) == ("1", "0.99.1")
        assert capture
        calls.append(workdir)
        if workdir == Path("/"):
            out = "\n".join(f"{key}={value}" for key, value in runtime.items())
        else:
            assert workdir == tmp_path / "engine"
            assert seed_target == "count-gate"
            assert "cargo bench" in script
            out = summary(f"{GATE.benchmark}::corpus", 100)
        return subprocess.CompletedProcess([], 0, out)

    monkeypatch.setattr(cloud_count_guest, "run", run)
    listing = rest.list_counts(tmp_path)
    assert listing[0]["check"] == "counts:rollouts"
    assert listing[0]["digest"] == count_gate.load_gate(tmp_path).profile.digest
    measurement = tmp_path / "measure.json"
    assert count_gate.count_gate(gate_args("--measure", str(measurement))) == 0
    assert json.loads(measurement.read_text())["ok"]
    assert calls == [Path("/"), Path("/"), Path("/"), tmp_path / "engine"]

    runtime["dpkg:valgrind"] += ".1"
    assert "digest" not in rest.list_counts(tmp_path)[0]
    assert (
        count_gate.count_gate(gate_args("--measure", str(measurement)))
        == count_gate.CANNOT_RUN
    )
    assert calls[-2:] == [Path("/"), Path("/")]


def test_count_guest_seeds_a_local_target_and_uses_the_live_source(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    repo = tmp_path / "checkout"
    repo.mkdir()
    target = tmp_path / "targets/count-gate"
    target.mkdir(parents=True)
    toolchain: Path = tmp_path / "toolchain"
    toolchain.mkdir()
    monkeypatch.setenv("HOME", str(tmp_path))
    monkeypatch.setenv("BERYL_CODEX_HOME", str(tmp_path / "setup"))
    monkeypatch.setenv("DOCKER_HOST", "unrelated-daemon")
    monkeypatch.setenv("DOCKER_CONFIG", "/workspace/docker-config")
    monkeypatch.setattr(cloud_count_guest.platform, "machine", lambda: "x86_64")
    monkeypatch.setattr(cloud_count_guest, "docker_endpoint", lambda env: ["docker"])
    monkeypatch.setattr(cloud_count_guest, "image_for", lambda *_: "fixture-image")
    calls: list[list[str]] = []

    def command(
        argv: list[str], *, env: dict[str, str] | None = None, **_: object
    ) -> subprocess.CompletedProcess[str]:
        calls.append(argv)
        if argv[0] == "docker":
            assert env is not None
            assert "DOCKER_HOST" not in env
            assert env["DOCKER_CONFIG"] == "/workspace/docker-config"
            assert env["XDG_CACHE_HOME"] == str(tmp_path / "setup/docker-cache")
            assert env["BUILDX_CONFIG"] == str(tmp_path / "setup/docker-buildx")
            assert env["TMPDIR"] == str(tmp_path / "setup/tmp")
        return subprocess.CompletedProcess(argv, 0, f"{toolchain}\n")

    monkeypatch.setattr(subprocess, "run", command)
    cloud_count_guest.run(
        repo, "1", "2", "cargo bench", workdir=repo / "engine", seed_target="count-gate"
    )
    args = calls[-1]
    assert f"type=bind,source={repo}/engine,target={repo}/engine,readonly" in args
    assert (
        f"type=bind,source={target},target={cloud_count_guest.PACKED_TARGET},readonly"
        in args
    )
    assert (
        cloud_count_guest.seed_script(cloud_count_guest.PACKED_TARGET, str(target))
        in args[-1]
    )
    assert all(f"target={target}" not in arg for arg in args)
    assert "GUNGRAUN_ALLOW_ASLR=yes" in args
    assert args[-1].endswith("cargo bench")


def test_count_guest_seed_script_copies_executables_and_symlinks_libraries(
    tmp_path: Path,
) -> None:
    packed = tmp_path / "packed"
    deps = packed / "release/deps"
    deps.mkdir(parents=True)
    (packed / "release/.fingerprint/pkg").mkdir(parents=True)
    (packed / "release/build/pkg/out").mkdir(parents=True)
    (packed / ".beryl-checkout.bench").write_text("/workspace/beryl\n")
    (packed / "release/.fingerprint/pkg/stamp").write_text("ok")
    (packed / "release/build/pkg/out/gen.rs").write_text("// generated\n")
    (deps / "rollout_counts-abc").write_text("binary")
    (deps / "rollout_counts-abc").chmod(0o755)
    (deps / "rollout_counts-abc.d").write_text("deps")
    (deps / "libberyl.rlib").write_text("rlib")
    (deps / "libberyl.rmeta").write_text("rmeta")
    (deps / "libberyl.so").write_text("so")

    dest = tmp_path / "guest-target"
    marker = tmp_path / "checked"
    script = cloud_count_guest.seed_script(str(packed), str(dest))
    inspect = f"""set -e
{script}
test -f {dest}/.beryl-checkout.bench
test ! -L {dest}/.beryl-checkout.bench
test -f {dest}/release/.fingerprint/pkg/stamp
test -f {dest}/release/build/pkg/out/gen.rs
test -x {dest}/release/deps/rollout_counts-abc
test ! -L {dest}/release/deps/rollout_counts-abc
test -f {dest}/release/deps/rollout_counts-abc.d
test ! -L {dest}/release/deps/rollout_counts-abc.d
test -L {dest}/release/deps/libberyl.rlib
test -L {dest}/release/deps/libberyl.rmeta
test -L {dest}/release/deps/libberyl.so
test "$(readlink {dest}/release/deps/libberyl.rlib)" = "{deps / 'libberyl.rlib'}"
touch {marker}
"""
    subprocess.run(["bash", "-c", inspect], check=True)
    assert marker.exists()
    assert not dest.exists()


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


def test_codex_refuses_a_debian_image_before_reading_packages(
    tmp_path: Path, cloud_profile: calibration.Profile, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(
        cloud_count_setup.platform,
        "freedesktop_os_release",
        lambda: {"ID": "debian", "VERSION_ID": "13"},
    )
    packages: list[str] = []
    monkeypatch.setattr(cloud_count_setup, "installed_version", packages.append)
    with pytest.raises(calibration.SetupError, match="debian 13.*ubuntu 24.04"):
        cloud_count_setup.provision(tmp_path, cloud_profile)
    assert packages == []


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
