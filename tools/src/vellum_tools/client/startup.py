"""The startup instruction count: the instructions the app's main thread executes from process
start to its first shown frame, counted under Callgrind in `vellum3d-bench`, and held to the
`startup` limit in `data/client/budgets.json`.

The run is the windowless app (`vellum --window none`) on the start screen, built with the
`tools` feature for `--exit-at-first-frame`, which ends the run once the first frame is shown.
Each input that could change the count is fixed:

- `HOME` and `VELLUM_CACHE` are empty folders, so there are no settings, no calibration, no
  journal and no recordings pack.
- `--tier baseline`, so that the tier probe's GPU-timed frames do not run.
- `--images nowhere` and an empty `VELLUM_CLIENT_SCANS`, so nothing is downloaded or read.
- Only the main thread is counted (`--separate-threads=yes`). The session, asset and Mesa
  threads run in an order that scheduling decides.

- A native run first fills Mesa's shader cache, which the counted run reads, as any launch after
  the first finds it filled.

The guest has no GPU. The renderer draws on Mesa's software driver, lavapipe, whose work on the
main thread (about 48 billion instructions for the first frame) is not what a real GPU's driver
does. So the instructions of the objects `DRIVER_OBJECTS` names are counted apart, reported, and
left out of the measurement. What the driver spends in the C library, such as `memcpy`, stays
in: the limit covers Vellum's own work and the Rust and C libraries it calls.
"""

from __future__ import annotations

import os
import re
import shlex
import sys
from dataclasses import dataclass
from typing import cast

from .. import bench, calibration
from . import counts, gate, source, vm

PROGRAM = "vellum"
CHECK_KEY = "instructions"
# The shared objects of the Vulkan loader, its layers, Mesa's drivers and the libraries only
# Mesa calls here: LLVM, which compiles its shaders, expat, which reads its configuration, and
# zlib and zstd, which compress its shader cache. Their names end in a version or `.so`.
DRIVER_OBJECTS: re.Pattern[str] = re.compile(
    r"/lib(?:vulkan|VkLayer|LLVM|gallium|expat|zstd|z|z3|drm)[_.-][^/]*$"
)


@dataclass(frozen=True)
class Startup:
    """The main thread's instructions up to the first frame: all of them, and those spent in the
    software GPU driver (`DRIVER_OBJECTS`)."""

    total: int
    driver: int

    @property
    def instructions(self) -> int:
        """What the limit holds: the instructions outside the driver."""
        return self.total - self.driver


def self_costs(text: str) -> dict[str, int]:
    """The self cost in instructions of each object in a Callgrind output file, written with
    `--compress-strings=no` and no line or instruction positions (`--dump-line=no`), so each
    cost line holds one number.

    In such a file `ob=` names the object of the functions that follow. The cost line after
    `calls=` is the inclusive cost of a call, which the callee's own lines already hold, so it is
    skipped. Every other cost line is the current function's own."""
    costs: dict[str, int] = {}
    obj = ""
    after_call = False
    for line in text.splitlines():
        if line.startswith("ob="):
            obj = line[3:].strip()
        elif line.startswith("calls="):
            after_call = True
        elif line and (line[0].isdigit() or line[0] in "+-*"):
            if after_call:
                after_call = False
            else:
                costs[obj] = costs.get(obj, 0) + int(line.split()[-1])
    return costs


def driver_cost(text: str) -> int:
    """The instructions spent in the functions of `DRIVER_OBJECTS` themselves. What the driver
    spends in other objects, such as the C library's `memcpy`, stays in the measurement: a call
    into another object can call back into the driver, so inclusive costs would overlap.
    """
    return sum(
        cost for obj, cost in self_costs(text).items() if DRIVER_OBJECTS.search(obj)
    )


def totals(text: str) -> int | None:
    """The file's `totals:` line: every instruction it counted."""
    for line in text.splitlines():
        if line.startswith("totals:"):
            return int(line.split()[1])
    return None


def measured(text: str) -> Startup | None:
    """The main thread's counts from its Callgrind output file, or `None` when the file has no
    totals."""
    total = totals(text)
    if total is None:
        return None
    return Startup(total, driver_cost(text))


def limits(
    budgets: gate.Budgets, profile: calibration.Profile
) -> dict[str, gate.Budget]:
    """The startup limits: `budgets.json`'s, with any the registered verifier's instruction
    profile sets in its own `startup` entry in their place."""
    override = profile.limits.get("startup", {})
    if not isinstance(override, dict):
        raise calibration.SetupError(f"{profile.verifier} has invalid startup limits")
    return budgets.get("startup", {}) | cast(dict[str, gate.Budget], override)


