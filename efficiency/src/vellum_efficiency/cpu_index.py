"""The fleet CPU price index and operations per landing (docs/efficiency-dashboard.md,
"Fleet CPU efficiency"): measures that need no estimate of how much work a ticket was.

Fleet CPU is split into operations that can be counted: one `ignite_records` row is one
check family or one product build, named by its part (`fleet_cpu.PARTS`), verb and family.
An operation's unit cost is its mean CPU in a week. The price index compares unit costs
between consecutive weeks over a fixed basket of operations (a chained Fisher index), so a
week of bigger or smaller tickets moves the counts but not the index. Whatever CPU per
landing the price index does not explain is the volume of operations per landing, which is
where agents running fewer tests or gates shows. The command counts, the tip rounds and the
share of landings by area of the repository say what that volume is made of.

Reads `ignite_records` (through `fleet_cpu.load_records`), `ignite_tip_rounds`, the beads'
`enact_commits` and the `commits` table's paths. Writes nothing.
"""

from __future__ import annotations

import bisect
import json
import math
import sqlite3
from collections import Counter, defaultdict
from collections.abc import Callable, Sequence
from dataclasses import dataclass
from datetime import datetime
from typing import Protocol

from .facts import Facts
from .render import table

# An operation enters the comparison of two weeks only when it ran at least this many times
# in each, so that one unusual run does not set a unit cost.
MIN_OPERATIONS = 3
# Rows of one command end close together: rows of the same machine, session and verb whose
# spans overlap or are this many seconds apart belong to one command.
COMMAND_GAP_SECONDS = 15.0
# An `ignite land` writes its rows in bursts minutes apart, so the 15-second rule split one
# landing into four commands on average: a pass waits for cores, for the integration branch's
# lease or for a long check, and a landing rebases and gates again when the branch moves. Its
# rows (class `land`, builds included) belong to one command unless this long passes with
# none running, or the session ran something else (`ignite test`, `ignite check`, a build of
# its own) in a gap longer than `COMMAND_GAP_SECONDS`, as an agent does between two landings.
# Against the daemons' own handles of 2026-12-07 to 2026-12-09 on two machines, 248 landings
# that ran checks, this counts 239: 10 landings split in two and 19 retries merged into the
# landing before them. No gap alone does better: at 300 seconds it splits 35 and merges 51.
LAND_IDLE_SECONDS = 300.0
# An `ignite check` spends minutes listing tests, which builds the test binaries: the
# session's rows in that time are `agent/build` rows and no `agent/check` row ends, so the
# 15-second rule split one check into several commands. A check command's rows (`agent/check`
# and `agent/build`) run on until this long passes with none running, or the session ran
# `ignite test` (an `agent/test` row) in a gap longer than `COMMAND_GAP_SECONDS`. A run of
# rows with no `agent/check` row (builds that `ignite test` or `ignite run` started) is not
# a check command. Against the daemon's handles on jarvis from 2026-12-08T03:00Z to
# 2026-12-09T23:00Z, this counts 100 check commands for the 96 check handles that ran a
# gate (the 15-second rule counted 363).
CHECK_IDLE_SECONDS = 300.0
# An `ignite test` writes an `agent/test` row for each family it lists, one for the run and one
# for the rerun of a failure, with product builds (`agent/build`) between them, so the
# 15-second rule counted one call as 1.6 to 1.9 commands. A test command groups its rows like
# a check command (`CHECK_IDLE_SECONDS`), with `ignite check` as the verb that ends it. The
# daemon's records carry no handle to validate against here; the matching figures are in
# docs/efficiency-dashboard.md.
# The area a landing belongs to is the one holding most of the paths its commits changed,
# matched by the first prefix that fits.
AREAS: tuple[tuple[str, str], ...] = (
    ("cards", "engine/cards/"),
    ("engine", "engine/"),
    ("client", "client/"),
    ("ignite", "ignite/"),
)
OTHER_AREA = "other"
AREA_NAMES: tuple[str, ...] = tuple(name for name, _ in AREAS) + (OTHER_AREA,)
PART_NAMES: tuple[str, ...] = ("tip", "gate", "dev", "rest")


