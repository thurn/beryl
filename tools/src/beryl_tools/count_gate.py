"""Judge rollout and paired present-cost instruction counts on the registered verifier.

`--relative <base>` instead counts the base commit and this checkout on the same host, and
judges the change between them. It needs no calibrated verifier, so a cloud worker, whose
machine is new in every session, can report the before and after counts a change to the
engine must give. It runs only on a Linux host (`vm_host.NATIVE`), where a second checkout
can be built without sending it into a VM. Tip verification still judges the calibrated bars
on the fleet's verifiers.
"""

from __future__ import annotations

import argparse
import json
import math
import platform
import shlex
import shutil
import subprocess
import sys
import tempfile
import tomllib
from dataclasses import dataclass
from pathlib import Path

from . import bench, calibration, paths, system, vm_host
from .deps import CANNOT_RUN

# The instruction-count gate. Its bar, and when to move it, are in
# GATE_FILE's comments.

GATE_FILE = Path("engine/crates/beryl_bench/count-gate.toml")


@dataclass
class Gate:
    benchmark: str  # FILE::GROUP::FUNCTION::ID, as Gungraun filters and reports it
    instructions: int
    tolerance_percent: float


@dataclass(frozen=True)
class CalibratedGate:
    profile: calibration.Profile
    rollout: Gate
    families: dict[str, FamilyBar]


def load_gate(root: Path) -> CalibratedGate:
    """Load the configured limits after observing the local measurement environment."""
    try:
        text = (root / GATE_FILE).read_text(encoding="utf-8")
        data = tomllib.loads(text)
        profile = calibration.select(
            data.get("profile", {}), str(data["fixture"]), lambda: observe_runtime(root)
        )
        instructions = profile.limits.get("instructions")
        if type(instructions) is not int or instructions <= 0:
            raise ValueError("expected positive rollout instructions")
        ratios = profile.limits.get("family")
        ceilings = {bar.name: bar.ratio for bar in load_families(text)}
        if not isinstance(ratios, dict) or ratios.keys() != ceilings.keys():
            raise ValueError("expected a ratio for each present-cost family")
        families = {}
        for name, ceiling in ceilings.items():
            ratio = float(ratios[name])
            if not math.isfinite(ratio) or not 0 < ratio <= ceiling:
                raise ValueError(f"{name} ratio must be positive and at most {ceiling}")
            families[name] = FamilyBar(name, ratio)
        tolerance = float(data["tolerance_percent"])
        if not math.isfinite(tolerance) or tolerance < 0:
            raise ValueError("expected a nonnegative rollout tolerance")
        rollout = Gate(str(data["benchmark"]), instructions, tolerance)
        return CalibratedGate(profile, rollout, families)
    except calibration.SetupError:
        raise
    except (AttributeError, OSError, ValueError, KeyError, TypeError) as error:
        raise calibration.SetupError(f"invalid {GATE_FILE.name}: {error}") from error


def gate_cargo(gate: Gate) -> list[str]:
    """Builds and counts only the gated benchmark, printing Gungraun's JSON summary."""
    file = gate.benchmark.split("::")[0]
    return bench.cargo_bench(
        ["--bench", file, "--", "--output-format=json", gate.benchmark]
    )


# The tracked, ungated benchmark: Dandân rollouts (docs/benchmarking.md). Counted in the gate's
# run and written to the trend beside the gated count, with no bar.
TRACKED = {"dandan": "dandan_counts::dandan_rollout::rollouts::corpus"}


def tracked_cargo() -> list[list[str]]:
    """Builds and counts each tracked benchmark after the gated one, as JSON."""
    return [
        bench.cargo_bench(
            ["--bench", name.split("::")[0], "--", "--output-format=json", name]
        )
        for name in TRACKED.values()
    ]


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


# The present-cost gate (docs/benchmarking.md, "The present-cost gate"): each family's paired
# rollouts, counted on both sides, and their pairing, run natively in the same build.
FAMILY_BENCH = "family_counts"
FAMILY_GROUP = "present_cost"
FAMILY_STEPS = "family_steps"
# Past this share of steps left out of both sums, the ratio describes too few of them.
SKIPPED_LIMIT = 0.1


