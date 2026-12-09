"""The instruction-count gate's trend: small rises file tickets while they are fresh.

The gate (`count_gate`, run by Ignite's `counts` family) fails only past its tolerance, and its
bar is the total since the bar last moved. Between 2026-11-11 and 2026-11-13 the count rose
from 386.0M to 393.2M (+1.85%) in steps of 0.05% to 0.64%, with nothing flagging any of them,
until one more commit failed the gate and had to win back the creep along with its own cost.

Ignite already measures each staging tip it tests, so watching the trend costs nothing. A
verifier's counts go in [`history_path`] for its current calibration, and `report_at`

- prints the change since the previous measured tip, naming the commits between them;
- files one "count creep" ticket ([`CREEP_LABEL`]) when one tested range adds more than
  [`STEP_PERCENT`], or the count sits more than [`DRIFT_PERCENT`] above the lowest it reached
  since the bar last moved, so creep made of steps too small to flag is still caught;
- files one "lower the bar" ticket ([`LOWER_LABEL`]) when the count is more than
  [`LOWER_PERCENT`] below the bar, so a gain isn't left as slack for later rises to use up.

While a ticket of either kind is open, a later finding of that kind is added to it as a comment.
When a verified count clears the finding, the trend closes open tickets whose discussion and
history show nobody has taken them up.
Nothing here fails a run: the gate's own verdict does that.
"""

from __future__ import annotations

import json
import re
import subprocess
import sys
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Callable, Protocol

from . import paths


class Tickets(Protocol):
    """The ticket store the trend files into (`ignite.rest.IgniteTickets`)."""

    def list_issues(self, *filters: str, include_closed: bool = False) -> object: ...

    def add_comment(self, issue: str, comment: str) -> tuple[int, str]: ...

    def create_issue(
        self, *, title: str, body: str, priority: str, labels: str
    ) -> tuple[int, str]: ...

    def inspect_issues(
        self, *issues: str
    ) -> tuple[int, list[dict[str, object]]] | None: ...

    def close_issues(self, sequence: int, reasons: dict[str, str]) -> bool: ...


# One tested range adding more than this files a creep ticket. Unrelated changes move the count
# by inlining and layout drift of up to about 0.05%; the steps that added up to the 2026-11-13
# failure were 0.18% to 0.64% each.
STEP_PERCENT = 0.25
# The count more than this above the lowest it reached since the bar last moved files a creep
# ticket, catching steps that are each under STEP_PERCENT.
DRIFT_PERCENT = 0.5
# The count more than this below the bar files a ticket to lower it.
LOWER_PERCENT = 0.5

CREEP_LABEL = "count-creep"
LOWER_LABEL = "count-lower"
PRIORITY = "2"


def history_path(verifier: str, digest: str) -> Path:
    return paths.cache_root() / "ci" / "counts" / verifier / f"{digest}.jsonl"


def tracked_path(series: str, verifier: str, digest: str) -> Path:
    """The counts of a tracked benchmark, which has no bar, beside the gated one's."""
    return history_path(verifier, digest).with_name(f"{series}-{digest}.jsonl")


@dataclass(frozen=True)
class Record:
    commit: str
    instructions: int
    bar: int


def load(text: str) -> list[Record]:
    records: list[Record] = []
    for line in text.splitlines():
        try:
            d = json.loads(line)
            records.append(
                Record(str(d["commit"]), int(d["instructions"]), int(d["bar"]))
            )
        except (ValueError, KeyError, TypeError):
            continue
    return records


def dump(record: Record) -> str:
    return json.dumps(
        {
            "commit": record.commit,
            "instructions": record.instructions,
            "bar": record.bar,
        }
    )


def percent(new: int, old: int) -> float:
    return 100.0 * (new - old) / old


@dataclass(frozen=True)
class Findings:
    previous: Record | None  # the latest earlier measurement of an ancestor commit
    floor: int | None  # the lowest count measured under the same bar, before this one
    step: float | None  # percent change since `previous`
    creep: str | None  # why a creep ticket is due, if one is
    lower: str | None  # why a lower-the-bar ticket is due, if one is


def judge(
    records: list[Record],
    measured: int,
    bar: int,
    is_ancestor: Callable[[str], bool],
) -> Findings:
    """What `measured` says against the earlier measurements in `records`. `is_ancestor`
    says whether a commit is a proper ancestor of the one measured, so a measurement of an
    unrelated branch or of the same commit again is not compared with."""
    previous = next((r for r in reversed(records) if is_ancestor(r.commit)), None)
    same_bar = [r.instructions for r in records if r.bar == bar]
    floor = min(same_bar) if same_bar else None
    step = percent(measured, previous.instructions) if previous else None
    creep = None
    if previous is not None and step is not None and step > STEP_PERCENT:
        creep = (
            f"{step:+.2f}% since {previous.commit[:12]} "
            f"({previous.instructions:,} to {measured:,}), over the {STEP_PERCENT}% a "
            f"single tested range may add"
        )
    elif floor is not None and percent(measured, floor) > DRIFT_PERCENT:
        creep = (
            f"{percent(measured, floor):+.2f}% above {floor:,}, the lowest count since "
            f"the bar was set to {bar:,}: over the {DRIFT_PERCENT}% drift allowed"
        )
    lower = None
    if percent(measured, bar) < -LOWER_PERCENT:
        lower = (
            f"{measured:,} instructions, {percent(measured, bar):+.2f}% against the bar of "
            f"{bar:,}"
        )
    return Findings(previous, floor, step, creep, lower)


