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
    floor: int | None  # the lowest count of an ancestor measured under the same bar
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
    unrelated branch or of the same commit again is not compared with.

    The floor also counts only ancestors. Tips are not verified in commit order, so the history
    can hold a descendant's count before an older commit's, and a descendant that changed the
    benchmarked work is no floor for the commits before it."""
    previous = next((r for r in reversed(records) if is_ancestor(r.commit)), None)
    same_bar = [
        r.instructions for r in records if r.bar == bar and is_ancestor(r.commit)
    ]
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


def open_bead(label: str, store: Tickets, scoped: str | None = None) -> str | None:
    """The open ticket carrying `label`, or when `scoped` is given, the open ticket among
    those carrying `label` that has the label `scoped` or one that extends it with `:`. The
    extended form is the per-deck label that tickets filed before one ticket per measurement
    carry (`count-creep:<digest>:<deck>`)."""
    beads = store.list_issues("--label", label)
    for b in beads if isinstance(beads, list) else []:
        if not isinstance(b, dict) or b.get("status") == "closed":
            continue
        if scoped is not None:
            labels = b.get("labels")
            if not isinstance(labels, list) or not any(
                isinstance(x, str) and (x == scoped or x.startswith(scoped + ":"))
                for x in labels
            ):
                continue
        return str(b.get("id"))
    return None


@dataclass(frozen=True)
class Creep:
    """What one measurement found over its limits: the rollout total's step or drift (`total`,
    with `since`, the commit of the previous measured tip) and each deck's rise."""

    head: str
    since: str | None
    total: str | None
    decks: dict[str, str]


BENCH_FILES = (
    "engine/crates/vellum_bench/benches/lucca_counts.rs",
    "engine/crates/vellum_bench/benches/lucca_steps.rs",
)


def creep_title(c: Creep) -> str:
    if not c.decks:
        return "Win back the rollout benchmark's creeping instruction count"
    decks = (
        f"{len(c.decks)} decks"
        if len(c.decks) > 1
        else f"the {next(iter(c.decks))} deck"
    )
    return f"Win back the creeping instruction count of {decks}" + (
        " and the total" if c.total else ""
    )


def creep_body(c: Creep, verifier: str, digest: str) -> str:
    commits = rust_commits(c.since, c.head) if c.since else []
    listed = "\n".join(f"- {x}" for x in commits) or "- (none under engine/)"
    since = c.since[:12] if c.since else "the last measured tip"
    parts = [f"Verifier {verifier}, calibration {digest}."]
    if c.total:
        # `creep_baseline` reads this line back, so keep its form.
        parts.append(
            f"The count gate measured the rollout benchmark at {c.head[:12]}: {c.total}. The "
            f"gate itself still passed (tools/src/vellum_tools/count_trend.py)."
        )
    if c.decks:
        rows = "\n".join(f"- {deck}: {why}" for deck, why in c.decks.items())
        parts.append(
            f"The count gate measured the champion benchmark at {c.head[:12]}, and these "
            f"decks are over their limit while the total passes:\n{rows}"
        )
    parts.append(f"Commits under engine/ since {since}:\n{listed}")
    parts.append(
        "Find what added the instructions (`just bench-count` on both commits, then "
        "`callgrind_annotate` on the two `callgrind.rollouts.corpus.out` files in the "
        "`vellum-bench` VM) and win it back: keep paths these decks never take `#[cold]` "
        "and out of line, and avoid compiling shared code twice. For a deck, profile its "
        f"pairings with `just bench-count --bench lucca_counts` (`{BENCH_FILES[0]}`, and "
        f"`{BENCH_FILES[1]}` for the per-step counts) on both commits. If the work itself "
        "changed (`decisions_never_change` was updated), say so here and close this ticket. "
        "The rules for moving the bar are in engine/crates/vellum_bench/count-gate.toml."
    )
    return "\n\n".join(parts)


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
    known = open_bead(label, store, scoped_label)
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
) -> tuple[list[str], Creep | None]:
    """Records the count measured on the commit `head`, the verified one, files the lower-the-bar
    ticket its trend calls for and closes tickets it clears; returns lines to print and the
    total's creep finding, if any, which `report_found` files with the decks'. `head` of None
    only compares the count with the earlier ones of HEAD's ancestors."""
    path = history_path(verifier, digest)
    try:
        records = load(path.read_text()) if path.exists() else []
    except OSError:
        records = []
    if head is None:
        _, local = git("rev-parse", "HEAD")
        f = judge(records, measured, bar, proper_ancestor(local))
        return ([step_line(f)] if f.previous else []), None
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
    creep = None
    if passed and f.creep:
        creep = Creep(head, f.previous.commit if f.previous else None, f.creep, {})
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
    return lines, creep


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