class Record(Protocol):
    """The fields of `fleet_cpu.RecordCpu` this module reads."""

    @property
    def at(self) -> str: ...

    @property
    def part(self) -> str: ...

    @property
    def t_instructions(self) -> float: ...

    @property
    def machine(self) -> str: ...

    @property
    def session(self) -> str: ...

    @property
    def verb(self) -> str: ...

    @property
    def family(self) -> str: ...

    @property
    def started(self) -> float: ...

    @property
    def klass(self) -> str: ...


class Ticket(Protocol):
    """The fields of `fleet_cpu.TicketWork` this module reads."""

    @property
    def bead(self) -> str: ...

    @property
    def landed_at(self) -> str: ...

    @property
    def delivered(self) -> bool: ...


@dataclass
class IndexWeek:
    week: str
    t_instructions: float
    landings: int
    # Unit cost of the fixed basket, 100 in the first week shown; and the same for each part.
    price_index: float
    tip: float | None
    gate: float | None
    dev: float | None
    rest: float | None
    # Share of the week's CPU in operations that the previous week also ran.
    matched_percent: float | None
    t_instructions_per_landing: float | None
    # CPU per landing divided by the price index, 100 in the first week shown.
    volume_index: float | None
    tip_rounds: int
    checks_per_landing: float | None
    tests_per_landing: float | None
    lands_per_landing: float | None
    areas: dict[str, float]


Basket = dict[tuple[str, str, str], tuple[int, float]]


def basket(records: Sequence[Record]) -> Basket:
    """Each operation's count and total CPU in trillions of instructions."""
    counts: Counter[tuple[str, str, str]] = Counter()
    cpu: dict[tuple[str, str, str], float] = defaultdict(float)
    for rec in records:
        key = (rec.part, rec.verb, rec.family)
        counts[key] += 1
        cpu[key] += rec.t_instructions
    return {key: (counts[key], cpu[key]) for key in counts}


def fisher(
    before: Basket, after: Basket, part: str | None
) -> tuple[float, float] | None:
    """The Fisher price relative from `before` to `after` over the operations both ran at
    least `MIN_OPERATIONS` times (restricted to `part` when given), with the matched share of
    `after`'s CPU. None when no operation matches."""
    keys = [
        k
        for k, (n, _) in after.items()
        if (part is None or k[0] == part)
        and n >= MIN_OPERATIONS
        and k in before
        and before[k][0] >= MIN_OPERATIONS
    ]
    if not keys:
        return None
    old_q_new_p = old_q_old_p = new_q_new_p = new_q_old_p = 0.0
    for k in keys:
        n0, c0 = before[k]
        n1, c1 = after[k]
        p0, p1 = c0 / n0, c1 / n1
        old_q_new_p += n0 * p1
        old_q_old_p += n0 * p0
        new_q_new_p += n1 * p1
        new_q_old_p += n1 * p0
    if min(old_q_old_p, new_q_old_p) <= 0:
        return None
    total = math.fsum(c for k, (_, c) in after.items() if part is None or k[0] == part)
    matched = math.fsum(after[k][1] for k in keys)
    relative = math.sqrt((old_q_new_p / old_q_old_p) * (new_q_new_p / new_q_old_p))
    return relative, (matched / total if total > 0 else 0.0)


def end_of(rec: Record) -> float:
    return datetime.fromisoformat(rec.at.replace("Z", "+00:00")).timestamp()


def check_commands(records: Sequence[Record]) -> int:
    """How many `ignite check` commands wrote `records`: see `CHECK_IDLE_SECONDS`."""
    return agent_commands(records, "check", "test")


def test_commands(records: Sequence[Record]) -> int:
    """How many `ignite test` commands wrote `records`: see `TEST_IDLE_SECONDS`."""
    return agent_commands(records, "test", "check")