def judge(
    startup: Startup, budgets: dict[str, gate.Budget]
) -> tuple[list[str], list[str]]:
    """The failures and report lines for the startup count against its limits."""
    line = (
        f"startup to the first frame: {CHECK_KEY} is {startup.instructions:,}"
        f" (and {startup.driver:,} in the software GPU driver)"
    )
    budget = budgets.get(CHECK_KEY)
    if budget is None:
        return [f"{line} with no budget"], []
    if startup.instructions > budget["max"]:
        return [f"{line}, over its budget {budget['max']:,}"], []
    return [], [f"{line}, budget {budget['max']:,}"]


def script(*, wait: bool = True) -> str:
    """Provisions the machine, takes in the sources, builds the app with `tools`, runs it once
    under Callgrind to its first frame, and prints the runtime lines and `startup-file <path>`
    followed by the main thread's output file."""
    channel = bench.toolchain()
    build = [
        "cargo",
        f"+{channel}",
        "build",
        "--locked",
        "--release",
        "-q",
        "-p",
        "vellum_client",
        "--bin",
        PROGRAM,
        "--features",
        "tools",
    ]
    callgrind = [
        "valgrind",
        "--tool=callgrind",
        "--separate-threads=yes",
        "--dump-line=no",
        "--compress-strings=no",
    ]
    app = [
        "--window",
        "none",
        "--tier",
        "baseline",
        "--images",
        "nowhere",
        "--exit-at-first-frame",
        # Only a run that never shows a frame reaches this.
        "--for",
        "3600s",
    ]
    grant = max(1, int(os.environ.get("IGNITE_CORES") or vm.CPUS))
    work = f"""{counts.runtime_script(channel)}{source.take_in_script()}cd {source.SOURCE}/client
{vm.JOBS_SCRIPT}if ((CARGO_BUILD_JOBS > {grant})); then export CARGO_BUILD_JOBS={grant}; fi
CARGO_TARGET_DIR={counts.TARGET} {shlex.join(build)}
# This script holds the machine's lock, so a directory a former run left is stale.
rm -rf "$HOME"/client-startup.*
out=$(mktemp -d "$HOME/client-startup.XXXXXX")
trap 'rm -rf "$out"' EXIT
mkdir -p "$out/home" "$out/cache" "$out/scans" "$out/warm/home" "$out/warm/cache" "$out/mesa"
# Each run starts with no settings, journal, recordings or scans of its own. Both share Mesa's
# shader cache, which the first run, played natively, fills, as any launch after the first finds
# it filled.
fresh() {{
  env -u XDG_CACHE_HOME -u XDG_CONFIG_HOME -u XDG_DATA_HOME -u XDG_STATE_HOME -u VELLUM_IMAGES \\
    HOME="$1/home" VELLUM_CACHE="$1/cache" VELLUM_CLIENT_SCANS="$out/scans" \\
    MESA_SHADER_CACHE_DIR="$out/mesa" "${{@:2}}"
}}
fresh "$out/warm" {counts.TARGET}/release/{PROGRAM} {shlex.join(app)} >/dev/null 2>&1 || true
status=0
fresh "$out" {shlex.join(callgrind)} --callgrind-out-file="$out/startup.out" \\
  {counts.TARGET}/release/{PROGRAM} {shlex.join(app)} >"$out/stdout" 2>"$out/log" || status=$?
if [ "$status" != 0 ] || ! grep -q 'first frame shown' "$out/stdout" \\
    || [ ! -s "$out/startup.out-01" ]; then
  cat "$out/stdout" "$out/log" >&2
  echo "the app exited with $status before its first frame was counted" >&2
  false
else
  echo "startup-file $out/startup.out-01"
  cat "$out/startup.out-01"
fi
"""
    return bench.locked(vm.provision_script(channel) + work, wait=wait)


def parse(stdout: str) -> Startup | None:
    """The count from the machine script's output: what follows its `startup-file` line."""
    _, marker, rest = stdout.partition("startup-file ")
    if not marker:
        return None
    return measured(rest.partition("\n")[2])


def measure(*, wait: bool = True) -> tuple[str, Startup] | None:
    """The machine script's output and the count, or `None` when the machine could not count."""
    if vm.start() != 0:
        return None
    run = source.run_with_sources(script(wait=wait))
    if run is None:
        return None
    if run.returncode != 0:
        sys.stderr.write(run.stdout)
        bench.log(f"the startup count script failed with exit code {run.returncode}")
        return None
    startup = parse(run.stdout)
    if startup is None:
        bench.log("the startup count script printed no Callgrind totals")
        return None
    return run.stdout, startup


def collect(profile: calibration.Profile, *, wait: bool = True) -> Startup:
    """The count, from a guest whose tools match `profile`."""
    done = measure(wait=wait)
    if done is None:
        raise calibration.SetupError("Callgrind could not count the startup")
    output, startup = done
    calibration.require_runtime(profile, counts.runtime(output))
    return startup


def counters(startup: Startup) -> dict[str, float]:
    """The trend's counters for the startup, which it records as a board named `startup`."""
    return {"startup_instructions": startup.instructions}