# The Lucca deck series: each deck's instructions per step at every verified tip. A deck more
# than this far above its lowest since the bar last moved files a creep ticket of its own, even
# while the total passes, so one deck's slowdown is not hidden by the others' gains.
DECKS_SERIES = "champion-decks"
DECK_PERCENT = 2.0


def decks_path(verifier: str, digest: str) -> Path:
    return tracked_path(DECKS_SERIES, verifier, digest)


@dataclass(frozen=True)
class DeckRecord:
    commit: str
    bar: int
    decks: dict[str, float]


def load_decks(text: str) -> list[DeckRecord]:
    records: list[DeckRecord] = []
    for line in text.splitlines():
        try:
            d = json.loads(line)
            decks = {str(k): float(v) for k, v in d["decks"].items()}
            records.append(DeckRecord(str(d["commit"]), int(d["bar"]), decks))
        except (ValueError, KeyError, TypeError, AttributeError):
            continue
    return records


def deck_creep(
    records: list[DeckRecord],
    decks: dict[str, float],
    bar: int,
    is_ancestor: Callable[[str], bool],
) -> dict[str, str]:
    """Why each deck in `decks` is due a creep ticket: its instructions per step are more than
    [`DECK_PERCENT`] above its lowest in `records` under the same bar. As in [`judge`], only
    the records of commits that `is_ancestor` names count, so a descendant verified first is
    not the floor."""
    due: dict[str, str] = {}
    for deck, now in sorted(decks.items()):
        seen = [
            r.decks[deck]
            for r in records
            if r.bar == bar and deck in r.decks and is_ancestor(r.commit)
        ]
        if not seen:
            continue
        floor = min(seen)
        rise = 100.0 * (now - floor) / floor
        if rise > DECK_PERCENT:
            due[deck] = (
                f"{rise:+.2f}% above {floor:,.0f} instructions per step, the lowest since "
                f"the bar was set to {bar:,}: over the {DECK_PERCENT}% a deck may drift"
            )
    return due


def track_decks(
    head: str | None,
    decks: dict[str, float],
    bar: int,
    passed: bool,
    store: Tickets,
    verifier: str,
    digest: str,
) -> dict[str, str]:
    """Records each deck's instructions per step on the verified commit `head` and returns the
    decks that [`deck_creep`] names with why, while the total passes. `report_found` files
    them in one ticket."""
    path = decks_path(verifier, digest)
    try:
        records = load_decks(path.read_text()) if path.exists() else []
    except OSError:
        records = []
    _, local = git("rev-parse", "HEAD")
    due = deck_creep(records, decks, bar, proper_ancestor(head or local))
    if head is not None:
        try:
            path.parent.mkdir(parents=True, exist_ok=True)
            with path.open("a") as out:
                out.write(
                    json.dumps({"commit": head, "bar": bar, "decks": decks}) + "\n"
                )
        except OSError as e:
            print(f"count history: {e}", file=sys.stderr)
    return due if head is not None and passed else {}


def report_found(head: str | None, found: dict[str, Any], store: Tickets) -> list[str]:
    """The lines for a gate run's `--measure` file: the gated count's trend, then each tracked
    benchmark's. One measurement files at most one creep ticket, for the total and every deck
    over its limit together, so a single cause is worked once."""
    verifier, digest = str(found["verifier"]), str(found["calibration"])
    lines, creep = report_at(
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
    due: dict[str, str] = {}
    if found.get("decks"):
        due = track_decks(
            head,
            {str(k): float(v) for k, v in found["decks"].items()},
            int(found["bar"]),
            bool(found["ok"]),
            store,
            verifier,
            digest,
        )
    if head is not None and (creep or due):
        creep = Creep(
            head,
            creep.since if creep else previous_tip(head, verifier, digest),
            creep.total if creep else None,
            due,
        )
        said = file_or_comment(
            CREEP_LABEL,
            creep_title(creep),
            creep_body(creep, verifier, digest),
            "tier:high",
            store,
            digest,
        )
        if creep.total:
            lines.append(f"count creep: {creep.total}: {said}")
        for deck, why in due.items():
            lines.append(f"count creep, {deck}: {why}: {said}")
    return lines


def previous_tip(head: str, verifier: str, digest: str) -> str | None:
    """The latest earlier measured ancestor of `head` in the total's history, as the base for
    the commits a deck-only ticket lists. The record of `head` itself is not an ancestor.
    """
    path = history_path(verifier, digest)
    try:
        records = load(path.read_text()) if path.exists() else []
    except OSError:
        return None
    check = proper_ancestor(head)
    return next((r.commit for r in reversed(records) if check(r.commit)), None)


def step_line(f: Findings) -> str:
    assert f.previous is not None and f.step is not None
    return (
        f"{f.step:+.2f}% since {f.previous.commit[:12]}, the last staging tip measured "
        f"({f.previous.instructions:,})"
    )
