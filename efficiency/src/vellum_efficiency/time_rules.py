"""The findings rules measured in agent hours (docs/efficiency-dashboard.md, "Findings"):
queued, compile-share, repeated-command, waiting-on-person, chained-commands and
long-builds."""

from __future__ import annotations

from bisect import bisect_right
from collections import defaultdict

from . import kinds
from .finding import (
    AGENT_HOURS,
    MIN_COHORT,
    Context,
    Item,
    Rule,
    bounds,
    cohort_of,
    grouped,
    median,
    percentile,
    top,
    total_cost,
    total_saving,
    wanted,
    window_role,
)
from .timing import seconds

HOUR = 3600.0


def hours(value: float | None) -> str:
    return "unknown" if value is None else f"{value:,.1f} h"


def window_category(c: Context, category: str, by_kind: bool) -> list[Item]:
    """The hours of the range's windows in `category`, by kind of command or by role."""
    rows: list[tuple[str, str | None, float, float, float | None]] = []
    for w in c.facts.chosen(c.scope):
        found: dict[str, float] = defaultdict(float)
        for (name, kind, _), spent in w.time.items():
            if name == category:
                found[kind if by_kind else window_role(c.facts, w)] += spent / HOUR
        rows.extend((k, w.bead, v, 0.0, v) for k, v in found.items() if v > 0)
    return grouped(rows)


def queued(c: Context) -> list[Item]:
    """Time queued for cores, by kind of command."""
    return window_category(c, "queued", True)


def waiting_on_person(c: Context) -> list[Item]:
    """Time waiting on a person, by role. It is outside agent minutes, but a person's
    reply is what holds the work."""
    return window_category(c, "person", False)


def compile_share(c: Context) -> list[Item]:
    """Compile time inside commands, by kind, against each kind's 10th percentile compile
    time over the range's commands of that kind that compiled. Only the kinds the command
    kinds table marks heavy count: a light command such as `cat` or `grep` over a build log
    prints cargo's `Finished ... in` lines without compiling anything."""
    clause, given = bounds("start", c.scope)
    keep = wanted(c.facts, c.scope)
    heavy = {k.kind for k in kinds.load()[0] if k.heavy}
    calls = [
        (str(kind), float(spent) / HOUR, bead)
        for kind, spent, bead in c.db.execute(
            f"""SELECT coalesce(kind, 'other'), compile_seconds, bead FROM tool_calls
            WHERE compile_seconds IS NOT NULL{clause}""",
            given,
        )
        if keep(bead) and kind in heavy
    ]
    by_kind: dict[str, list[float]] = defaultdict(list)
    for kind, spent, _ in calls:
        by_kind[kind].append(spent)
    low = {kind: percentile(found, 0.1) for kind, found in by_kind.items()}
    return grouped(
        (
            kind,
            bead,
            spent,
            min(spent, low[kind]),
            max(spent - low[kind], 0.0),
        )
        for kind, spent, bead in calls
    )


def repeated_command(c: Context) -> list[Item]:
    """For each cohort (role and tier) and kind of shell command that the cohort's median
    ticket runs, the tickets that ran it more often than the cohort's 90th percentile, against
    the cohort's median count at each ticket's own mean duration for that command."""
    closed = [b.id for b in c.facts.closed(c.scope)]
    cohorts: dict[str, list[str]] = defaultdict(list)
    for bead in closed:
        cohorts[cohort_of(c.facts, bead)].append(bead)
    chosen = set(closed)
    counts: dict[tuple[str, str], int] = defaultdict(int)
    spent: dict[tuple[str, str], float] = defaultdict(float)
    host = " AND host = ?" if c.scope.host else ""
    provider = " AND provider = ?" if c.scope.provider else ""
    for bead, kind, start, end in c.db.execute(
        f"""SELECT bead, coalesce(kind, 'other'), start, end FROM tool_calls
        WHERE command IS NOT NULL AND bead IS NOT NULL AND end IS NOT NULL{host}{provider}""",
        [v for v in (c.scope.host, c.scope.provider) if v],
    ):
        if bead in chosen:
            key = (str(bead), str(kind))
            counts[key] += 1
            spent[key] += max(seconds(str(end)) - seconds(str(start)), 0.0) / HOUR
    kinds = sorted({kind for _, kind in counts})
    rows: list[tuple[str, str | None, float, float, float | None]] = []
    for beads in cohorts.values():
        if len(beads) < MIN_COHORT:
            continue
        for kind in kinds:
            found = [float(counts.get((b, kind), 0)) for b in beads]
            high = percentile(found, 0.9)
            middle = median(found)
            # A kind most of the cohort never runs has no usual count to repeat: a ticket
            # that ran it at all would count its whole time.
            if middle < 1:
                continue
            for bead, count in zip(beads, found):
                if count > high and count > middle:
                    took = spent[(bead, kind)]
                    reference = middle * took / count
                    rows.append((kind, bead, took, reference, took - reference))
    return grouped(rows)


