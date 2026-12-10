"""Judge the champion benchmark's instruction count on the registered verifier.

`--relative [<base>]` and the stand-in for it on a Linux host with no calibration are
`count_relative.py`.
"""

from __future__ import annotations

import argparse
import json
import math
import os
import platform
import shlex
import shutil
import subprocess
import sys
import tomllib
from dataclasses import dataclass
from pathlib import Path

from . import bench, calibration, champion_counts, paths, system, vm_host
from .deps import CANNOT_RUN

# The instruction-count gate. Its bar, and when to move it, are in
# GATE_FILE's comments.

GATE_FILE = Path("engine/crates/vellum_bench/count-gate.toml")


@dataclass
class Gate:
    benchmark: str  # FILE::GROUP::FUNCTION::ID, as Gungraun filters and reports it
    instructions: int
    tolerance_percent: float


@dataclass(frozen=True)
class CalibratedGate:
    profile: calibration.Profile
    rollout: Gate


def load_gate(root: Path) -> CalibratedGate:
    """Load the configured limits after observing the local measurement environment."""
    try:
        text = (root / GATE_FILE).read_text(encoding="utf-8")
        data = tomllib.loads(text)
        profile = calibration.select(
            data.get("profile", {}), str(data["fixture"]), lambda: observe_runtime(root)
        )
        if not profile.limits:
            # A profile whose verifier has not recorded its bar yet is incomplete.
            raise calibration.SetupError(
                f"verifier {profile.verifier} has no bar for fixture {profile.fixture} yet"
            )
        instructions = profile.limits.get("instructions")
        if type(instructions) is not int or instructions <= 0:
            raise ValueError("expected positive instructions")
        tolerance = float(data["tolerance_percent"])
        if not math.isfinite(tolerance) or tolerance < 0:
            raise ValueError("expected a nonnegative rollout tolerance")
        rollout = Gate(str(data["benchmark"]), instructions, tolerance)
        return CalibratedGate(profile, rollout)
    except calibration.SetupError:
        raise
    except (AttributeError, OSError, ValueError, KeyError, TypeError) as error:
        raise calibration.SetupError(f"invalid {GATE_FILE.name}: {error}") from error


def gate_cargo(gate: Gate) -> list[str]:
    """Builds and counts only the gated benchmark, printing Gungraun's JSON summary. The gate is
    a sum over a group, and Gungraun reads the filter as a wildcard pattern (`lucca_counts::decide::*`).
    """
    file = gate.benchmark.split("::")[0]
    return bench.cargo_count_bench(
        ["--bench", file, "--", "--output-format=json", gate.benchmark]
    )


# The tracked, ungated benchmark: Dandân's decisions (docs/benchmarking.md). Counted in the
# gate's run and written to the trend beside the gated count, with no bar.
TRACKED: dict[str, str] = champion_counts.TRACKED


def tracked_cargo() -> list[list[str]]:
    """Builds and counts each tracked benchmark after the gated one, as JSON, then runs
    `lucca_steps` natively for the per-deck report."""
    return [
        bench.cargo_count_bench(
            ["--bench", name.split("::")[0], "--", "--output-format=json", name]
        )
        for name in TRACKED.values()
    ] + [bench.cargo_count_bench(["--bench", champion_counts.STEPS_BENCH])]


def champion_total(out: str) -> int | None:
    """The gated count: the sum of the `decide` group's benchmarks, or None if none ran."""
    counts = champion_counts.decide_counts(out)
    return sum(counts.values()) if counts else None


def champion_lines(out: str, total: int, tracked: dict[str, int]) -> list[str]:
    """The total beside the Dandân count, then the per-deck table, as lines to print."""
    lines = [f"champion total: {total:,} instructions"]
    lines += [
        f"dandan: {n:,} instructions, tracked and not gated" for n in tracked.values()
    ]
    steps = champion_counts.steps_by_pairing(out)
    rows = champion_counts.deck_rows(champion_counts.decide_counts(out), steps)
    if not rows:
        lines.append(
            f"{champion_counts.STEPS_BENCH} reported no steps: no per-deck table"
        )
    else:
        lines += champion_counts.table(rows)
    return lines


def counted(stdout: str, benchmark: str) -> int | None:
    """The benchmark's instructions (Callgrind's `Ir`) from Gungraun's JSON lines."""
    for line in stdout.splitlines():
        if not line.startswith("{"):
            continue
        try:
            summary = json.loads(line)
        except json.JSONDecodeError:
            continue
        if f"{summary.get('module_path')}::{summary.get('id')}" != benchmark:
            continue
        for profile in summary.get("profiles", []):
            if profile.get("tool") == "Callgrind":
                return int(profile["data"]["total"]["metrics"]["Ir"]["values"]["new"])
    return None


