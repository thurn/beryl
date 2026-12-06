"""The `client-windows-build` check: a debug cross-build of the desktop client for Windows."""

from __future__ import annotations

import subprocess
import sys
from pathlib import Path

from .. import windows_cross
from . import Result
from .rust import asked

FAMILY = "client-windows-build"
CHECK = f"{FAMILY}:beryl"


def run(workspace: Path, checks: list[str]) -> list[Result]:
    """Cross-compiles the debug `beryl` binary for Windows. A debug build still compiles the C++
    of the texture encoders and links, so it finds errors that `cargo check` would not. It has a
    target directory of its own, so it does not throw away the native build's cache."""
    if not asked(FAMILY, checks):
        return []
    lacking = windows_cross.missing()
    if lacking is not None:
        return [Result(CHECK, "fail", lacking)]
    command = windows_cross.build_command(
        release=False, target_dir=workspace / "target" / "windows-build"
    )
    done = subprocess.run(
        command,
        cwd=workspace,
        env=windows_cross.environment(),
        stderr=subprocess.PIPE,
        text=True,
        errors="replace",
        check=False,
    )
    if done.returncode == 0:
        return [Result(CHECK, "pass")]
    print(done.stderr, file=sys.stderr)
    return [Result(CHECK, "fail", done.stderr.strip()[-4000:])]
