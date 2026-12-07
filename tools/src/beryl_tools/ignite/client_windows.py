"""Cross-build the Windows client and run its Windows tests under Wine."""

from __future__ import annotations

import subprocess
import sys
from pathlib import Path

from .. import windows_cross
from ..client import pack
from . import Listed, Result
from .rust import asked

FAMILY = "client-windows-build"
CHECK = f"{FAMILY}:beryl"
TEST_FAMILY = "client-windows-test"
# beryl_net is shared by the host and telemetry. Its tests check the Wine features they need.
TEST_CRATES = (
    "beryl_net",
    "beryl_host",
    "beryl_telemetry",
    "beryl_client",
    "beryl_desktop",
)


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


def test_checks() -> list[Listed]:
    return [
        Listed(f"{TEST_FAMILY}:{crate}", [f"crate:{crate}"]) for crate in TEST_CRATES
    ]


def test_command(workspace: Path, crate: str) -> list[str]:
    command = [
        "cargo",
        "xwin",
        "test",
        "--locked",
        "--target",
        windows_cross.TARGET,
        "--target-dir",
        str(workspace / "target" / "windows-build"),
        "-p",
        crate,
        "--no-fail-fast",
    ]
    for setting in windows_cross.CHECK_PROFILE_CONFIG:
        command += ["--config", setting]
    return [*command, "--", "--show-output"]


def run_tests(workspace: Path, checks: list[str]) -> list[Result]:
    crates = asked(TEST_FAMILY, checks)
    if not crates:
        return []
    lacking = windows_cross.missing()
    wine = windows_cross.wine_executable()
    if (
        lacking is not None
        or wine is None
        or not (windows_cross.wine_prefix() / "system.reg").is_file()
    ):
        message = (
            lacking
            or f"Wine or its prefix is missing. Run `{windows_cross.SETUP_COMMAND}`."
        )
        return [Result(f"{TEST_FAMILY}:{crate}", "fail", message) for crate in crates]

    env = windows_cross.wine_environment(wine, windows_cross.environment())
    env[windows_cross.WINE_RUNNER] = str(wine)
    results: list[Result] = []
    for crate in crates:
        # The shared networking crate is a member of the engine workspace.
        cwd = workspace.parent / "engine" if crate == "beryl_net" else workspace
        check = f"{TEST_FAMILY}:{crate}"
        test_env = dict(env)
        if crate == "beryl_client":
            try:
                recorded = pack.record(workspace / "target" / "debug" / "record")
                test_env[pack.PACK_ENV] = subprocess.check_output(
                    [str(wine), "winepath", "-w", str(recorded)], env=env, text=True
                ).strip()
            except (OSError, subprocess.CalledProcessError, IndexError) as error:
                results.append(
                    Result(check, "fail", f"Cannot stage the recordings pack: {error}")
                )
                continue
        done = subprocess.run(
            test_command(workspace, crate),
            cwd=cwd,
            env=test_env,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
            errors="replace",
            check=False,
        )
        print(done.stdout, file=sys.stderr, end="")
        results.append(
            Result(check, "pass")
            if done.returncode == 0
            else Result(check, "fail", done.stdout.strip()[-4000:])
        )
    return results