def chained_commands(c: Context) -> list[Item]:
    """Time in shell commands that chain two or more heavy commands, whose parts cannot be
    timed apart. A gap in measurement, not waste: its saving is unknown."""
    clause, given = bounds("start", c.scope)
    keep = wanted(c.facts, c.scope)
    return grouped(
        (str(kind), bead, took, took, None)
        for kind, start, end, bead in c.db.execute(
            f"""SELECT coalesce(kind, 'other'), start, end, bead FROM tool_calls
            WHERE chained = 1 AND end IS NOT NULL{clause}""",
            given,
        )
        if keep(bead)
        for took in [max(seconds(str(end)) - seconds(str(start)), 0.0) / HOUR]
    )


# An agent waits on its build; one longer than this is a long build.
LONG_BUILD_SECONDS = 300.0
# The classes of a long build, from what its compile units measured (`ignite_build_units`).
COLD = "cold"
LOW_RECOMPILE = "recompile after a low crate"
RECOMPILE = "recompile"
NOT_COMPILING = "not compiling"
UNMEASURED = "unmeasured"


def build_class(
    cpu: float, cold: float | None, warm: float | None, low: int | None
) -> str:
    """A long build's class: `cold` when more than half its CPU compiled units the tree had
    never held, a recompile when more than half compiled units it had built before (`after a
    low crate` when `vellum_kernel` or a card crate was one of them), `not compiling` when the
    compiler had less than half (linking, build scripts, the recordings pack, waiting on
    Cargo's lock), and `unmeasured` without compile units."""
    if cold is None or warm is None:
        return UNMEASURED
    if cold > cpu / 2:
        return COLD
    if warm > cpu / 2:
        return LOW_RECOMPILE if low else RECOMPILE
    return NOT_COMPILING


# The hub records of a tree's own history (verbs of `ignite_records`). `seed` has the family
# `clone` or `pack`, `clean` the comma-separated cleanup passes, `tree-create` no family.
TREE_EVENTS = ("seed", "clean", "tree-create")
NO_EVENT = "no known event"
# What a cold build with no known event compiled, by the larger share of its cold CPU.
HASHES_CHANGED = "unit hashes changed"
NEW_CRATES = "crates new to the tree"


def unknown_cold(changed: float | None, new: float | None) -> str:
    """Why a cold build with no tree event before it was cold: `unit hashes changed` when more
    of its cold CPU compiled crates the tree held under another Cargo hash, `crates new to the
    tree` when more compiled crates it had never built, and `no known event` when its units
    predate the compiler wrapper's check (both are 0)."""
    changed, new = changed or 0.0, new or 0.0
    if not changed and not new:
        return NO_EVENT
    return HASHES_CHANGED if changed > new else NEW_CRATES


Events = dict[tuple[str, str], tuple[list[float], list[str]]]