def git(*args: str) -> tuple[int, str]:
    run = subprocess.run(
        ["git", *args], cwd=paths.REPO, capture_output=True, text=True, check=False
    )
    return run.returncode, run.stdout.strip()


def proper_ancestor(head: str) -> Callable[[str], bool]:
    def check(commit: str) -> bool:
        if commit == head:
            return False
        code, _ = git("merge-base", "--is-ancestor", commit, head)
        return code == 0

    return check


def rust_commits(old: str, new: str) -> list[str]:
    _, out = git("log", "--format=%h %s", f"{old}..{new}", "--", "engine/")
    return out.splitlines()


def open_bead(label: str, store: Tickets) -> str | None:
    beads = store.list_issues("--label", label)
    for b in beads if isinstance(beads, list) else []:
        if isinstance(b, dict) and b.get("status") != "closed":
            return str(b.get("id"))
    return None


def creep_body(head: str, why: str, f: Findings) -> str:
    commits = rust_commits(f.previous.commit, head) if f.previous else []
    listed = "\n".join(f"- {c}" for c in commits) or "- (none under engine/)"
    since = f.previous.commit[:12] if f.previous else "the last measured tip"
    return (
        f"The count gate measured the rollout benchmark at {head[:12]}: {why}. The "
        f"gate itself still passed (tools/src/vellum_tools/count_trend.py).\n\n"
        f"Commits under engine/ since {since}:\n{listed}\n\n"
        f"Find what added the instructions (`just bench-count` on both commits, then "
        f"`callgrind_annotate` on the two `callgrind.rollouts.corpus.out` files in the "
        f"`vellum-bench` VM) and win it back: keep paths these decks never take `#[cold]` "
        f"and out of line, and avoid compiling shared code twice. If the work itself "
        f"changed (`rollouts_never_change` was updated), say so here and close this ticket. "
        f"The rules for moving the bar are in engine/crates/vellum_bench/count-gate.toml."
    )


def lower_body(head: str, why: str, verifier: str) -> str:
    return (
        f"The count gate measured the rollout benchmark at {head[:12]}: {why}. Set "
        f"`profile.{verifier}.limits.instructions` in engine/crates/vellum_bench/count-gate.toml "
        f"to the count measured by that verifier on current staging (`just count-gate`). "
        f"Record the measured revision in the profile. The commit body names the old and new counts."
    )


def file_or_comment(
    label: str,
    title: str,
    body: str,
    tier: str,
    store: Tickets,
    digest: str,
) -> str:
    scoped_label = f"{label}:{digest}"
    known = open_bead(scoped_label, store)
    if known:
        code, _ = store.add_comment(known, body)
        return f"commented on {known}" if code == 0 else f"{known} is open"
    code, out = store.create_issue(
        title=title,
        body=body,
        priority=PRIORITY,
        labels=f"{label},{scoped_label},{tier}",
    )
    return f"filed {out.strip()}" if code == 0 else "ticket not filed"


def open_issue_ids(label: str, store: Tickets) -> list[str]:
    found = store.list_issues("--label", label, "--status", "open")
    if not isinstance(found, list):
        return []
    return [
        ticket["id"]
        for ticket in found
        if isinstance(ticket, dict)
        and ticket.get("status") == "open"
        and isinstance(ticket.get("id"), str)
    ]


def untouched(ticket: dict[str, object]) -> bool:
    """Use the hub's clearing rules for comments, edits and claims."""
    filer = ticket.get("created_by")
    if (
        ticket.get("status") != "open"
        or ticket.get("assignee") is not None
        or ticket.get("claimed_at") is not None
        or not isinstance(filer, str)
    ):
        return False
    automatic = (filer, "ignite-upkeep")
    comments, history = ticket.get("comments"), ticket.get("history")
    if not isinstance(comments, list) or not isinstance(history, list):
        return False
    if any(
        not isinstance(c, dict) or c.get("author") not in automatic for c in comments
    ):
        return False
    for row in history:
        if not isinstance(row, dict) or not isinstance(row.get("change"), dict):
            return False
        change = row["change"]
        status = change.get("status")
        if isinstance(status, list) and "in_progress" in status:
            return False
        release = status == ["pending_approval", "open"] and change.keys() <= {
            "status",
            "updated_at",
            "version",
        }
        if row.get("actor") not in automatic and not release:
            return False
    return True


def creep_baseline(body: str) -> int | None:
    """Read the original count in a step report or the floor in a drift report."""
    match = re.search(
        r"^The count gate measured the rollout benchmark at [^:\n]+: [+-][\d.]+% "
        r"(?:since \S+ \(([\d,]+) to [\d,]+\)|above ([\d,]+), the lowest count since )",
        body,
        re.MULTILINE,
    )
    return int((match[1] or match[2]).replace(",", "")) if match else None


