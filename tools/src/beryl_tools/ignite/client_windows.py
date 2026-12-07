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


def command(workspace: Path) -> list[str]:
    """The `cargo xwin build` invocation shared by the product build and the check run."""
    return windows_cross.build_command(
        release=False,
        target_dir=workspace / "target" / "windows-build",
        config=windows_cross.CHECK_PROFILE_CONFIG,
    )


def build(workspace: Path) -> int:
    """Builds the `client-windows-build` product into `client/target/windows-build`."""
    lacking = windows_cross.missing()
    if lacking is not None:
        print(lacking, file=sys.stderr)
        return 1
    done = subprocess.run(
        command(workspace),
        cwd=workspace,
        env=windows_cross.environment(),
        check=False,
    )
    return done.returncode


def run(workspace: Path, checks: list[str]) -> list[Result]:
    """Cross-compiles the debug `beryl` binary for Windows. A debug build still compiles the C++
    of the texture encoders and links, so it finds errors that `cargo check` would not. It has a
    target directory of its own, so it does not throw away the native build's cache."""
    if not asked(FAMILY, checks):
        return []
    lacking = windows_cross.missing()
    if lacking is not None:
        return [Result(CHECK, "fail", lacking)]
    done = subprocess.run(
        command(workspace),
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
