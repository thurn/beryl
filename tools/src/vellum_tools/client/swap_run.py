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

PROCESS_TIMEOUT_S = 60

SWAP_MS_RE: re.Pattern[str] = re.compile(
    r"swap: \S+ drew its first frame (\d+) ms after the request"
)


class SwapCheckError(RuntimeError):
    """Why a swap check case failed."""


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


def run_host(host: Path, home: Path, args: list[str]) -> RunResult:
    """Starts `vellum_desktop` with `home` as `HOME` (or `APPDATA` on Windows) and parses its
    `test-hooks` output lines."""
    env = {k: v for k, v in os.environ.items() if k != "VELLUM_PROFILE"}
    if sys.platform == "win32":
        env["APPDATA"] = str(home)
    else:
        env["HOME"] = str(home)
        if sys.platform.startswith("linux"):
            env.pop("XDG_DATA_HOME", None)
    env["VELLUM_NO_DIALOG"] = "1"

    process = subprocess.Popen(
        [str(host), *args],
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        env=env,
    )
    output_stream = process.stdout
    if output_stream is None:
        raise SwapCheckError("host output is not a pipe")
    watchdog = threading.Timer(PROCESS_TIMEOUT_S, process.kill)
    watchdog.start()
    lines: list[str] = []
    try:
        for line in output_stream:
            lines.append(line.rstrip("\n"))
        returncode = process.wait(timeout=PROCESS_TIMEOUT_S)
    except subprocess.TimeoutExpired as error:
        process.kill()
        process.wait()
        raise SwapCheckError(
            f"host timed out after {PROCESS_TIMEOUT_S}s:\n" + "\n".join(lines)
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
        elif match := SWAP_MS_RE.search(line):
            swap_ms = int(match.group(1))
    return RunResult(
        returncode=returncode,
        output="\n".join(lines),
        build_info=build_info,
        handoff=handoff,
        handoff_before=handoff_before,
        settings_before=settings_before,
        closed_threads=closed_threads,
        swap_ms=swap_ms,
    )
