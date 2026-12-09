"""What differs between macOS and Windows: executables' names, Node's command shims, the load
average, starting a process tree that can be killed whole, and running work at low priority.
"""

from __future__ import annotations

import argparse
import os
import shutil
import signal
import subprocess
import sys
import threading
import time
from collections.abc import Iterator
from contextlib import contextmanager
from pathlib import Path
from typing import Any

WINDOWS: bool = sys.platform == "win32"


def exe(path: Path) -> Path:
    """`path` as an executable's name: with `.exe` on Windows."""
    return path.with_name(path.name + ".exe") if WINDOWS else path


def which(name: str) -> str:
    """The command `name` as subprocess must be given it: Windows runs no `.cmd` shim, such
    as npm's or npx's, by its bare name."""
    return (shutil.which(name) or name) if WINDOWS else name


class _CpuSampler:
    """Windows has no load average: it stands in the cores in use, from the system's idle and
    busy times since the last sample, as a load of that many threads. It never exceeds the
    core count, as a run queue would."""

    def __init__(self) -> None:
        self.lock = threading.Lock()
        self.last: tuple[int, int] | None = None
        self.at = 0.0
        self.load = 0.0

    @staticmethod
    def times() -> tuple[int, int]:
        import ctypes
        from ctypes import wintypes

        idle, kernel, user = (
            wintypes.FILETIME(),
            wintypes.FILETIME(),
            wintypes.FILETIME(),
        )
        ctypes.windll.kernel32.GetSystemTimes(  # pyre-ignore[16]: Windows only
            ctypes.byref(idle), ctypes.byref(kernel), ctypes.byref(user)
        )

        def ticks(t: Any) -> int:
            return (t.dwHighDateTime << 32) | t.dwLowDateTime

        # Kernel time includes idle time.
        return ticks(idle), ticks(kernel) + ticks(user)

    def sample(self) -> float:
        with self.lock:
            if self.last is None:
                self.last = self.times()
                time.sleep(0.1)
            elif time.monotonic() - self.at < 0.1:
                return self.load
            idle, total = self.times()
            last = self.last
            assert last is not None
            last_idle, last_total = last
            elapsed = total - last_total
            if elapsed > 0:
                busy = 1.0 - (idle - last_idle) / elapsed
                self.load = max(0.0, busy) * (os.cpu_count() or 1)
            self.last, self.at = (idle, total), time.monotonic()
            return self.load


_SAMPLER = _CpuSampler()


def loadavg() -> tuple[float, float, float]:
    """The 1, 5 and 15 minute load averages; on Windows, the cores in use now, thrice."""
    if WINDOWS:
        load = _SAMPLER.sample()
        return load, load, load
    return os.getloadavg()


def own_session() -> dict[str, Any]:
    """Popen arguments that start a process apart from this one's Ctrl-C, as the leader of a
    tree [`kill_tree`] can end whole."""
    if WINDOWS:
        # pyre-ignore[16]: Windows only
        return {"creationflags": subprocess.CREATE_NEW_PROCESS_GROUP}
    return {"start_new_session": True}


def kill_tree(pid: int) -> None:
    """Kills process `pid` and every process under it, including any that left its process
    group (cargo-nextest gives each test its own)."""
    if WINDOWS:
        subprocess.run(
            ["taskkill", "/F", "/T", "/PID", str(pid)],
            capture_output=True,
            check=False,
        )
        return
    rows = ps("pid=,ppid=")
    tree = descendants(pid, {int(r[0]): int(r[1]) for r in rows})
    sigkill = getattr(signal, "SIGKILL")
    try:
        os.killpg(pid, sigkill)
    except (ProcessLookupError, PermissionError):
        pass
    for p in tree:
        try:
            os.kill(p, sigkill)
        except (ProcessLookupError, PermissionError):
            pass


def ps(columns: str) -> list[list[str]]:
    """Every process's `columns` (`ps -o`), split on blanks, the last column whole; POSIX only."""
    count = columns.count(",") + 1
    table = subprocess.run(
        ["ps", "-A", "-o", columns], capture_output=True, text=True, check=False
    ).stdout
    return [row.split(maxsplit=count - 1) for row in table.splitlines() if row.strip()]


def descendants(pid: int, parents: dict[int, int]) -> list[int]:
    """The processes under `pid`, nearest first, given each process's parent."""
    children: dict[int, list[int]] = {}
    for child, parent in parents.items():
        children.setdefault(parent, []).append(child)
    tree: list[int] = []
    frontier = [pid]
    while frontier:
        frontier = [c for p in frontier for c in children.get(p, [])]
        tree += frontier
    return tree