def judge(gate: Gate, measured: int) -> tuple[bool, str]:
    """Fails a rise past the tolerance; a drop past it passes, asking for a lower bar."""
    change = 100.0 * (measured - gate.instructions) / gate.instructions
    said = f"{measured:,} instructions, {change:+.2f}% against the bar of {gate.instructions:,}"
    if change > gate.tolerance_percent:
        return False, (
            f"{said}: over the {gate.tolerance_percent}% tolerance. Make the new cost free "
            f"for these decks, or raise the bar only as {GATE_FILE.name} allows"
        )
    if change < -gate.tolerance_percent:
        return (
            True,
            f"{said}: lower `instructions` in {GATE_FILE.name} to keep the gain",
        )
    return True, said


def vm_ready() -> None:
    """Start the existing guest, or report why this verifier cannot measure."""
    error = calibration.SetupError
    if vm_host.NATIVE:
        # A Linux host counts on itself; `bench.provision_script` installs what is missing.
        return
    machine = platform.machine().lower()
    if system.WINDOWS and machine not in ("amd64", "x86_64"):
        raise error("the Windows count gate needs an x86-64 WSL distribution")
    if not system.WINDOWS and machine not in ("arm64", "aarch64"):
        raise error("the Lima count gate needs an ARM64 host")
    backend = "wsl" if system.WINDOWS else "limactl"
    if shutil.which(backend) is None:
        raise error(
            f"{backend} is missing; install it, then run `just bench-count` once"
        )
    if vm_host.status(bench.VM) is None:
        raise error(f"no {bench.VM} VM; run `just bench-count` once to create it")
    if bench.vm_ensure() != 0:
        raise error(f"could not start the {bench.VM} VM")


# The distribution packages the probe reports as `dpkg:<package>`, which a profile's sharer must
# match exactly (calibration.py). Static musl count binaries link no host C library or C compiler,
# so only Valgrind's distribution package is pinned.
PROBED_PACKAGES = ("valgrind",)


def observe_runtime(root: Path) -> dict[str, str]:
    """Read the tool versions inside the guest that actually runs the counts. A Linux host,
    except a Codex Cloud worker provisioned by `setup_codex.sh`, first installs what
    `bench.provision_script` provides, with its output kept off the probe's."""
    vm_ready()
    channel = tomllib.loads((root / "rust-toolchain.toml").read_text())["toolchain"][
        "channel"
    ]
    runner = bench.locked_version((root / "engine/Cargo.lock").read_text(), "gungraun")
    provision = ""
    if (
        vm_host.NATIVE
        and runner is not None
        and not os.environ.get("VELLUM_CODEX_HOME")
    ):
        provision = f"{{\n{bench.provision_script(channel, runner)}\n}} >&2\n"
    packages = " ".join(PROBED_PACKAGES)
    rustc = f"rustc +{shlex.quote(channel)}"
    script = f"""set -e
{provision}. /etc/os-release
if [ -f "$HOME/.cargo/env" ]; then . "$HOME/.cargo/env"; fi
printf 'guest=%s %s\\n' "$ID" "$VERSION_ID"
printf 'arch=%s\\n' "$(uname -m)"
printf 'valgrind=%s\\n' "$(valgrind --version)"
printf 'rustc=%s\\n' "$({rustc} --version)"
printf 'gungraun=%s\\n' "$(gungraun-runner --version)"
dpkg-query -W -f='{calibration.PACKAGE_PREFIX}${{Package}}=${{Version}}\\n' {packages} 2>/dev/null || true
if ! dpkg-query -W -f='${{db:Status-Status}}\\n' valgrind 2>/dev/null | grep -qx installed \\
   && [ -n "${{VELLUM_CODEX_HOME:-}}" ] \\
   && [ -f "$VELLUM_CODEX_HOME/valgrind/version" ]; then
  printf '{calibration.PACKAGE_PREFIX}valgrind=%s\\n' "$(cat "$VELLUM_CODEX_HOME/valgrind/version")"
fi
"""
    probe = subprocess.run(
        bench.vm_command(script, workdir="/"),
        cwd=vm_host.shell_host_cwd(),
        capture_output=True,
        text=True,
        check=False,
    )
    keys = ("guest", "arch", "valgrind", "rustc", "gungraun")
    observed: dict[str, str] = {}
    for line in probe.stdout.splitlines():
        key, separator, value = line.partition("=")
        if separator:
            observed[key] = value
    if probe.returncode or not all(observed.get(key) for key in keys):
        raise calibration.SetupError(
            f"could not identify tools in {bench.VM}; run `just bench-count` once"
        )
    if runner is None or runner not in observed["gungraun"].split():
        raise calibration.SetupError(
            f"{bench.VM} needs Gungraun {runner}; run `just bench-count` once"
        )
    backend = "native" if vm_host.NATIVE else "wsl" if system.WINDOWS else "lima"
    return {
        "backend": backend,
        **{key: observed[key] for key in keys},
        **{
            key: value
            for key, value in observed.items()
            if key.startswith(calibration.PACKAGE_PREFIX) and value
        },
    }