@dataclass
class FamilyBar:
    name: str
    ratio: float  # the most the present side may count over the control's


@dataclass
class Pairing:
    paired: int
    skipped: int


def load_families(text: str) -> list[FamilyBar]:
    """The families with a bar, `[family.<name>] ratio = 1.25`, in the file's order."""
    data = tomllib.loads(text)
    families = data.get("family", {})
    return [FamilyBar(name, float(bar["ratio"])) for name, bar in families.items()]


def family_benchmark(side: str, name: str) -> str:
    """The family's benchmark on one side, `present` or `control`, as Gungraun names it.
    A benchmark id is a Rust identifier, so a family's hyphens become underscores."""
    return f"{FAMILY_BENCH}::{FAMILY_GROUP}::{side}::{name.replace('-', '_')}"


def family_cargo(names: list[str]) -> list[list[str]]:
    """Counts both sides of each family as Gungraun JSON, then prints their pairings."""
    counts = [
        bench.cargo_bench(
            ["--bench", FAMILY_BENCH, "--", "--output-format=json"]
            + [family_benchmark("*", name)]
        )
        for name in names
    ]
    return [*counts, bench.cargo_bench(["--bench", FAMILY_STEPS, "--", *names])]


def pairing(stdout: str, name: str) -> Pairing | None:
    """The family's steps paired and skipped, from `family_steps`' JSON line."""
    for line in stdout.splitlines():
        if not line.startswith("{"):
            continue
        try:
            found = json.loads(line)
        except json.JSONDecodeError:
            continue
        if found.get("family") == name:
            return Pairing(int(found["paired"]), int(found["skipped"]))
    return None


def judge_family(
    bar: FamilyBar, present: int, control: int, steps: Pairing
) -> tuple[bool, str]:
    """Fails a ratio over the bar, or more than a tenth of the steps left out."""
    ratio = present / control
    total = steps.paired + steps.skipped
    share = steps.skipped / total if total else 1.0
    said = (
        f"family {bar.name}: {present:,} instructions with the family, {control:,} on the "
        f"controls, ratio {ratio:.3f} against the bar of {bar.ratio}; {steps.paired:,} steps "
        f"paired, {steps.skipped:,} skipped ({100 * share:.1f}%)"
    )
    if share > SKIPPED_LIMIT:
        return False, (
            f"{said}: over a tenth of the steps skipped, so the ratio says little. Make the "
            f"control offer the choices the family's positions do"
        )
    if ratio > bar.ratio:
        return (
            False,
            f"{said}: over the bar. Make the mechanism cheaper while it is in play",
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


def observe_runtime(root: Path) -> dict[str, str]:
    """Read the tool versions inside the guest that actually runs the counts."""
    vm_ready()
    channel = tomllib.loads((root / "rust-toolchain.toml").read_text())["toolchain"][
        "channel"
    ]
    runner = bench.locked_version((root / "engine/Cargo.lock").read_text(), "gungraun")
    script = f"""set -e
. /etc/os-release
if [ -f "$HOME/.cargo/env" ]; then . "$HOME/.cargo/env"; fi
printf 'guest=%s %s\\n' "$ID" "$VERSION_ID"
printf 'arch=%s\\n' "$(uname -m)"
printf 'valgrind=%s\\n' "$(valgrind --version)"
printf 'libc=%s\\n' "$(getconf GNU_LIBC_VERSION)"
printf 'cc=%s\\n' "$(cc -dumpfullversion)"
printf 'rustc=%s\\n' "$(rustc +{shlex.quote(channel)} --version)"
printf 'gungraun=%s\\n' "$(gungraun-runner --version)"
"""
    probe = subprocess.run(
        bench.vm_command(script, workdir="/"),
        cwd=vm_host.shell_host_cwd(),
        capture_output=True,
        text=True,
        check=False,
    )
    keys = ("guest", "arch", "valgrind", "libc", "cc", "rustc", "gungraun")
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
    }