def process_tree(pid: int) -> str:
    """Process `pid` and every process under it, one line each with how long it has run and
    its command, for the log of a step killed as hung; empty on Windows or if ps fails.
    """
    if WINDOWS:
        return ""
    try:
        rows = {int(r[0]): r for r in ps("pid=,ppid=,etime=,command=") if len(r) == 4}
    except (OSError, ValueError):
        return ""
    tree = [pid, *descendants(pid, {p: int(r[1]) for p, r in rows.items()})]
    return "\n".join(
        f"{p:>7} {rows[p][2]:>11} {rows[p][3][:200]}" for p in tree if p in rows
    )


def cpu_time(text: str) -> float:
    """Seconds in a CPU time as `ps -o time` prints it: `[days-][hours:]minutes:seconds`, where
    macOS lets the minutes pass 59 (`7298:32.56`)."""
    days, _, clock = text.strip().rpartition("-")
    seconds = 0.0
    for part in clock.split(":"):
        seconds = seconds * 60 + float(part)
    return seconds + (int(days) * 86_400 if days else 0)


def descendants_cpu_seconds(pid: int) -> float:
    """The CPU seconds (user plus system) the live processes under `pid` have used so far, not
    counting `pid` itself; 0 on Windows or if ps fails.

    A check step killed at its limit is reaped only after its children were killed with it, so
    `wait4` gives the step's own usage and nothing of the cargo and rustc processes under it,
    and the run log recorded about 0.4 CPU seconds for the client `record` steps cut off after
    180 s whether they had compiled for all of it or waited on a lock. So the step runner reads
    this just before the kill."""
    if WINDOWS:
        return 0.0
    try:
        rows = {
            int(r[0]): (int(r[1]), r[2]) for r in ps("pid=,ppid=,time=") if len(r) == 3
        }
        tree = descendants(pid, {p: parent for p, (parent, _) in rows.items()})
        return sum(cpu_time(rows[p][1]) for p in tree if p in rows)
    except (OSError, ValueError):
        return 0.0


def alive(pid: int) -> bool:
    """Whether process `pid` is running. On Windows `os.kill(pid, 0)` would send it Ctrl-C, so
    there it asks for the process's exit code instead."""
    if not WINDOWS:
        try:
            os.kill(pid, 0)
        except ProcessLookupError:
            return False
        except PermissionError:
            return True  # Another user's process.
        return True
    import ctypes

    kernel32 = ctypes.windll.kernel32  # pyre-ignore[16]: Windows only
    query_limited_information, still_active = 0x1000, 259
    handle = kernel32.OpenProcess(query_limited_information, False, pid)
    if not handle:
        return False
    try:
        code = ctypes.c_ulong()
        ok = kernel32.GetExitCodeProcess(handle, ctypes.byref(code))
        return bool(ok) and code.value == still_active
    finally:
        kernel32.CloseHandle(handle)


def terminate(proc: subprocess.Popen[bytes]) -> None:
    """Ends `proc`. On Windows with everything under it: there a `.cmd` shim's process is
    cmd.exe, and ending only it leaves the program it started running."""
    if WINDOWS:
        kill_tree(proc.pid)
    else:
        proc.terminate()


class LockHeld(Exception):
    """Another process held a lock past the wait for it."""


def ignite_step(name: str) -> None:
    """Mark the start of a step for Ignite when it runs this command for a dashboard action
    button: it reads `ignite-step: <name>` lines and shows the step and a progress bar. Prints
    nothing when no action runs the command."""
    if os.environ.get("IGNITE_ACTION"):
        print(f"ignite-step: {name}", flush=True)


@contextmanager
def file_lock(path: Path, timeout: float | None = None) -> Iterator[None]:
    """Holds an exclusive lock on the file at `path` for the duration, waiting for it: forever,
    or at most `timeout` seconds, then raising LockHeld."""
    deadline = None if timeout is None else time.monotonic() + timeout
    with open(path, "w") as handle:
        if WINDOWS:
            import msvcrt

            # LK_NBLCK tries once; LK_LOCK gives up after ten tries a second apart.
            while True:
                try:
                    # pyre-ignore[16]: Windows only
                    msvcrt.locking(handle.fileno(), msvcrt.LK_NBLCK, 1)
                    break
                except OSError:
                    if deadline is not None and time.monotonic() >= deadline:
                        raise LockHeld(f"{path} held for {timeout:g} s")
                    time.sleep(0.2)
            try:
                yield
            finally:
                handle.seek(0)
                # pyre-ignore[16]: Windows only
                msvcrt.locking(handle.fileno(), msvcrt.LK_UNLCK, 1)
            return
        import fcntl

        if deadline is None:
            fcntl.flock(handle, fcntl.LOCK_EX)
        else:
            while True:
                try:
                    fcntl.flock(handle, fcntl.LOCK_EX | fcntl.LOCK_NB)
                    break
                except BlockingIOError:
                    if time.monotonic() >= deadline:
                        raise LockHeld(f"{path} held for {timeout:g} s")
                    time.sleep(0.2)
        try:
            yield
        finally:
            fcntl.flock(handle, fcntl.LOCK_UN)


