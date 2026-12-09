"""Running the desktop host for the swap check (`native-swap`) and reading what its `test-hooks`
build prints."""

from __future__ import annotations

import json
import os
import re
import subprocess
import sys
import threading
from dataclasses import dataclass
from typing import Any
from pathlib import Path

BUNDLE_ID = "com.playvellum"

PROCESS_TIMEOUT_S = 60

SWAP_MS_RE: re.Pattern[str] = re.compile(
    r"swap: \S+ drew its first frame (\d+) ms after the request"
)


class SwapCheckError(RuntimeError):
    """Why a swap check case failed."""


@dataclass(frozen=True)
class Target:
    """The operating system whose binaries a swap check runs. `os` is `sys.platform`'s name for
    it (`darwin`, `win32` or `linux`). `wine` is set when the `win32` binaries run under Wine on
    another system, with `env` the environment Wine runs them in."""

    os: str
    wine: Path | None = None
    env: dict[str, str] | None = None

    @property
    def library_filename(self) -> str:
        return {"darwin": "libvellum_game.dylib", "win32": "vellum_game.dll"}.get(
            self.os, "libvellum_game.so"
        )

    @property
    def platform_name(self) -> str:
        return {"darwin": "macos-arm64", "win32": "windows-x64"}.get(
            self.os, "linux-x64"
        )

    def stub_filename(self, name: str) -> str:
        return {
            "darwin": f"libstub_{name}.dylib",
            "win32": f"stub_{name}.dll",
        }.get(self.os, f"libstub_{name}.so")

    def data_dir_for_home(self, home: Path) -> Path:
        """Matches `vellum_update::installed_base()` for a temporary `HOME` or `APPDATA`."""
        if self.os == "win32":
            return home / BUNDLE_ID
        if self.os == "darwin":
            return home / "Library" / "Application Support" / BUNDLE_ID
        return home / ".local" / "share" / BUNDLE_ID

    def windows_path(self, unix: Path) -> str:
        """`unix` as the Windows process under Wine names it."""
        assert self.wine is not None
        return subprocess.check_output(
            [str(self.wine), "winepath", "-w", str(unix)], env=self.env, text=True
        ).strip()

    def command(self, host: Path, home: Path, args: list[str]) -> list[str]:
        """The command line that runs `host` with `args`. Under Wine the value of `--public-key`
        is translated to a Windows path, and `--data-dir` names the data folder under `home`,
        because Wine gives a process its own `APPDATA` whatever the environment says."""
        if self.wine is None:
            return [str(host), *args]
        translated = [
            self.windows_path(Path(arg)) if before == "--public-key" else arg
            for before, arg in zip(["", *args], args)
        ]
        data = self.windows_path(self.data_dir_for_home(home))
        return [str(self.wine), str(host), "--data-dir", data, *translated]


NATIVE = Target(os=sys.platform if sys.platform in ("darwin", "win32") else "linux")


@dataclass(frozen=True)
class RunResult:
    returncode: int
    output: str
    build_info: dict[str, Any] | None
    handoff: dict[str, Any] | None
    handoff_before: dict[str, Any] | None
    settings_before: bytes | None
    closed_threads: list[int]
    swap_ms: int | None
    # Every request-to-first-frame time, in order, one for each swap the run made.
    swap_mss: tuple[int, ...] = ()
    # The `test-hook: resident` lines: (resident bytes, swaps completed, commit running).
    residents: tuple[tuple[int, int, str], ...] = ()


def run_host(
    host: Path,
    home: Path,
    args: list[str],
    target: Target = NATIVE,
    timeout_s: int = PROCESS_TIMEOUT_S,
) -> RunResult:
    """Starts `vellum_desktop` with `home` as `HOME` (or `APPDATA` on Windows) and parses its
    `test-hooks` output lines."""
    base = os.environ if target.env is None else target.env
    env = {k: v for k, v in base.items() if k != "VELLUM_PROFILE"}
    if target.os == "win32":
        env["APPDATA"] = str(home)
    else:
        env["HOME"] = str(home)
        if target.os == "linux":
            env.pop("XDG_DATA_HOME", None)
    env["VELLUM_NO_DIALOG"] = "1"

    process = subprocess.Popen(
        target.command(host, home, args),
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        env=env,
    )
    output_stream = process.stdout
    if output_stream is None:
        raise SwapCheckError("host output is not a pipe")
    watchdog = threading.Timer(timeout_s, process.kill)
    watchdog.start()
    lines: list[str] = []
    try:
        for line in output_stream:
            lines.append(line.rstrip("\n"))
        returncode = process.wait(timeout=timeout_s)
    except subprocess.TimeoutExpired as error:
        process.kill()
        process.wait()
        raise SwapCheckError(
            f"host timed out after {timeout_s}s:\n" + "\n".join(lines)
        ) from error
    finally:
        watchdog.cancel()
        output_stream.close()

    build_info: dict[str, Any] | None = None
    handoff: dict[str, Any] | None = None
    handoff_before: dict[str, Any] | None = None
    settings_before: bytes | None = None
    closed_threads: list[int] = []
    swap_ms: int | None = None
    swap_mss: list[int] = []
    residents: list[tuple[int, int, str]] = []
    for line in lines:
        if line.startswith("test-hook: build-info "):
            build_info = json.loads(line.removeprefix("test-hook: build-info "))
        elif line.startswith("test-hook: handoff "):
            handoff = json.loads(line.removeprefix("test-hook: handoff "))
        elif line.startswith("test-hook: handoff-before "):
            handoff_before = json.loads(line.removeprefix("test-hook: handoff-before "))
        elif line.startswith("test-hook: settings-before "):
            hexed = line.removeprefix("test-hook: settings-before ")
            settings_before = None if hexed == "none" else bytes.fromhex(hexed)
        elif line.startswith("test-hook: closed-threads "):
            closed_threads.append(int(line.removeprefix("test-hook: closed-threads ")))
        elif line.startswith("test-hook: resident "):
            fields = line.removeprefix("test-hook: resident ").split()
            residents.append((int(fields[0]), int(fields[2]), fields[4]))
        elif match := SWAP_MS_RE.search(line):
            swap_ms = int(match.group(1))
            swap_mss.append(swap_ms)
    return RunResult(
        returncode=returncode,
        output="\n".join(lines),
        build_info=build_info,
        handoff=handoff,
        handoff_before=handoff_before,
        settings_before=settings_before,
        closed_threads=closed_threads,
        swap_ms=swap_ms,
        swap_mss=tuple(swap_mss),
        residents=tuple(residents),
    )