def tree_events(c: Context) -> Events:
    """Each (machine, tree)'s tree events as parallel lists, the times in ascending order and
    what each was (`after seed clone`, `after clean <passes>`, `after new tree`). Events are
    read from all time, not the scope's range, so a build at the range's start still finds
    the event just before it. Trees are named per machine, so the machine is part of the key.
    """
    found: dict[tuple[str, str], list[tuple[float, str]]] = defaultdict(list)
    for machine, tree, verb, family, at in c.db.execute(
        f"""SELECT machine, tree, verb, family, at FROM ignite_records
        WHERE verb IN ({", ".join("?" for _ in TREE_EVENTS)}) AND tree IS NOT NULL
        AND tree != ''""",
        TREE_EVENTS,
    ):
        label = {
            "seed": f"after seed {family or ''}".rstrip(),
            "clean": f"after clean {family or ''}".rstrip(),
            "tree-create": "after new tree",
        }[str(verb)]
        found[(str(machine), str(tree))].append((seconds(str(at)), label))
    return {
        key: ([t for t, _ in sorted(events)], [w for _, w in sorted(events)])
        for key, events in found.items()
    }


def previous_builds(c: Context) -> Events:
    """When each build on each (machine, tree) that was not itself cold ended, as `Events` keyed
    by (machine, tree) whose labels are the products built, from all time like `tree_events`.

    A cold build is left out because it found the outputs an earlier event deleted still
    missing, so it says nothing against that event. On jarvis on 2026-12-10 a cleanup of the
    least recently built profiles at 07:04 PT was followed by two cold `rust-tests` builds,
    ending at 07:11 and 07:17, which named different packages. Counting the first of them hid the
    cleanup from the second, which was shown as `cold, no known event`."""
    found: dict[tuple[str, str], list[tuple[float, str]]] = defaultdict(list)
    for machine, tree, family, at, cpu, cold, warm, low in c.db.execute(
        """SELECT r.machine, r.tree, coalesce(r.family, r.verb), r.at, r.cpu_seconds,
        u.cold_cpu_seconds, u.warm_cpu_seconds, u.low_recompiled
        FROM ignite_records AS r LEFT JOIN ignite_build_units AS u ON u.id = r.id
        WHERE r.verb = 'build' AND r.tree IS NOT NULL AND r.tree != ''"""
    ):
        if build_class(float(cpu), cold, warm, low) == COLD:
            continue
        found[(str(machine), str(tree))].append((seconds(str(at)), str(family)))
    return {
        key: ([t for t, _ in sorted(ended)], [f for _, f in sorted(ended)])
        for key, ended in found.items()
    }


def previous_build(
    builds: Events, machine: str, tree: str, family: str, start: float
) -> float | None:
    """When the latest build of `family` in `builds` on the machine's tree that ended before
    `start` ended, or None when the tree has none."""
    times, families = builds.get((machine, tree), ([], []))
    for index in range(bisect_right(times, start) - 1, -1, -1):
        if families[index] == family:
            return times[index]
    return None


def preceding_event(
    events: Events,
    machine: str,
    tree: str | None,
    start: float,
    since: float | None = None,
) -> str:
    """What the latest event on the machine's tree at or before `start`, and after `since`,
    was, else `no known event`. An event after the build began is never its cause, and one
    before the tree's previous build of the same product is not either: that build found
    the outputs the event left."""
    times, labels = events.get((machine, tree or ""), ([], []))
    index = bisect_right(times, start)
    if not index or (since is not None and times[index - 1] <= since):
        return NO_EVENT
    return labels[index - 1]