def write_atomic_text(path: Path, text: str) -> None:
    """Writes `text` to `path` via a temp file and atomic rename. Serializes concurrent writers
    with a lock file beside `path` and cleans up the temp file on failure so Windows readers do
    not leave orphaned `*.tmp` files behind."""
    path.parent.mkdir(parents=True, exist_ok=True)
    partial = path.with_name(f"{path.name}.{os.getpid()}.tmp")
    with file_lock(path.with_name(f"{path.name}.lock")):
        try:
            partial.write_text(text, encoding="utf-8")
            for attempt in range(5):
                try:
                    os.replace(partial, path)
                    return
                except PermissionError:
                    if not WINDOWS or attempt == 4:
                        raise
                    time.sleep(0.05 * (attempt + 1))
        finally:
            if partial.exists():
                try:
                    partial.unlink()
                except OSError:
                    pass


# The environment of work at low priority: no CPU tokens (tokens.py), and browser waits long
# enough for a starved page (ui/scripts/hang.mjs).
LOW_ENV: dict[str, str] = {"VELLUM_CPU_POOL": "0", "VELLUM_LOW_PRIORITY": "1"}
LOW_ENV_ARGS: list[str] = [f"{k}={v}" for k, v in LOW_ENV.items()]


def utility(command: list[str]) -> list[str]:
    """`command` as one that runs at low priority: at utility QoS on macOS, where the CPU
    goes first to interactive work and checks (`nice` does not do that); at idle priority
    through `vl low` on Windows. The justfile's `low`, for work `vl` starts itself. Work at low
    priority takes no CPU tokens (tokens.py), so `VELLUM_CPU_POOL=0` turns the pool off for it.
    It gets only the CPU the rest of the machine leaves, so [`LOW_ENV`] tells its browser
    checks to wait longer before they call a page stuck (`WAIT_MS` in ui/scripts/hang.mjs).
    """
    if WINDOWS:
        return [sys.executable, "-m", "vellum_tools.cli", "low", "--", *command]
    if sys.platform != "darwin":
        # Linux has no `taskpolicy`; `nice` is its low priority.
        return ["env", *LOW_ENV_ARGS, "nice", "-n", "10", *command]
    return ["env", *LOW_ENV_ARGS, "taskpolicy", "-c", "utility", *command]


def low(args: argparse.Namespace) -> int:
    """Runs a command at idle priority, which its children inherit, so it has every core the
    rest of the machine leaves and nothing more: below normal priority, a search on every core
    froze the desktop. With `--awake`, keeps the machine from sleeping meanwhile. Windows'
    stand-in for `taskpolicy -c utility` and `caffeinate -i`, without EcoQoS, which would hold
    the work to the efficiency cores at low clocks."""
    command = args.extra[1:] if args.extra[:1] == ["--"] else args.extra
    if not command:
        print("low: no command", file=sys.stderr)
        return 2
    if not WINDOWS:
        return subprocess.run(
            ["nice", "-n", "10", *command], env={**os.environ, **LOW_ENV}, check=False
        ).returncode
    import ctypes

    kernel32 = ctypes.windll.kernel32  # pyre-ignore[16]: Windows only
    es_continuous, es_system_required = 0x80000000, 0x00000001
    if args.awake:
        kernel32.SetThreadExecutionState(es_continuous | es_system_required)
    proc = subprocess.Popen(
        [which(command[0]), *command[1:]],
        env={**os.environ, **LOW_ENV},
        # pyre-ignore[16]: Windows only
        creationflags=subprocess.IDLE_PRIORITY_CLASS,
    )
    try:
        return proc.wait()
    except KeyboardInterrupt:
        # The console sent Ctrl-C to the child too: it answers it.
        return proc.wait()
    finally:
        if args.awake:
            kernel32.SetThreadExecutionState(es_continuous)


def register(sub: argparse._SubParsersAction[argparse.ArgumentParser]) -> None:
    p = sub.add_parser(
        "low", help="run a command at low priority (-- COMMAND...), as Windows can"
    )
    p.add_argument("--awake", action="store_true", help="keep the machine awake")
    p.set_defaults(func=low, passthrough=True)