def agent_commands(records: Sequence[Record], anchor: str, other: str) -> int:
    """Commands whose rows are `agent/<anchor>` and `agent/build`, run on until
    `CHECK_IDLE_SECONDS` pass with none running or the session writes an `agent/<other>` row
    in a gap over `COMMAND_GAP_SECONDS`. A run with no `agent/<anchor>` row is no command.
    """
    # (start, end, is an anchor row) of the session's rows.
    rows: dict[tuple[str, str], list[tuple[float, float, bool]]] = defaultdict(list)
    between_rows: dict[tuple[str, str], list[float]] = defaultdict(list)
    for rec in records:
        if not rec.session or rec.klass != "agent":
            continue
        key = (rec.machine, rec.session)
        if rec.verb in (anchor, "build"):
            rows[key].append((rec.started, end_of(rec), rec.verb == anchor))
        elif rec.verb == other:
            between_rows[key].append(rec.started)
    found = 0
    for key, intervals in rows.items():
        intervals.sort()
        between = sorted(between_rows.get(key, ()))
        reach = -math.inf
        has_anchor = False
        for start, end, is_anchor in intervals:
            gap = start - reach
            if gap > CHECK_IDLE_SECONDS or (
                gap > COMMAND_GAP_SECONDS
                and bisect.bisect_left(between, start)
                > bisect.bisect_right(between, reach)
            ):
                found += has_anchor
                has_anchor = False
            has_anchor = has_anchor or is_anchor
            reach = max(reach, end)
        found += has_anchor
    return found


def land_commands(records: Sequence[Record]) -> int:
    """How many `ignite land` commands wrote `records`: see `LAND_IDLE_SECONDS`."""
    lands: dict[tuple[str, str], list[tuple[float, float]]] = defaultdict(list)
    others: dict[tuple[str, str], list[float]] = defaultdict(list)
    for rec in records:
        if not rec.session:
            continue
        key = (rec.machine, rec.session)
        if rec.klass == "land":
            lands[key].append((rec.started, end_of(rec)))
        else:
            others[key].append(rec.started)
    found = 0
    for key, intervals in lands.items():
        intervals.sort()
        between = sorted(others.get(key, ()))
        reach = -math.inf
        for start, end in intervals:
            gap = start - reach
            if gap > LAND_IDLE_SECONDS or (
                gap > COMMAND_GAP_SECONDS
                and bisect.bisect_left(between, start)
                > bisect.bisect_right(between, reach)
            ):
                found += 1
            reach = max(reach, end)
    return found


def area_of(paths: list[str]) -> str:
    counts: Counter[str] = Counter()
    for path in paths:
        counts[
            next((n for n, prefix in AREAS if path.startswith(prefix)), OTHER_AREA)
        ] += 1
    return counts.most_common(1)[0][0] if counts else OTHER_AREA


def landing_areas(db: sqlite3.Connection, facts: Facts) -> dict[str, str]:
    """Each bead's area, from the paths its landed commits changed."""
    paths = {
        str(sha): list(json.loads(str(changed)))
        for sha, changed in db.execute("SELECT sha, paths FROM commits")
    }
    found: dict[str, str] = {}
    for bead_id, bead in facts.beads.items():
        shas = str(bead.enact.get("enact_commits") or "").split()
        changed = [p for sha in shas for p in paths.get(sha, ())]
        if changed:
            found[bead_id] = area_of(changed)
    return found


def tip_rounds(db: sqlite3.Connection, lo: str, hi: str) -> int:
    (count,) = db.execute(
        """SELECT count(DISTINCT "commit" || started_at) FROM ignite_tip_rounds
        WHERE finished_at >= ? AND finished_at < ?""",
        (lo, hi),
    ).fetchone()
    return int(count)


def each_landing(count: int, landings: int) -> float | None:
    return round(count / landings, 2) if landings else None


def rounded(value: float | None, digits: int = 1) -> float | None:
    return None if value is None else round(value, digits)


