from __future__ import annotations

import os
import subprocess
import sys
from pathlib import Path
from types import SimpleNamespace

import pytest

from vellum_tools import system, vm_host


@pytest.fixture(autouse=True)
def cache(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> Path:
    monkeypatch.setenv("VELLUM_CACHE", str(tmp_path / "cache"))
    return tmp_path / "cache"


@pytest.fixture
def lima(monkeypatch: pytest.MonkeyPatch) -> None:
    # Exercise the Lima policy with a fake Lima process and native host locks and PID checks.
    monkeypatch.setattr(
        vm_host,
        "system",
        SimpleNamespace(WINDOWS=False, alive=system.alive, file_lock=system.file_lock),
    )


class Limactl:
    """Stands in for `limactl`, `lsof` and `taskpolicy`: which machines run, and what was
    called."""

    def __init__(self, running: set[str]) -> None:
        self.running = running
        self.calls: list[list[str]] = []

    def __call__(
        self, cmd: list[str], **_kwargs: object
    ) -> subprocess.CompletedProcess[str]:
        self.calls.append(cmd)
        out = ""
        if cmd[:2] == ["limactl", "list"]:
            out = "\n".join(f"{vm} Running" for vm in sorted(self.running))
        if cmd[:2] == ["limactl", "stop"]:
            self.running.discard(cmd[-1])
        if cmd[0] == "lsof":
            out = "4242\n"
        return subprocess.CompletedProcess(cmd, 0, out, "")


def dead_pid() -> int:
    with subprocess.Popen([sys.executable, "-c", "pass"]) as proc:
        proc.wait()
        return proc.pid


def test_an_idle_machine_stops_after_the_wait(
    lima: None, monkeypatch: pytest.MonkeyPatch
) -> None:
    limactl = Limactl({"vellum-bench"})
    monkeypatch.setattr(subprocess, "run", limactl)
    vm_host.folder("vellum-bench")
    # A running machine with no record of when it went idle gets one, and keeps running.
    assert vm_host.stop_idle(now=1_000_000) == []
    idle = vm_host.folder("vellum-bench") / vm_host.IDLE_FILE
    os.utime(idle, (1_000_000, 1_000_000))
    assert vm_host.stop_idle(now=1_000_000 + 60) == []
    assert vm_host.stop_idle(now=1_000_000 + vm_host.IDLE_MINUTES * 60 + 1) == [
        "vellum-bench"
    ]
    assert limactl.running == set()


def test_a_machine_with_a_live_user_keeps_running(
    lima: None,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    limactl = Limactl({"vellum-bench"})
    monkeypatch.setattr(subprocess, "run", limactl)
    users = vm_host.folder("vellum-bench") / "users"
    (users / str(os.getpid())).write_text("")
    (vm_host.folder("vellum-bench") / vm_host.IDLE_FILE).touch()
    os.utime(vm_host.folder("vellum-bench") / vm_host.IDLE_FILE, (0, 0))
    assert vm_host.stop_idle(now=10**9) == []
    # A user that has exited no longer counts, and the machine's idle wait starts then.
    (users / str(os.getpid())).unlink()
    (users / str(dead_pid())).write_text("")
    assert vm_host.stop_idle(now=10**9) == []
    assert not list(users.iterdir())
    assert limactl.running == {"vellum-bench"}


def test_joining_records_the_process_as_a_user(
    lima: None,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setattr(subprocess, "run", Limactl(set()))
    vm_host.join("vellum3d-bench")
    assert (vm_host.folder("vellum3d-bench") / "users" / str(os.getpid())).exists()


def test_low_priority_work_runs_its_machine_in_the_background(
    lima: None,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    limactl = Limactl(set())
    monkeypatch.setattr(subprocess, "run", limactl)
    monkeypatch.setenv("VELLUM_LOW_PRIORITY", "1")
    vm_host.prioritize("vellum3d-bench")
    monkeypatch.delenv("VELLUM_LOW_PRIORITY")
    vm_host.prioritize("vellum3d-bench")
    policies = [c for c in limactl.calls if c[0] == "taskpolicy"]
    assert policies == [
        ["taskpolicy", "-b", "-p", "4242"],
        ["taskpolicy", "-B", "-p", "4242"],
    ]


def test_low_priority_work_is_background_work(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    assert not vm_host.background()
    monkeypatch.setenv("VELLUM_LOW_PRIORITY", "1")
    assert vm_host.background()


def test_windows_leaves_wsl_lifecycle_to_the_host(
    monkeypatch: pytest.MonkeyPatch, cache: Path
) -> None:
    limactl = Limactl(set())
    monkeypatch.setattr(subprocess, "run", limactl)
    monkeypatch.setattr(system, "WINDOWS", True)
    vm_host.join("vellum-bench")
    vm_host.prioritize("vellum-bench")
    assert vm_host.stop_idle() == []
    assert limactl.calls == []
    assert not cache.exists()
