"""A one-shot measurement of the desktop host's memory across five successive library swaps.

Run it with `uv run --project tools python -m vellum_tools.client.swap_memory`. It builds the
`test-hooks` host and six real game libraries with distinct commits, installs them under a
temporary home folder, and runs one host process that swaps through five of them with the normal
`Swapper`, asking for each swap only after the previous one finished its trial. The host prints
its resident bytes after the first and the fifth completed swap, from the same process and the
same offscreen rendering mode. The report lists those samples, each swap's time from request to
first successful draw, the host and library sizes, the build commit and the machine. Everything is
informational: nothing here fails on a size or a time, and the ordinary swap check is unchanged.
"""

from __future__ import annotations

import platform
import subprocess
import tempfile
from pathlib import Path

from .. import paths as repo_paths
from ..publish import minisign
from . import swap_check
from .swap_check import SwapCheckError
from .swap_run import NATIVE, RunResult, run_host

SWAPS = 5
# Each swap's trial lasts ten seconds of drawing, so the run needs far more than the ordinary
# process timeout.
TIMEOUT_S = 600


def commits() -> list[str]:
    """The distinct commits of the starting library and the `SWAPS` it swaps to."""
    return [str(n) * 40 for n in range(1, SWAPS + 2)]


def run() -> None:
    names = commits()
    host = swap_check.build_host()
    target = NATIVE
    with tempfile.TemporaryDirectory(prefix="vellum-swap-memory-") as scratch_str:
        scratch = Path(scratch_str)
        secret_key = minisign.generate()
        public_key = scratch / "public.key"
        public_key.write_text(secret_key.public().file_text(), encoding="utf-8")
        home = scratch / "home"
        data_dir = target.data_dir_for_home(home)
        swap_check.write_settings(data_dir)
        sizes: list[int] = []
        for serial, commit in enumerate(names, start=1):
            library = swap_check.build_game_library(
                commit, scratch / f"{serial}-{target.library_filename}"
            )
            sizes.append(library.stat().st_size)
            swap_check.install_version(
                data_dir,
                commit,
                serial,
                library,
                with_assets=True,
                secret_key=secret_key,
                target=target,
            )
        swap_check.write_current(data_dir, names[0], serial=1)
        result = run_host(
            host.executable,
            home,
            [
                "--public-key",
                str(public_key),
                "--offscreen",
                "--for",
                "1000",
                "--swap-chain",
                ",".join(names[1:]),
                "--measure-memory",
                "--after-frames",
                str(swap_check.AFTER_FRAMES),
            ],
            target,
            TIMEOUT_S,
        )
    if result.returncode != 0:
        raise SwapCheckError(
            f"the host exited with status {result.returncode}:\n{result.output}"
        )
    if len(result.swap_mss) != SWAPS or len(result.residents) != 2:
        raise SwapCheckError(
            f"expected {SWAPS} swaps and 2 samples, got {len(result.swap_mss)} and "
            f"{len(result.residents)}:\n{result.output}"
        )
    print(report(names, sizes, host.executable.stat().st_size, result))


def report(
    names: list[str], sizes: list[int], host_bytes: int, result: RunResult
) -> str:
    sha = subprocess.run(
        ["git", "rev-parse", "HEAD"],
        cwd=repo_paths.REPO,
        capture_output=True,
        text=True,
    ).stdout.strip()
    lines = [
        f"swap memory: build {sha or 'unknown'} on {platform.platform()} "
        f"({platform.machine()}, {platform.node()})",
        f"host {host_bytes} bytes; libraries "
        + ", ".join(f"{n[:7]} {size} bytes" for n, size in zip(names, sizes)),
        "request to first draw (ms): "
        + ", ".join(f"swap {i}: {ms}" for i, ms in enumerate(result.swap_mss, start=1)),
    ]
    for resident, swaps, commit in result.residents:
        lines.append(
            f"resident after swap {swaps}: {resident} bytes, running library {commit[:7]}"
        )
    return "\n".join(lines)


if __name__ == "__main__":
    run()