def parallel_gate_build(rollout: Gate) -> list[str]:
    """The single `cargo bench --no-run` command that builds every binary this gate run needs."""
    benches: list[str] = []
    files = [rollout.benchmark.split("::")[0]]
    files += [name.split("::")[0] for name in TRACKED.values()]
    files.append(champion_counts.STEPS_BENCH)
    for file in dict.fromkeys(files):
        benches += ["--bench", file]
    return bench.cargo_count_bench([*benches, "--no-run", "--message-format=json"])


def prebuild_command(root: Path) -> list[str]:
    """The build that a landing's run of every `counts` check does: the champion and tracked
    benchmarks, read from the gate file at `root` with no calibration.
    `vl cloud-pack` runs it so that a cloud container's count gate finds every unit built. A
    run of fewer checks builds a subset of the same units."""
    data = tomllib.loads((root / GATE_FILE).read_text(encoding="utf-8"))
    rollout = Gate(str(data["benchmark"]), 0, 0.0)
    return parallel_gate_build(rollout)


def parallel_gate_body(rollout: Gate, jobs: int) -> str:
    """Builds the needed benchmark binaries once and runs all requested Callgrind benchmarks
    (and `lucca_steps`) directly in parallel up to `jobs`, each with its own `GUNGRAUN_HOME`
    and output files so JSON lines never interleave and Cargo's lock never serializes them.
    """
    build = shlex.join(parallel_gate_build(rollout))
    lines = [
        "bins=$(",
        f"  {build} | python3 -c 'import json, sys",
        "for line in sys.stdin:",
        '  if not line.startswith("{"): continue',
        "  msg = json.loads(line)",
        '  if msg.get("reason") == "compiler-message":',
        '    sys.stderr.write(msg.get("message", {}).get("rendered") or "")',
        '  if msg.get("reason") == "compiler-artifact" and msg.get("executable"):',
        '    print(msg["target"]["name"], msg["executable"])',
        "'",
        ")",
    ]
    rollout_target = rollout.benchmark.split("::")[0]
    lines.append(
        f"rollout_bin=$(printf '%s\\n' \"$bins\" | awk '$1==\"{rollout_target}\"{{print $2}}')"
    )
    lines.append('test -n "$rollout_bin"')
    for series, name in TRACKED.items():
        variable = series.replace("-", "_")
        lines.append(
            f"{variable}_bin=$(printf '%s\\n' \"$bins\" | awk '$1==\"{name.split('::')[0]}\"{{print $2}}')"
        )
        lines.append(f'test -n "${variable}_bin"')
    lines.append(
        f"champion_steps_bin=$(printf '%s\\n' \"$bins\" | awk '$1==\"{champion_counts.STEPS_BENCH}\"{{print $2}}')"
    )
    lines.append('test -n "$champion_steps_bin"')
    lines += [
        'mkdir -p "$GUNGRAUN_HOME"',
        'out=$(mktemp -d "$GUNGRAUN_HOME/run.XXXXXX")',
        "trap 'rm -rf -- \"$out\"' EXIT",
        f"count_jobs={max(1, jobs)}",
        "cpus=$(nproc)",
        "if ((count_jobs > cpus)); then count_jobs=$cpus; fi",
        "running=0",
        "failed=0",
        "launch() {",
        '  local tag="$1"; shift',
        "  while ((running >= count_jobs)); do",
        "    wait -n || failed=1",
        "    running=$((running - 1))",
        "  done",
        '  (GUNGRAUN_HOME="$out/$tag" "$@" >"$out/$tag.stdout" 2>"$out/$tag.stderr") &',
        "  running=$((running + 1))",
        "}",
    ]
    lines.append(
        'launch rollouts "$rollout_bin" --bench --output-format=json '
        + shlex.quote(rollout.benchmark)
    )
    lines.append('launch champion_steps "$champion_steps_bin" --bench')
    for series, name in TRACKED.items():
        lines.append(
            f'launch {series} "${series.replace("-", "_")}_bin" --bench --output-format=json '
            + shlex.quote(name)
        )
    lines += [
        "while ((running > 0)); do",
        "  wait -n || failed=1",
        "  running=$((running - 1))",
        "done",
        'for f in "$out"/*.stderr; do [ -s "$f" ] && cat "$f" >&2; done',
        'for f in "$out"/*.stdout; do [ -s "$f" ] && cat "$f"; done',
        # The script's status is its last command's (avoid `exit` in Ubuntu's login shell).
        'test "$failed" = 0',
    ]
    return "\n".join(lines)