def build(
    db: sqlite3.Connection,
    facts: Facts,
    records: Sequence[Record],
    tickets: Sequence[Ticket],
    buckets: list[tuple[datetime, datetime]],
    label: Callable[[datetime, datetime], str],
    iso: Callable[[datetime], str],
) -> list[IndexWeek]:
    """The price index, its parts and the volume per landing for each week in `buckets` that
    starts after the first record: a week the records cover only in part would set a base
    with too few operations and count landings whose CPU was never recorded."""
    areas = landing_areas(db, facts)
    first = min((r.at for r in records), default=None)
    weeks: list[IndexWeek] = []
    previous: Basket | None = None
    index = 100.0
    part_index: dict[str, float] = {p: 100.0 for p in PART_NAMES}
    first_per_landing: float | None = None
    for start, stop in buckets:
        lo, hi = iso(start), iso(stop)
        if first is None or lo < first:
            continue
        week_records = [r for r in records if lo <= r.at < hi]
        landed = [t for t in tickets if t.delivered and lo <= t.landed_at < hi]
        if not week_records and not landed:
            continue
        current = basket(week_records)
        matched: float | None = None
        # A part's index is shown only in a week where it can be measured: in the first
        # week when the part ran at all, and later when an operation of it matched.
        shown: dict[str, float | None] = {
            p: 100.0 if any(k[0] == p for k in current) else None for p in PART_NAMES
        }
        if previous is not None:
            step = fisher(previous, current, None)
            if step is not None:
                index *= step[0]
                matched = 100 * step[1]
            for part in PART_NAMES:
                part_step = fisher(previous, current, part)
                shown[part] = None
                if part_step is not None:
                    part_index[part] *= part_step[0]
                    shown[part] = part_index[part]
        previous = current
        cpu = sum(r.t_instructions for r in week_records)
        landings = len(landed)
        per_landing = cpu / landings if landings else None
        volume: float | None = None
        if per_landing is not None:
            if first_per_landing is None:
                first_per_landing = per_landing / (index / 100)
            volume = 100 * per_landing / (index / 100) / first_per_landing
        area_counts = Counter(areas.get(t.bead, OTHER_AREA) for t in landed)

        weeks.append(
            IndexWeek(
                label(start, stop),
                round(cpu, 1),
                landings,
                round(index, 1),
                rounded(shown["tip"]),
                rounded(shown["gate"]),
                rounded(shown["dev"]),
                rounded(shown["rest"]),
                rounded(matched),
                rounded(per_landing),
                rounded(volume),
                tip_rounds(db, lo, hi),
                each_landing(check_commands(week_records), landings),
                each_landing(test_commands(week_records), landings),
                each_landing(land_commands(week_records), landings),
                {
                    name: round(100 * area_counts[name] / landings, 1)
                    for name in AREA_NAMES
                    if landings and area_counts[name]
                },
            )
        )
    return weeks


def fmt(value: float | None, digits: int = 1) -> str:
    return "-" if value is None else f"{value:.{digits}f}"


def lines(weeks: list[IndexWeek]) -> list[str]:
    """The headline and the two weekly tables of `just efficiency cpu`."""
    if not weeks:
        return ["price index       no records in range"]
    last = weeks[-1]
    found = [
        f"price index       {last.price_index:.1f}"
        + f"   (fixed basket of operations, 100 = week of {weeks[0].week.split('..')[0]})",
        f"volume / landing  {fmt(last.volume_index)}"
        + f"   ({fmt(last.t_instructions_per_landing)} T instr per delivered landing)",
        "",
        "unit cost by week (price index; parts each 100 in the first week)",
        *table(
            ["week", "T instr", "index", "tip", "gate", "dev", "rest", "matched"],
            [
                [
                    w.week,
                    f"{w.t_instructions:.1f}",
                    f"{w.price_index:.1f}",
                    fmt(w.tip),
                    fmt(w.gate),
                    fmt(w.dev),
                    fmt(w.rest),
                    "-" if w.matched_percent is None else f"{w.matched_percent:.0f}%",
                ]
                for w in weeks
            ],
        ),
        "",
        "operations per delivered landing by week",
        *table(
            [
                "week",
                "landings",
                "T / landing",
                "volume",
                "tip rounds",
                "checks",
                "tests",
                "lands",
                "areas",
            ],
            [
                [
                    w.week,
                    w.landings,
                    fmt(w.t_instructions_per_landing),
                    fmt(w.volume_index),
                    w.tip_rounds,
                    fmt(w.checks_per_landing, 2),
                    fmt(w.tests_per_landing, 2),
                    fmt(w.lands_per_landing, 2),
                    " ".join(f"{a} {p:.0f}%" for a, p in w.areas.items()),
                ]
                for w in weeks
            ],
        ),
    ]
    return found
