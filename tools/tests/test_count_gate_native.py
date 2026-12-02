"""The count gate on a Linux host, with no VM, and its relative mode."""

import argparse
import json
import subprocess
from pathlib import Path

import pytest

from beryl_tools import bench, count_gate, count_relative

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
    for name in ("start", "work"):
        git(
            tmp_path,
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            name,
        )
        if name == "start":
            start = git(tmp_path, "rev-parse", "HEAD")
    monkeypatch.setattr(count_relative.paths, "REPO", tmp_path)
    assert count_relative.started_from() is None
    git(tmp_path, "update-ref", "refs/remotes/origin/master", start)
    assert count_relative.started_from() == start