def long_builds(c: Context) -> list[Item]:
    """Agents' builds over 5 minutes, by product and class, with a cold build's class
    followed by the tree event before it and after the tree's previous build of the same
    product, or, with no such event, by whether its cold units' hashes changed or their
    crates were new to the tree (`unknown_cold`). Reference: each at 5 minutes."""
    clause, given = bounds("r.at", c.scope, provider=False)
    keep = wanted(c.facts, c.scope)
    events: Events = tree_events(c)
    builds: Events = previous_builds(c)

    def named(
        family: object,
        machine: object,
        tree: object,
        wall: float,
        cpu: float,
        cold: float | None,
        warm: float | None,
        low: int | None,
        changed: float | None,
        new: float | None,
        at: object,
    ) -> str:
        klass = build_class(cpu, cold, warm, low)
        if klass != COLD:
            return f"{family}: {klass}"
        start = seconds(str(at)) - wall
        since = previous_build(
            builds, str(machine), str(tree or ""), str(family), start
        )
        event = preceding_event(events, str(machine), str(tree or ""), start, since)
        if event == NO_EVENT:
            event = unknown_cold(changed, new)
        return f"{family}: {klass}, {event}"

    return grouped(
        (
            named(
                family,
                machine,
                tree,
                float(wall),
                float(cpu),
                cold,
                warm,
                low,
                changed,
                new,
                at,
            ),
            ticket,
            float(wall) / HOUR,
            LONG_BUILD_SECONDS / HOUR,
            (float(wall) - LONG_BUILD_SECONDS) / HOUR,
        )
        for (
            family,
            ticket,
            machine,
            tree,
            wall,
            cpu,
            cold,
            warm,
            low,
            changed,
            new,
            at,
        ) in c.db.execute(
            f"""SELECT coalesce(r.family, r.verb), r.ticket, r.machine, r.tree,
            r.wall_seconds, r.cpu_seconds, u.cold_cpu_seconds, u.warm_cpu_seconds,
            u.low_recompiled, u.hash_changed_cpu_seconds, u.new_cpu_seconds, r.at
            FROM ignite_records AS r LEFT JOIN ignite_build_units AS u ON u.id = r.id
            WHERE r.class = 'agent' AND r.verb = 'build'
            AND r.wall_seconds > {LONG_BUILD_SECONDS}{clause}""",
            given,
        )
        if keep(ticket)
    )


def say_queued(items: list[Item]) -> str:
    return (
        f"Commands waited {hours(total_cost(items))} a week for CPU tokens, most in "
        f"{top(items)}"
    )


def say_compile_share(items: list[Item]) -> str:
    return (
        f"Commands spent {hours(total_cost(items))} a week compiling; at each kind's 10th "
        f"percentile they would spend {hours(total_saving(items))} less, most in "
        f"{top(items)}"
    )


def say_repeated_command(items: list[Item]) -> str:
    count = len({b for i in items for b in i.beads})
    return (
        f"{count} tickets ran a command more often than 90% of their cohort; at the "
        f"cohort's median count they would save {hours(total_saving(items))} a week, most "
        f"in {top(items)}"
    )


def say_waiting_on_person(items: list[Item]) -> str:
    return (
        f"Sessions waited {hours(total_cost(items))} a week on a person, most in "
        f"{top(items)} sessions"
    )


def say_chained_commands(items: list[Item]) -> str:
    count = sum(i.count for i in items)
    return (
        f"{count} chained commands took {hours(total_cost(items))} a week that cannot be "
        f"split by kind, most first named {top(items)}"
    )


def say_long_builds(items: list[Item]) -> str:
    count = sum(i.count for i in items)
    return (
        f"{count} agent builds over 5 minutes took {hours(total_cost(items))} a week, "
        f"most in {top(items)}"
    )


RULES: tuple[Rule, ...] = (
    Rule(
        "queued",
        AGENT_HOURS,
        "zero: no command waits for CPU tokens",
        queued,
        say_queued,
        "efficiency machine",
    ),
    Rule(
        "compile-share",
        AGENT_HOURS,
        "for heavy commands, the same commands at the 10th percentile compile time of the "
        "range's commands of the same kind that compiled",
        compile_share,
        say_compile_share,
        "efficiency time --by kind",
    ),
    Rule(
        "repeated-command",
        AGENT_HOURS,
        "for tickets that ran a kind of shell command more often than the 90th percentile "
        f"of their cohort (role and tier, at least {MIN_COHORT} closed tickets), the "
        "cohort's median count at the ticket's own mean duration for it; only kinds the "
        "cohort's median ticket runs at least once",
        repeated_command,
        say_repeated_command,
        "efficiency time --by kind",
    ),
    Rule(
        "waiting-on-person",
        AGENT_HOURS,
        "zero: no session waits on a person (this time is beside agent minutes, not in "
        "them)",
        waiting_on_person,
        say_waiting_on_person,
        "efficiency summary",
    ),
    Rule(
        "chained-commands",
        AGENT_HOURS,
        "unknown: chained commands are a gap in measurement, not waste",
        chained_commands,
        say_chained_commands,
        "efficiency time --by kind",
    ),
    Rule(
        "long-builds",
        AGENT_HOURS,
        "every agent build at 5 minutes or less",
        long_builds,
        say_long_builds,
        "efficiency machine",
    ),
)