def count_gate(args: argparse.Namespace) -> int:
    # Imported here: `count_relative` builds on this module's helpers.
    from . import count_relative

    relative = getattr(args, "relative", None)
    if relative is not None:
        if args.measure or args.environment:
            bench.log("--relative takes no other option")
            return 2
        return count_relative.relative_gate(relative or None)
    try:
        if args.environment:
            print(
                json.dumps(
                    {
                        "verifier": calibration.verifier(),
                        "runtime": observe_runtime(paths.REPO),
                    }
                )
            )
            return 0
        setup = load_gate(paths.REPO)
    except (calibration.SetupError, OSError) as error:
        bench.log(str(error))
        # Ignite's `counts` family (`--measure`) needs the calibrated verdict; anyone else gets
        # the before and after counts.
        if vm_host.NATIVE and not (args.measure or args.environment):
            bench.log(
                "this Linux host has no calibration it matches, so the gate compares this"
                " checkout with the commit its work started from instead"
            )
            return count_relative.relative_gate(None)
        return CANNOT_RUN
    sharing = (
        f"{setup.profile.sharer} sharing verifier {setup.profile.verifier}'s calibration"
        if setup.profile.sharer
        else f"verifier {setup.profile.verifier}, calibration"
    )
    bench.log(f"{sharing} at {setup.profile.revision[:12]}")
    gate = setup.rollout
    code, out = bench.run_count(gate_cargo(gate), bench.GATE_NAME, then=tracked_cargo())
    if code != 0:
        return vm_host.vm_failed(code, bench.VM)
    measured = champion_total(out)
    tracked = {
        series: n
        for series, name in TRACKED.items()
        if (n := counted(out, name)) is not None
    }
    if measured is None:
        bench.log(f"Gungraun reported no count for {gate.benchmark}")
        return 2
    ok, message = judge(gate, measured)
    bench.log(f"{gate.benchmark}: {message}")
    for line in champion_lines(out, measured, tracked):
        bench.log(line)
    deck_values = champion_counts.per_step_by_deck(
        champion_counts.decide_counts(out), champion_counts.steps_by_pairing(out)
    )
    if args.measure:
        # Ignite's `counts` family judges the trend itself and files its tickets.
        Path(args.measure).write_text(
            json.dumps(
                {
                    "measured": measured,
                    "bar": gate.instructions,
                    "ok": ok,
                    "message": message,
                    "verifier": setup.profile.verifier,
                    "calibration": setup.profile.digest,
                    "tracked": tracked,
                    "decks": deck_values,
                }
            )
            + "\n"
        )
    return 0 if ok else 1


def register(sub: argparse._SubParsersAction[argparse.ArgumentParser]) -> None:
    p = sub.add_parser(
        "count-gate",
        help="fail when the gated benchmark's instruction count rises past its bar",
    )
    p.add_argument(
        "--measure",
        metavar="FILE",
        help="write the count, the bar and the verdict to FILE as JSON and leave the trend's"
        " tickets to the caller",
    )
    p.add_argument(
        "--relative",
        metavar="BASE",
        nargs="?",
        const="",
        help="on a Linux host, count BASE (by default the commit this branch started from) and"
        " this checkout and judge the change, with no calibration. A Linux host with no calibration does this without the flag",
    )
    p.add_argument(
        "--environment",
        action="store_true",
        help="print the verifier ID and guest runtime for calibration",
    )
    p.set_defaults(func=count_gate)


def main(argv: list[str]) -> int:
    """`python -m vellum_tools.count_gate count-gate ...`: the count gate without `cli.py`, so that
    Ignite's `counts` family loads only this module and the ones it declares as inputs.
    """
    parser = argparse.ArgumentParser(prog="vellum_tools.count_gate")
    register(parser.add_subparsers(dest="command", required=True))
    args = parser.parse_args(argv)
    if args.command != "count-gate":
        parser.error("only count-gate runs this way; run the others as `vl <command>`")
    return int(count_gate(args))


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
