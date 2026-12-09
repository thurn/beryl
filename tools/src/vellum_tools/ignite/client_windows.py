"""Cross-build the Windows client and run its Windows tests under Wine."""

from __future__ import annotations

import re
import subprocess
import sys
from pathlib import Path

from .. import windows_cross
from ..client import pack
from ..client import paths as client_paths
from . import Listed, Result, listed, report
from .rust import asked

FAMILY = "client-windows-build"
CHECK = f"{FAMILY}:vellum"
TEST_FAMILY = "client-windows-test"
# vellum_net is shared by the host and telemetry. Its tests check the Wine features they need.
TEST_CRATES = (
    "vellum_net",
    "vellum_host",
    "vellum_telemetry",
    "vellum_client",
    "vellum_desktop",
)


def command(workspace: Path) -> list[str]:
    """The `cargo xwin build` invocation shared by the product build and the check run."""
    return windows_cross.debug_build_command(workspace)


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
    """Cross-compiles the debug `vellum` binary for Windows. A debug build still compiles the C++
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


# The test crates compile or load data outside their crate directories.
_CARD_DATA_INPUTS: list[str] = [
    "data/card-store.tsv",
    "data/catalogs.json",
    "data/deck-printings.csv",
    "data/set-groups.json",
    "data/words/**",
]
_CLIENT_DATA_INPUTS: list[str] = [
    "data/audio/manifest.json",
    "data/audio/loops.json",
    "data/client/*.json",
    "data/client/conventions/**",
    "data/client/corpus.txt",
    "data/client/effects/**",
    "data/client/profiles/**",
    "data/design-tokens.json",
    "data/fonts.json",
    "data/save-breaks.json",
    "data/table-commands.json",
    "data/ui-conventions.json",
    "docs/sample-decks/**",
]


def test_checks() -> list[Listed]:
    client_data = _CARD_DATA_INPUTS + _CLIENT_DATA_INPUTS
    extra_inputs = {
        "vellum_net": ["engine/Cargo.lock"],
        "vellum_host": client_data
        + [
            "client/test_data.rs",
            "client/test_profiles.rs",
            "client/test_scans.rs",
        ],
        "vellum_telemetry": _CARD_DATA_INPUTS,
        "vellum_client": client_data
        + [
            "crate-lib:vellum_record",
            "client/drive/**",
            "client/test_data.rs",
            "tools/src/vellum_tools/ignite/client.py",
        ],
        "vellum_desktop": ["client/crates/vellum_client/include/vellum_client.h"],
    }
    # Ignite applies digest_inputs only to entries with a digest. The suite's own input
    # patterns supply the file hashes, so the crate name suffices to identify the selection.
    return [
        Listed(
            f"{TEST_FAMILY}:{crate}",
            [f"crate:{crate}"] + extra_inputs[crate],
            digest=crate,
        )
        for crate in TEST_CRATES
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
        str(windows_cross.debug_target_dir(workspace)),
        "-p",
        crate,
        "--no-fail-fast",
    ]
    for setting in windows_cross.CHECK_PROFILE_CONFIG:
        command += ["--config", setting]
    return [*command, "--", "--show-output"]


def _test_failure(output: str, returncode: int) -> str:
    """Keep the first failing target's diagnostics even when Cargo runs more targets."""
    targets = re.split(r"(?=^[ \t]+(?:Running|Doc-tests) )", output, flags=re.MULTILINE)
    for target in targets:
        failed = re.search(
            r"^(?:test result: FAILED\.|error: (?:test|doctest) failed, to rerun pass)",
            target,
            flags=re.MULTILINE,
        )
        if failed is None:
            continue
        assertion = target.find("\nfailures:\n", 0, failed.start())
        start = assertion + 1 if assertion >= 0 else failed.start()
        # Include the target's name, and leave room in Ignite's 40-line flaky report.
        heading = target.split("\n", 1)[0].strip()
        details = "\n".join(target[start:].strip().splitlines()[:32])
        return f"{heading}\n{details}"[:4000].strip()
    tail = output.strip()[-4000:]
    return (
        "\n".join(tail.splitlines()[-32:]) or f"Cargo exited with status {returncode}"
    )


def run_tests(workspace: Path, checks: list[str]) -> list[Result]:
    crates = asked(TEST_FAMILY, checks)
    if not crates:
        return []
    lacking = windows_cross.missing()
    wine, wine_error = windows_cross.wine_ready()
    if lacking is not None or wine is None:
        message = (
            lacking
            or wine_error
            or f"Wine is missing. Run `{windows_cross.SETUP_COMMAND}`."
        )
        return [Result(f"{TEST_FAMILY}:{crate}", "fail", message) for crate in crates]

    env = windows_cross.wine_environment(wine, windows_cross.environment())
    env[windows_cross.WINE_RUNNER] = str(wine)
    results: list[Result] = []
    for crate in crates:
        # The shared networking crate is a member of the engine workspace.
        cwd = workspace.parent / "engine" if crate == "vellum_net" else workspace
        check = f"{TEST_FAMILY}:{crate}"
        test_env = dict(env)
        if crate == "vellum_client":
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
            else Result(check, "fail", _test_failure(done.stdout, done.returncode))
        )
    # The daemon saves the end of the whole command, which may run other crates after a failure.
    for result in results:
        if result.outcome == "fail":
            print(f"\n{result.check} failed:\n{result.message}", file=sys.stderr)
    return results


def main(args: list[str]) -> int:
    workspace = client_paths.WORKSPACE
    match args:
        case ["client-windows-build", "build"]:
            return build(workspace)
        case ["client-windows-build", "list"]:
            listed([Listed(CHECK)])
            return 0
        case ["client-windows-build", "run", *checks]:
            results = run(workspace, checks)
            report(results)
            return 0 if all(r.outcome == "pass" for r in results) else 1
        case ["client-windows-test", "list"]:
            listed(test_checks())
            return 0
        case ["client-windows-test", "run", *checks]:
            results = run_tests(workspace, checks)
            report(results)
            return 0 if all(r.outcome == "pass" for r in results) else 1
        case _:
            print(f"unknown command: {' '.join(args)}", file=sys.stderr)
            return 2


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
