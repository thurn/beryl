"""`just count-gate --relative [<base>]` counts the base commit and this checkout on the same
host, and judges the change between them. With no base it uses the commit the work started
from, where this branch meets the landing branch ([`started_from`]). It needs no calibrated
verifier. It runs only on a Linux host (`vm_host.NATIVE`), where a second checkout can be built
without sending it into a VM. It builds and counts twice, so it takes several times as long as
the calibrated gate. Tip verification still judges the calibrated bars on the fleet's verifiers.

A cloud container normally shares cygnus's calibration (`sharers` in count-gate.toml, and
calibration.py) and gets the calibrated verdict. A plain `just count-gate` on a Linux host whose
tools match no calibration, such as a container after an Ubuntu update to one of its packages,
runs the relative comparison by itself, so a ticket, a skill or a guide can say "run
`just count-gate`" for every machine and never needs a separate instruction for the cloud.
"""

from __future__ import annotations

import shutil
import subprocess
import tempfile
import tomllib
from dataclasses import dataclass, field
from pathlib import Path

from . import bench, champion_counts, paths, vm_host
from .count_gate import (
    FAMILY_DIR,
    FAMILY_STEPS,
    GATE_FILE,
    TRACKED,
    FamilyBar,
    Gate,
    Pairing,
    champion_total,
    counted,
    family_benchmark,
    judge_family,
    load_families,
    pairing,
    parallel_gate_body,
    parallel_gate_build,
)


@dataclass(frozen=True)
class Counts:
    """One side of a relative run: the rollout count, the tracked counts and each family's
    present and control counts with its pairing."""

    rollout: int
    tracked: dict[str, int]
    families: dict[str, tuple[int, int, Pairing]]
    # Each deck's instructions per step (`champion_counts.deck_rows`).
    decks: dict[str, float] = field(default_factory=dict)


def read_counts(out: str, rollout: str, families: list[str]) -> Counts | str:
    """The counts in one run's output, or what is missing from it."""
    measured = champion_total(out)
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
    decks = champion_counts.per_step_by_deck(
        champion_counts.decide_counts(out), champion_counts.steps_by_pairing(out)
    )
    return Counts(measured, tracked, found, decks)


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
    for deck, now in sorted(after.decks.items()):
        if deck in before.decks:
            was = before.decks[deck]
            lines.append(
                f"{deck}: {was:,.0f} instructions per step before, {now:,.0f} after, "
                f"{100.0 * (now - was) / was:+.3f}%"
            )
    for name, (present, control, steps) in after.families.items():
        family_ok, message = judge_family(bars[name], present, control, steps)
        was_present, was_control, _ = before.families[name]
        lines.append(f"{message}; ratio before {was_present / was_control:.3f}")
        lines.append(f"verdict {name}: {'pass' if family_ok else 'fail'}")
        ok &= family_ok
    return ok, lines


# The branches a change lands on, in the order to try them. The commit where this branch meets
# the first one that exists is the one the work started from, also after a rebase onto a newer
# tip.
LANDING_REFS = ("origin/staging", "origin/master")


def started_from() -> str | None:
    """The commit this checkout's work started from, or `None` when git cannot tell, as in a
    shallow clone that lacks the landing branch's history."""
    for ref in LANDING_REFS:
        found = subprocess.run(
            ["git", "-C", str(paths.REPO), "merge-base", "HEAD", ref],
            capture_output=True,
            text=True,
            check=False,
        )
        if found.returncode == 0 and found.stdout.strip():
            return found.stdout.strip()
    return None


def base_worktree(base: str) -> Path:
    """A detached worktree of `base` in a temporary directory, which the caller removes."""
    sha = subprocess.run(
        ["git", "-C", str(paths.REPO), "rev-parse", "--verify", f"{base}^{{commit}}"],
        capture_output=True,
        text=True,
        check=True,
    ).stdout.strip()
    tree = Path(tempfile.mkdtemp(prefix="count-base-")) / "vellum"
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


def relative_gate(base: str | None, families: list[str]) -> int:
    """Counts the rollout and each family named at `base` (by default [`started_from`]) and in
    this checkout, both on this host, and judges the change. 0 if it passes, 1 if it fails, 2
    if nothing could be judged.
    """
    if not vm_host.NATIVE:
        bench.log(
            "--relative runs only on a Linux host; a calibrated verifier runs the gate itself"
        )
        return 2
    if base is None:
        base = started_from()
        if base is None:
            refs = " or ".join(LANDING_REFS)
            bench.log(
                f"could not find where this branch meets {refs}; fetch it, or pass the commit"
                " your work started from as `--relative <base>`"
            )
            return 2
    try:
        text = (paths.REPO / GATE_FILE).read_text(encoding="utf-8")
        data = tomllib.loads(text)
        gate = Gate(str(data["benchmark"]), 0, float(data["tolerance_percent"]))
        bars = {bar.name: bar for bar in load_families(paths.REPO)}
    except (OSError, ValueError, KeyError, TypeError) as error:
        bench.log(f"invalid {GATE_FILE.name} or family file: {error}")
        return 2
    unknown = [name for name in families if name not in bars]
    if unknown:
        known = ", ".join(bars) or "none"
        bench.log(f"no bar in {FAMILY_DIR} for {', '.join(unknown)}; families: {known}")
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