def close_cleared(
    head: str, measured: int, bar: int, store: Tickets, verifier: str, digest: str
) -> list[str]:
    creep = open_issue_ids(f"{CREEP_LABEL}:{digest}", store)
    # Lowering the bar changes the calibration digest. The ticket body names its verifier.
    lower = open_issue_ids(LOWER_LABEL, store) if bar <= measured else []
    if not creep and not lower:
        return []
    snapshot = store.inspect_issues(*dict.fromkeys(creep + lower))
    if snapshot is None:
        return []
    sequence, tickets = snapshot
    reasons: dict[str, str] = {}
    prefix = f"Closed by count_trend: the count at {head} is {measured:,}"
    for ticket in tickets:
        issue, body = ticket.get("id"), ticket.get("body")
        if (
            not isinstance(issue, str)
            or not isinstance(body, str)
            or not untouched(ticket)
        ):
            continue
        baseline = creep_baseline(body) if issue in creep else None
        if baseline is not None and measured <= baseline:
            reasons[issue] = f"{prefix}, at or below {baseline:,} before the rise."
        if issue in lower and f"`profile.{verifier}.limits.instructions`" in body:
            reasons[issue] = (
                f"{prefix}, and {verifier}'s bar is at or below it at {bar:,}."
            )
    if reasons and store.close_issues(sequence, reasons):
        return [f"closed {issue}: {reason}" for issue, reason in reasons.items()]
    return []


def report_at(
    head: str | None,
    measured: int,
    bar: int,
    passed: bool,
    store: Tickets,
    verifier: str,
    digest: str,
) -> list[str]:
    """Records the count measured on the commit `head`, the verified one, and files the tickets its
    trend calls for or closes those it clears; returns lines to print. `head` of None only
    compares the count with the earlier ones of HEAD's ancestors."""
    path = history_path(verifier, digest)
    try:
        records = load(path.read_text()) if path.exists() else []
    except OSError:
        records = []
    if head is None:
        _, local = git("rev-parse", "HEAD")
        f = judge(records, measured, bar, proper_ancestor(local))
        return [step_line(f)] if f.previous else []
    f = judge(records, measured, bar, proper_ancestor(head))
    lines = [step_line(f)] if f.previous else []
    try:
        path.parent.mkdir(parents=True, exist_ok=True)
        with path.open("a") as out:
            out.write(dump(Record(head, measured, bar)) + "\n")
    except OSError as e:
        print(f"count history: {e}", file=sys.stderr)
    else:
        lines.extend(close_cleared(head, measured, bar, store, verifier, digest))
    # A failing gate files a ticket of its own.
    if passed and f.creep:
        said = file_or_comment(
            CREEP_LABEL,
            "Win back the rollout benchmark's creeping instruction count",
            f"Verifier {verifier}, calibration {digest}.\n\n"
            + creep_body(head, f.creep, f),
            "tier:high",
            store,
            digest,
        )
        lines.append(f"count creep: {f.creep}: {said}")
    if f.lower:
        said = file_or_comment(
            LOWER_LABEL,
            "Lower the count gate's bar",
            lower_body(head, f.lower, verifier),
            "tier:light",
            store,
            digest,
        )
        lines.append(f"count gate: {f.lower}: {said}")
    return lines


def track_at(
    series: str, head: str | None, measured: int, verifier: str, digest: str
) -> list[str]:
    """Records a tracked benchmark's count on the verified commit `head` and returns a line
    with its change since the last measured ancestor. It has no bar, so it files nothing.
    """
    path = tracked_path(series, verifier, digest)
    try:
        records = load(path.read_text()) if path.exists() else []
    except OSError:
        records = []
    _, local = git("rev-parse", "HEAD")
    check = proper_ancestor(head or local)
    previous = next((r for r in reversed(records) if check(r.commit)), None)
    lines = []
    if previous:
        lines.append(
            f"{series}: {percent(measured, previous.instructions):+.2f}% since "
            f"{previous.commit[:12]} ({previous.instructions:,}), tracked and not gated"
        )
    if head is not None:
        try:
            path.parent.mkdir(parents=True, exist_ok=True)
            with path.open("a") as out:
                out.write(dump(Record(head, measured, 0)) + "\n")
        except OSError as e:
            print(f"count history: {e}", file=sys.stderr)
    return lines


def report_found(head: str | None, found: dict[str, Any], store: Tickets) -> list[str]:
    """The lines for a gate run's `--measure` file: the gated count's trend, then each tracked
    benchmark's."""
    verifier, digest = str(found["verifier"]), str(found["calibration"])
    lines = report_at(
        head,
        int(found["measured"]),
        int(found["bar"]),
        bool(found["ok"]),
        store,
        verifier,
        digest,
    )
    for series, count in (found.get("tracked") or {}).items():
        lines += track_at(series, head, int(count), verifier, digest)
    return lines


def step_line(f: Findings) -> str:
    assert f.previous is not None and f.step is not None
    return (
        f"{f.step:+.2f}% since {f.previous.commit[:12]}, the last staging tip measured "
        f"({f.previous.instructions:,})"
    )
