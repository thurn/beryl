"""The swap check (`client-windows-swap`) for the Windows binaries, run under Wine.

`native-swap` branches on the platform of the Python interpreter, so on a Linux machine it
builds and runs Linux binaries, and no fleet machine runs Windows. This module cross-builds the
`test-hooks` host and the game library (twice, with two commits) for Windows into one isolated
target directory, and runs the cases of `swap_check` with the host under Wine and its own
temporary Wine-visible home folder: the swap from the first library to the second with its
thread shutdown, the failed start that returns to the first library and marks the second `bad`,
the crash recovery and the unsigned version. Wine's prefix is the shared one of
`windows_cross`, and nothing touches the real data folder. The result says it is of Windows
binaries under Wine, which shows a pass is not one of a Windows machine.
"""

from __future__ import annotations

import os
import shutil
import subprocess
from pathlib import Path

from .. import system, windows_cross
from . import paths, release_build, swap_check
from .swap_check import HostBuild, SwapCheckError, Target

NAME = "client-windows-swap"


def target_dir() -> Path:
    """The one target directory of the host and both libraries."""
    return paths.WORKSPACE / "target" / "windows-swap"


def cargo_flags() -> list[str]:
    """The flags both builds share, after the `--target` that `cargo_command` gives."""
    flags = ["--locked", "--target-dir", str(target_dir())]
    for setting in windows_cross.CHECK_PROFILE_CONFIG:
        flags += ["--config", setting]
    return flags


def build_host() -> HostBuild:
    """Cross-builds `vellum_desktop` with `test-hooks` and locates it and the C stub libraries,
    which the host's build script compiles for Windows."""
    command = [*windows_cross.cargo_command("build"), *cargo_flags()]
    command += ["-p", "vellum_desktop", "--features", "test-hooks"]
    command += ["--message-format", "json-render-diagnostics"]
    return swap_check.build_host(
        command, windows_cross.environment(), Target(os="win32")
    )


def build_game_library(commit: str, dest: Path) -> Path:
    """Cross-builds `vellum_client` as a `cdylib` with `VELLUM_COMMIT=commit` and copies it to
    `dest`."""
    command = [*windows_cross.cargo_command("rustc"), *cargo_flags()]
    command += ["-p", "vellum_client", "--lib", "--crate-type", "cdylib"]
    command += ["--no-default-features"]
    env = windows_cross.environment({**os.environ, "VELLUM_COMMIT": commit})
    with system.file_lock(paths.build_lock()):
        if subprocess.run(command, cwd=paths.WORKSPACE, env=env).returncode != 0:
            raise SwapCheckError(f"the Windows library for {commit} did not build")
    built = (
        target_dir()
        / windows_cross.TARGET
        / "debug"
        / release_build.cdylib_name("vellum_client", "win32")
    )
    if not built.is_file():
        raise SwapCheckError(f"the cross-build left no {built}")
    shutil.copy2(built, dest)
    return dest


def run() -> None:
    """Cross-builds the host and two libraries for Windows and runs the swap cases under Wine."""
    lacking = windows_cross.missing()
    if lacking is not None:
        raise SwapCheckError(lacking)
    wine, why = windows_cross.wine_ready()
    if wine is None:
        raise SwapCheckError(why or "Wine is missing")
    target = Target(os="win32", wine=wine, env=windows_cross.wine_environment(wine))
    swap_check.run_cases(
        build_host(),
        build_game_library,
        target,
        f"{NAME} (Windows binaries under Wine)",
    )