def parallel_gate_build(rollout: Gate | None, families: list[str]) -> list[str]:
    """The single `cargo bench --no-run` command that builds every binary this gate run needs."""
    benches: list[str] = []
    if rollout is not None:
        benches += ["--bench", rollout.benchmark.split("::")[0]]
        for name in TRACKED.values():
            benches += ["--bench", name.split("::")[0]]
    if families:
        benches += ["--bench", FAMILY_BENCH, "--bench", FAMILY_STEPS]
    return bench.cargo_bench([*benches, "--no-run", "--message-format=json"])


def parallel_gate_body(rollout: Gate | None, families: list[str], jobs: int) -> str:
    """Builds the needed benchmark binaries once and runs all requested Callgrind benchmarks
    (and `family_steps`) directly in parallel up to `jobs`, each with its own `GUNGRAUN_HOME`
    and output files so JSON lines never interleave and Cargo's lock never serializes them.
    """
    build = shlex.join(parallel_gate_build(rollout, families))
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
    rollout_target = rollout.benchmark.split("::")[0] if rollout is not None else None
    if rollout_target is not None:
        lines.append(
            f"rollout_bin=$(printf '%s\\n' \"$bins\" | awk '$1==\"{rollout_target}\"{{print $2}}')"
        )
        lines.append('test -n "$rollout_bin"')
        for series, name in TRACKED.items():
            lines.append(
                f"{series}_bin=$(printf '%s\\n' \"$bins\" | awk '$1==\"{name.split('::')[0]}\"{{print $2}}')"
            )
            lines.append(f'test -n "${series}_bin"')
    if families:
        lines.append(
            f"family_bin=$(printf '%s\\n' \"$bins\" | awk '$1==\"{FAMILY_BENCH}\"{{print $2}}')"
        )
        lines.append(
            f"steps_bin=$(printf '%s\\n' \"$bins\" | awk '$1==\"{FAMILY_STEPS}\"{{print $2}}')"
        )
        lines.append('test -n "$family_bin" && test -n "$steps_bin"')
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
    if rollout is not None:
        lines.append(
            'launch rollouts "$rollout_bin" --bench --output-format=json '
            + shlex.quote(rollout.benchmark)
        )
    for series, name in TRACKED.items():
        if rollout is not None:
            lines.append(
                f'launch {series} "${series}_bin" --bench --output-format=json '
                + shlex.quote(name)
            )
    if families:
        lines.append(
            'launch steps "$steps_bin" --bench '
            + " ".join(shlex.quote(name) for name in families)
        )
        for name in families:
            for side in ("present", "control"):
                tag = shlex.quote(f"{name}-{side}")
                target = shlex.quote(family_benchmark(side, name))
                lines.append(
                    f'launch {tag} "$family_bin" --bench --output-format=json {target}'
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


def judge_families_output(
    names: list[str], bars: dict[str, FamilyBar], out: str
) -> int:
    """Judges each family in `names` from `out`, printing its line and verdict."""
    failed = False
    for name in names:
        present = counted(out, family_benchmark("present", name))
        control = counted(out, family_benchmark("control", name))
        found = pairing(out, name)
        if present is None or control is None or found is None:
            bench.log(
                f"Gungraun or {FAMILY_STEPS} reported nothing for the family {name}"
            )
            return 2
        if present <= 0 or control <= 0:
            bench.log(
                f"family {name}: expected instructions on both sides, "
                f"got {present:,} with the family and {control:,} on the controls"
            )
            return 2
        ok, message = judge_family(bars[name], present, control, found)
        bench.log(message)
        # One line per family that the Ignite adapter reads (`VERDICT` in ignite/rest.py).
        bench.log(f"verdict {name}: {'pass' if ok else 'fail'}")
        failed |= not ok
    return 1 if failed else 0


def family_gate(names: list[str], bars: dict[str, FamilyBar]) -> int:
    """Counts each family named and judges it against its bar: 0 if all pass."""
    unknown = [name for name in names if name not in bars]
    if unknown:
        known = ", ".join(bars) or "none"
        bench.log(
            f"no bar in {GATE_FILE.name} for {', '.join(unknown)}; families: {known}"
        )
        return 2
    build = parallel_gate_build(None, names)
    body = parallel_gate_body(None, names, bench.count_jobs())
    code, out = bench.run_count(build, bench.GATE_NAME, body=body)
    if code != 0:
        return vm_host.vm_failed(code, bench.VM)
    return judge_families_output(names, bars, out)


# The subgame measurement (`beryl_bench::subgame`): instructions per rollout step inside a
# subgame against a plain game, both in the `Large` layout. It reports; it has no bar, since
# the plan asks for the numbers and a subgame is a game of its own.
SUBGAME_BENCH = "subgame_counts"
SUBGAME_STEPS = "subgame_steps"


def subgame_report() -> int:
    """Counts both sides, divides by the steps `subgame_steps` printed, and reports the ratio."""
    counts = bench.cargo_bench(["--bench", SUBGAME_BENCH, "--", "--output-format=json"])
    steps = bench.cargo_bench(["--bench", SUBGAME_STEPS])
    code, out = bench.run_count(counts, bench.GATE_NAME, then=[steps])
    if code != 0:
        return vm_host.vm_failed(code, bench.VM)
    sub = counted(out, f"{SUBGAME_BENCH}::subgame_cost::in_subgame::steps")
    plain = counted(out, f"{SUBGAME_BENCH}::subgame_cost::in_plain_game::steps")
    found = None
    for line in out.splitlines():
        if line.startswith("{") and "subgame_steps" in line:
            found = json.loads(line)
    if sub is None or plain is None or found is None:
        bench.log(
            "Gungraun or subgame_steps reported nothing for the subgame measurement"
        )
        return 2
    per_sub = sub / found["subgame_steps"]
    per_plain = plain / found["plain_steps"]
    bench.log(
        f"subgame: {sub:,} instructions in {found['subgame_steps']:,} steps "
        f"({per_sub:,.0f} a step) from {found['subgame_positions']} positions; plain: "
        f"{plain:,} in {found['plain_steps']:,} steps ({per_plain:,.0f} a step) from "
        f"{found['plain_positions']} positions; ratio {per_sub / per_plain:.3f}"
    )
    return 0


@dataclass(frozen=True)
class Counts:
    """One side of a relative run: the rollout count, the tracked counts and each family's
    present and control counts with its pairing."""

    rollout: int
    tracked: dict[str, int]
    families: dict[str, tuple[int, int, Pairing]]


def read_counts(out: str, rollout: str, families: list[str]) -> Counts | str:
    """The counts in one run's output, or what is missing from it."""
    measured = counted(out, rollout)
    if measured is None:
        return f"Gungraun reported no count for {rollout}"
    found: dict[str, tuple[int, int, Pairing]] = {}
    for name in families:
        present = counted(out, family_benchmark("present", name))
        control = counted(out, family_benchmark("control", name))
        steps = pairing(out, name)
        if present is None or control is None or steps is None:
            return f"Gungraun or {FAMILY_STEPS} reported nothing for the family {name}"
        if present <= 0 or control <= 0:
            return (
                f"family {name}: expected instructions on both sides, got {present:,} with "
                f"the family and {control:,} on the controls"
            )
        found[name] = (present, control, steps)
    tracked = {
        series: n
        for series, name in TRACKED.items()
        if (n := counted(out, name)) is not None
    }
    return Counts(measured, tracked, found)


def judge_relative(
    gate: Gate, bars: dict[str, FamilyBar], before: Counts, after: Counts
) -> tuple[bool, list[str]]:
    """Judges the change from `before` to `after`. The rollout fails a rise past the gate's
    tolerance, as the calibrated gate does against its bar. A family fails as
    [`judge_family`] says, on the after side alone, and its before ratio is printed beside it.
    """
    change = 100.0 * (after.rollout - before.rollout) / before.rollout
    ok = change <= gate.tolerance_percent
    said = (
        f"{gate.benchmark}: {before.rollout:,} instructions before, {after.rollout:,} after, "
        f"{change:+.3f}%"
    )
    lines = [
        (
            said
            if ok
            else f"{said}: over the {gate.tolerance_percent}% tolerance. Make the new cost free "
            f"for these decks"
        )
    ]
    for series, name in TRACKED.items():
        if series in before.tracked and series in after.tracked:
            was, now = before.tracked[series], after.tracked[series]
            lines.append(
                f"{name}: {was:,} before, {now:,} after, {100.0 * (now - was) / was:+.3f}%,"
                " tracked and not gated"
            )
    for name, (present, control, steps) in after.families.items():
        family_ok, message = judge_family(bars[name], present, control, steps)
        was_present, was_control, _ = before.families[name]
        lines.append(f"{message}; ratio before {was_present / was_control:.3f}")
        lines.append(f"verdict {name}: {'pass' if family_ok else 'fail'}")
        ok &= family_ok
    return ok, lines


def base_worktree(base: str) -> Path:
    """A detached worktree of `base` in a temporary directory, which the caller removes."""
    sha = subprocess.run(
        ["git", "-C", str(paths.REPO), "rev-parse", "--verify", f"{base}^{{commit}}"],
        capture_output=True,
        text=True,
        check=True,
    ).stdout.strip()
    tree = Path(tempfile.mkdtemp(prefix="count-base-")) / "beryl"
    subprocess.run(
        [
            "git",
            "-C",
            str(paths.REPO),
            "worktree",
            "add",
            "--quiet",
            "--detach",
            str(tree),
            sha,
        ],
        check=True,
    )
    return tree


def remove_worktree(tree: Path) -> None:
    subprocess.run(
        ["git", "-C", str(paths.REPO), "worktree", "remove", "--force", str(tree)],
        capture_output=True,
        check=False,
    )
    shutil.rmtree(tree.parent, ignore_errors=True)


def relative_gate(base: str, families: list[str]) -> int:
    """Counts the rollout and each family named at `base` and in this checkout, both on this
    host, and judges the change. 0 if it passes, 1 if it fails, 2 if nothing could be judged.
    """
    if not vm_host.NATIVE:
        bench.log(
            "--relative runs only on a Linux host; a calibrated verifier runs the gate itself"
        )
        return 2
    try:
        text = (paths.REPO / GATE_FILE).read_text(encoding="utf-8")
        data = tomllib.loads(text)
        gate = Gate(str(data["benchmark"]), 0, float(data["tolerance_percent"]))
        bars = {bar.name: bar for bar in load_families(text)}
    except (OSError, ValueError, KeyError, TypeError) as error:
        bench.log(f"invalid {GATE_FILE.name}: {error}")
        return 2
    unknown = [name for name in families if name not in bars]
    if unknown:
        known = ", ".join(bars) or "none"
        bench.log(
            f"no bar in {GATE_FILE.name} for {', '.join(unknown)}; families: {known}"
        )
        return 2
    build = parallel_gate_build(gate, families)
    body = parallel_gate_body(gate, families, bench.count_jobs())
    try:
        tree = base_worktree(base)
    except subprocess.CalledProcessError as error:
        bench.log(f"could not check out {base}: {error}")
        return 2
    try:
        # Both sides build in the gate's target dir. Its owner changes between them, so Cargo
        # rebuilds only the workspace's own crates for the second side, not the dependencies.
        bench.log(f"counting {base} in {tree}")
        code, out_before = bench.run_count(build, bench.GATE_NAME, body=body, root=tree)
    finally:
        remove_worktree(tree)
    if code != 0:
        return vm_host.vm_failed(code, bench.VM)
    bench.log("counting this checkout")
    code, out_after = bench.run_count(build, bench.GATE_NAME, body=body)
    if code != 0:
        return vm_host.vm_failed(code, bench.VM)
    before = read_counts(out_before, gate.benchmark, families)
    after = read_counts(out_after, gate.benchmark, families)
    for side, found in (("before", before), ("after", after)):
        if isinstance(found, str):
            bench.log(f"{side}: {found}")
            return 2
    assert isinstance(before, Counts) and isinstance(after, Counts)
    ok, lines = judge_relative(gate, bars, before, after)
    for line in lines:
        bench.log(line)
    return 0 if ok else 1


def count_gate(args: argparse.Namespace) -> int:
    relative = getattr(args, "relative", None)
    if relative is not None:
        if args.subgame or args.measure or args.environment:
            bench.log("--relative takes only --family")
            return 2
        return relative_gate(relative, args.family or [])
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
        return CANNOT_RUN
    bench.log(
        f"verifier {setup.profile.verifier}, calibration at {setup.profile.revision[:12]}"
    )
    if args.subgame:
        return subgame_report()
    families: list[str] = args.family or []
    include_rollouts = args.measure is not None or not families
    if families and not include_rollouts:
        return family_gate(families, setup.families)
    if families:
        unknown = [name for name in families if name not in setup.families]
        if unknown:
            known = ", ".join(setup.families) or "none"
            bench.log(
                f"no bar in {GATE_FILE.name} for {', '.join(unknown)}; families: {known}"
            )
            return 2
    gate = setup.rollout
    if families:
        build = parallel_gate_build(gate, families)
        body = parallel_gate_body(gate, families, bench.count_jobs())
        code, out = bench.run_count(build, bench.GATE_NAME, body=body)
    else:
        code, out = bench.run_count(
            gate_cargo(gate), bench.GATE_NAME, then=tracked_cargo()
        )
    if code != 0:
        return vm_host.vm_failed(code, bench.VM)
    measured = counted(out, gate.benchmark)
    tracked = {
        series: n
        for series, name in TRACKED.items()
        if (n := counted(out, name)) is not None
    }
    for series, n in tracked.items():
        bench.log(f"{TRACKED[series]}: {n:,} instructions, tracked and not gated")
    if measured is None:
        bench.log(f"Gungraun reported no count for {gate.benchmark}")
        return 2
    ok, message = judge(gate, measured)
    bench.log(f"{gate.benchmark}: {message}")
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
                }
            )
            + "\n"
        )
    family_code = (
        judge_families_output(families, setup.families, out) if families else 0
    )
    if family_code == 2:
        return 2
    return 0 if (ok and family_code == 0) else 1


def register(sub: argparse._SubParsersAction[argparse.ArgumentParser]) -> None:
    p = sub.add_parser(
        "count-gate",
        help="fail when the gated benchmark's instruction count rises past its bar",
    )
    p.add_argument(
        "--family",
        action="append",
        help="gate this family's present cost instead (`[family.<name>]` in count-gate.toml);"
        " repeat for several",
    )
    p.add_argument(
        "--subgame",
        action="store_true",
        help="report a rollout step's cost inside a subgame against a plain game, in `Large`",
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
        const="HEAD",
        help="on a Linux host, count BASE (default HEAD) and this checkout and judge the change,"
        " with no calibration; counts the rollout and each --family",
    )
    p.add_argument(
        "--environment",
        action="store_true",
        help="print the verifier ID and guest runtime for calibration",
    )
    p.set_defaults(func=count_gate)


def main(argv: list[str]) -> int:
    """`python -m beryl_tools.count_gate count-gate ...`: the count gate without `cli.py`, so that
    Ignite's `counts` family loads only this module and the ones it declares as inputs.
    """
    parser = argparse.ArgumentParser(prog="beryl_tools.count_gate")
    register(parser.add_subparsers(dest="command", required=True))
    args = parser.parse_args(argv)
    if args.command != "count-gate":
        parser.error("only count-gate runs this way; run the others as `by <command>`")
    return int(count_gate(args))


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
