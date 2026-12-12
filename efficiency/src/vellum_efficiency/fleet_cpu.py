"""Fleet CPU efficiency per unit of delivered work (docs/efficiency-dashboard.md,
"CPU accounting"): all `ignite_records` CPU measured in trillions of instructions retired
(converting CPU-seconds-only machines at their measured or the fleet's instructions-per-second
rate), divided by delivered work in estimated agent-hours (`estimate_minutes / 60`, excluding
repairs, faults and vizier rounds), decomposed into tip verification, the landing gate, the
development loop and the rest. `just efficiency cpu` leads with `cpu_index`, the measures
that need no estimate, and reports this one below them because whoever files a ticket sets its
estimate.
"""

from __future__ import annotations

import bisect
import sqlite3
from collections import defaultdict
from dataclasses import asdict, dataclass
from datetime import datetime, timedelta, timezone

from . import cpu_index, ticket_ids
from .facts import Facts
from .metrics import Points
from .render import Result, describe, table
from .rollups import day_of
from .scope import Scope

TRILLION = 1e12
BILLION = 1e9
# Fallback instructions per CPU second used only when a store has no instruction records at all.
DEFAULT_INSTRUCTIONS_PER_SECOND = 8.3e9
# Default pre-work size in minutes for a delivered ticket with no `estimate_minutes`, matching
# the empirical CPU of unestimated non-repair tickets (~0.4x an estimated ticket's CPU).
DEFAULT_ESTIMATE_MINUTES = 30.0
# An `agent/build` record that ends within this many seconds before (or overlapping) an
# `agent/check` record in the same `(machine, session)` belongs to the landing gate.
GATE_BUILD_GAP_SECONDS = 15.0
# Landed tickets carrying any of these labels spend CPU without delivering feature or bug work.
EXCLUDED_LABELS: frozenset[str] = frozenset(
    {"regression", "justiciar", "fault", "vizier", "role:vizier"}
)
PARTS: tuple[tuple[str, str], ...] = (
    ("tip", "tip verification"),
    ("gate", "landing gate (ignite land + ignite check)"),
    ("dev", "development loop (ignite test + other builds)"),
    ("rest", "rest (idle, batch, other)"),
)
MAX_TREND_WEEKS = 8


def parse_utc(moment: str) -> datetime:
    parsed = datetime.fromisoformat(moment.replace("Z", "+00:00"))
    return parsed if parsed.tzinfo is not None else parsed.replace(tzinfo=timezone.utc)


def parse_epoch(moment: str) -> float:
    return parse_utc(moment).timestamp()


def format_iso(moment: datetime) -> str:
    return (
        moment.astimezone(timezone.utc)
        .isoformat(timespec="seconds")
        .replace("+00:00", "Z")
    )


def instruction_rates(db: sqlite3.Connection) -> tuple[dict[str, float], float]:
    """Per-machine instructions per CPU second for machines that report instructions, and the
    fleet-wide rate across all such records.

    The rates come from `build` rows only. A build's compiler processes live long enough for
    the sampler to see them, but a `nextest` row's test processes often start and exit between
    two readings, so its instructions are undercounted (see `record_t_instructions`). Learning
    the rate from those rows would lower the very threshold that detects them. A store with no
    `build` rows that report instructions falls back to all rows that do."""
    for verb_clause in ("AND verb = 'build'", ""):
        machine_rates: dict[str, float] = {}
        total_instr = 0.0
        total_cpu = 0.0
        for machine, instr, cpu_s in db.execute(
            f"""SELECT machine, sum(instructions), sum(cpu_seconds)
            FROM ignite_records
            WHERE instructions IS NOT NULL AND instructions > 0 AND cpu_seconds > 0
            {verb_clause}
            GROUP BY machine"""
        ):
            i_val = float(instr)
            c_val = float(cpu_s)
            machine_rates[str(machine)] = i_val / c_val
            total_instr += i_val
            total_cpu += c_val
        if total_cpu > 0:
            return machine_rates, total_instr / total_cpu
    return {}, DEFAULT_INSTRUCTIONS_PER_SECOND


# A row whose instructions are below this share of what its CPU seconds would retire at the
# machine's rate is treated as having no instructions.
UNDERCOUNT_SHARE = 0.5


def record_t_instructions(
    machine: str,
    cpu_seconds: float,
    instructions: float | None,
    machine_rates: dict[str, float],
    fleet_rate: float,
) -> tuple[float, bool]:
    """Instructions retired in trillions for one `ignite_records` row, and whether it was
    converted from `cpu_seconds`. Instructions below `UNDERCOUNT_SHARE` of `cpu_seconds` times
    the machine's rate are an undercount (macOS gives no total for reaped children, and the
    process-group sampler misses short-lived test processes), so they are converted too.
    """
    rate = machine_rates.get(machine, fleet_rate)
    if instructions is not None and instructions > 0:
        if cpu_seconds <= 0 or instructions >= UNDERCOUNT_SHARE * cpu_seconds * rate:
            return instructions / TRILLION, False
    if cpu_seconds <= 0:
        return 0.0, False
    return (cpu_seconds * rate) / TRILLION, True


def check_intervals(
    db: sqlite3.Connection,
) -> dict[tuple[str, str], tuple[list[float], list[tuple[float, float]]]]:
    """Merged `[start, end]` intervals (epoch seconds) of `agent/check` records per
    `(machine, session)`, where `start = at - wall_seconds - queued_seconds`."""
    raw: dict[tuple[str, str], list[tuple[float, float]]] = defaultdict(list)
    for machine, session, at, wall_s, queued_s in db.execute(
        """SELECT machine, session, at, wall_seconds, queued_seconds
        FROM ignite_records
        WHERE class = 'agent' AND verb = 'check' AND session IS NOT NULL"""
    ):
        end = parse_epoch(str(at))
        start = end - float(wall_s) - float(queued_s)
        raw[(str(machine), str(session))].append((start, end))
    found: dict[tuple[str, str], tuple[list[float], list[tuple[float, float]]]] = {}
    for key, intervals in raw.items():
        intervals.sort()
        merged: list[tuple[float, float]] = []
        for start, end in intervals:
            if merged and start <= merged[-1][1] + GATE_BUILD_GAP_SECONDS:
                merged[-1] = (merged[-1][0], max(merged[-1][1], end))
            else:
                merged.append((start, end))
        found[key] = ([s for s, _ in merged], merged)
    return found


def is_gate_build(
    machine: str,
    session: str | None,
    at: str,
    wall_seconds: float,
    queued_seconds: float,
    checks: dict[tuple[str, str], tuple[list[float], list[tuple[float, float]]]],
) -> bool:
    if not session:
        return False
    entry = checks.get((machine, session))
    if entry is None:
        return False
    starts, merged = entry
    end = parse_epoch(at)
    start = end - wall_seconds - queued_seconds
    idx = bisect.bisect_right(starts, end + GATE_BUILD_GAP_SECONDS) - 1
    return idx >= 0 and merged[idx][1] >= start


def classify_record(
    cls: str,
    verb: str,
    machine: str,
    session: str | None,
    at: str,
    wall_seconds: float,
    queued_seconds: float,
    checks: dict[tuple[str, str], tuple[list[float], list[tuple[float, float]]]],
) -> str:
    """Bucket an `ignite_records` row into `tip`, `gate`, `dev` or `rest`."""
    if cls == "tip":
        return "tip"
    if cls == "land" or (cls == "agent" and verb == "check"):
        return "gate"
    if cls == "agent" and verb == "build":
        return (
            "gate"
            if is_gate_build(machine, session, at, wall_seconds, queued_seconds, checks)
            else "dev"
        )
    if cls == "agent" and verb == "test":
        return "dev"
    return "rest"


class SessionAttributor:
    """Attributes `ignite_records` rows with no `ticket` to a stored bead ID via `windows`
    (from each session's `ignite start` commands) and `beads.enact_session`."""

    def __init__(self, db: sqlite3.Connection) -> None:
        self.aliases: dict[str, str] = {
            str(alias): str(bead)
            for alias, bead in db.execute("SELECT alias, bead FROM ticket_aliases")
        }
        self.windows: dict[str, list[tuple[str, str, str]]] = defaultdict(list)
        for session, start, end, bead in db.execute(
            """SELECT session, start, coalesce(end, '9999'), bead
            FROM windows WHERE kind = 'bead' AND bead IS NOT NULL
            ORDER BY start"""
        ):
            self.windows[str(session)].append((str(start), str(end), str(bead)))
        self.enact_sessions: dict[str, list[tuple[str, str, str]]] = defaultdict(list)
        for bead, session, started, closed in db.execute(
            """SELECT id, json_extract(enact, '$.enact_session'), started_at, closed_at
            FROM beads WHERE json_extract(enact, '$.enact_session') IS NOT NULL"""
        ):
            self.enact_sessions[str(session)].append(
                (str(started or ""), str(closed or "9999"), str(bead))
            )

    def resolve(self, ticket: str) -> str:
        return self.aliases.get(ticket, ticket)

    def ticket_of(
        self,
        ticket: str | None,
        session: str | None,
        at: str,
        wall_seconds: float,
        queued_seconds: float,
    ) -> str | None:
        """The stored bead ID for one record, using the record's start time
        (`at - wall_seconds - queued_seconds`) when matching session windows."""
        if ticket:
            return self.resolve(ticket)
        if not session:
            return None
        started = format_iso(
            parse_utc(at) - timedelta(seconds=wall_seconds + queued_seconds)
        )
        for win_start, win_end, bead in self.windows.get(session, ()):
            if win_start <= started <= win_end or win_start <= at <= win_end:
                return bead
        candidates = self.enact_sessions.get(session, ())
        if len(candidates) == 1:
            return candidates[0][2]
        for s_start, s_end, bead in candidates:
            if s_start <= started <= s_end or s_start <= at <= s_end:
                return bead
        return None


@dataclass(frozen=True)
class TicketWork:
    id: str
    bead: str
    landed_at: str
    work_hours: float
    delivered: bool
    has_estimate: bool


def load_tickets(
    db: sqlite3.Connection, facts: Facts, scope: Scope
) -> list[TicketWork]:
    """Every landed `ignite_tickets` row matching `scope`'s ticket cohort (if any), with its
    delivered-work weight in estimated agent-hours."""
    chosen = facts.cohort(scope)
    has_est_col = any(
        r[1] == "estimate_minutes"
        for r in db.execute("PRAGMA table_info(ignite_tickets)")
    )
    est_expr = "estimate_minutes" if has_est_col else "NULL"
    aliases = {
        str(alias): str(bead)
        for alias, bead in db.execute("SELECT alias, bead FROM ticket_aliases")
    }
    found: list[TicketWork] = []
    for tid, landed_at, repair, est_col in db.execute(
        f"SELECT id, landed_at, repair, {est_expr} FROM ignite_tickets "
        "WHERE landed_at IS NOT NULL ORDER BY landed_at"
    ):
        stored = aliases.get(str(tid)) or ticket_ids.stored(db, str(tid))
        if chosen is not None and stored not in chosen:
            continue
        bead = facts.beads.get(stored)
        labels = bead.labels if bead is not None else frozenset()
        delivered = not bool(repair) and not bool(labels & EXCLUDED_LABELS)
        raw_est = est_col
        if raw_est is None and bead is not None:
            raw_est = bead.enact.get("estimate_minutes")
        has_est = isinstance(raw_est, (int, float)) and float(raw_est) > 0
        minutes = float(raw_est) if has_est else DEFAULT_ESTIMATE_MINUTES
        found.append(
            TicketWork(
                str(tid),
                stored,
                str(landed_at),
                minutes / 60.0,
                delivered,
                has_est,
            )
        )
    return found


@dataclass(frozen=True)
class RecordCpu:
    at: str
    part: str
    t_instructions: float
    converted: bool
    # What `cpu_index` needs to name the operation and to group a command's rows.
    machine: str = ""
    session: str = ""
    verb: str = ""
    family: str = ""
    started: float = 0.0
    # The record's class: `land` for every row an `ignite land` wrote, builds included.
    klass: str = ""


def load_records(
    db: sqlite3.Connection,
    facts: Facts,
    scope: Scope,
    machine_rates: dict[str, float],
    fleet_rate: float,
    since: str | None = None,
) -> list[RecordCpu]:
    """All `ignite_records` rows with non-zero CPU or instructions matching `scope.host` and
    (when ticket filters are active) `scope`'s ticket cohort."""
    chosen = facts.cohort(scope)
    attributor = SessionAttributor(db) if chosen is not None else None
    checks = check_intervals(db)
    clause = "(cpu_seconds > 0 OR coalesce(instructions, 0) > 0)"
    params: list[object] = []
    if since is not None:
        clause += " AND at >= ?"
        params.append(since)
    if scope.host is not None:
        clause += " AND host = ?"
        params.append(scope.host)
    found: list[RecordCpu] = []
    for (
        machine,
        ticket,
        session,
        cls,
        verb,
        family,
        cpu_s,
        instr,
        at,
        wall_s,
        q_s,
    ) in db.execute(
        f"""SELECT machine, ticket, session, class, verb, family, cpu_seconds, instructions,
            at, wall_seconds, queued_seconds
        FROM ignite_records WHERE {clause} ORDER BY at""",
        params,
    ):
        if chosen is not None and attributor is not None:
            bead = attributor.ticket_of(
                str(ticket) if ticket is not None else None,
                str(session) if session is not None else None,
                str(at),
                float(wall_s),
                float(q_s),
            )
            if bead not in chosen:
                continue
        t_instr, converted = record_t_instructions(
            str(machine),
            float(cpu_s),
            float(instr) if instr is not None else None,
            machine_rates,
            fleet_rate,
        )
        if t_instr <= 0:
            continue
        part = classify_record(
            str(cls),
            str(verb),
            str(machine),
            str(session) if session is not None else None,
            str(at),
            float(wall_s),
            float(q_s),
            checks,
        )
        found.append(
            RecordCpu(
                str(at),
                part,
                t_instr,
                converted,
                str(machine),
                str(session or ""),
                str(verb),
                str(family or ""),
                parse_epoch(str(at)) - float(wall_s) - float(q_s),
                str(cls),
            )
        )
    return found


def daily_points(db: sqlite3.Connection, facts: Facts, scope: Scope) -> Points:
    """Series `ignite.cpu-per-work`: each day's fleet CPU in trillions of instructions per
    estimated agent-hour of delivered work, dated by the day's first moment."""
    machine_rates, fleet_rate = instruction_rates(db)
    records = load_records(
        db, facts, scope, machine_rates, fleet_rate, since=scope.range.since
    )
    tickets = load_tickets(db, facts, scope)
    day_cpu: dict[str, float] = defaultdict(float)
    day_moments: dict[str, list[str]] = defaultdict(list)
    for rec in records:
        if scope.range.holds(rec.at):
            d = day_of(rec.at)
            day_cpu[d] += rec.t_instructions
            day_moments[d].append(rec.at)
    day_work: dict[str, float] = defaultdict(float)
    for t in tickets:
        if t.delivered and scope.range.holds(t.landed_at):
            d = day_of(t.landed_at)
            day_work[d] += t.work_hours
            day_moments[d].append(t.landed_at)
    return [
        (min(day_moments[d]), day_cpu[d] / day_work[d])
        for d in sorted(day_work)
        if day_work[d] > 0
    ]


@dataclass
class Part:
    name: str
    label: str
    t_instructions: float
    per_work_hour: float | None
    percent: float


@dataclass
class Week:
    week: str
    t_instructions: float
    work_hours: float
    landings: int
    per_work_hour: float | None
    tip: float | None
    gate: float | None
    dev: float | None
    rest: float | None


@dataclass
class FleetCpu:
    since: str | None
    range: str
    filters: str
    t_instructions_per_work_hour: float | None
    total_t_instructions: float
    converted_percent: float
    fleet_b_instructions_per_second: float
    delivered_work_hours: float
    delivered_landings: int
    excluded_landings: int
    estimated_landings: int
    t_instructions_per_landing: float | None
    parts: list[Part]
    weeks: list[Week]
    index_weeks: list[cpu_index.IndexWeek]


def ratio(numerator: float, denominator: float) -> float | None:
    return round(numerator / denominator, 1) if denominator > 0 else None


def week_buckets(
    records: list[RecordCpu], tickets: list[TicketWork], anchor: datetime
) -> list[tuple[datetime, datetime]]:
    """Non-overlapping 7-day buckets ending at `anchor`, oldest first, up to
    `MAX_TREND_WEEKS`."""
    all_moments = [r.at for r in records] + [t.landed_at for t in tickets]
    if not all_moments:
        return []
    earliest = parse_utc(min(all_moments))
    buckets: list[tuple[datetime, datetime]] = []
    end = anchor
    while end > earliest and len(buckets) < MAX_TREND_WEEKS:
        start = end - timedelta(days=7)
        buckets.append((start, end))
        end = start
    buckets.reverse()
    return buckets


def week_label(start: datetime, stop: datetime) -> str:
    return f"{start.strftime('%Y-%m-%d')}..{(stop - timedelta(seconds=1)).strftime('%Y-%m-%d')}"


def build_weeks(
    records: list[RecordCpu], tickets: list[TicketWork], anchor: datetime
) -> list[Week]:
    """The estimate-weighted figures for each of `week_buckets`."""
    weeks: list[Week] = []
    for start, stop in week_buckets(records, tickets, anchor):
        lo, hi = format_iso(start), format_iso(stop)
        part_cpu: dict[str, float] = {name: 0.0 for name, _ in PARTS}
        for rec in records:
            if lo <= rec.at < hi:
                part_cpu[rec.part] += rec.t_instructions
        total_cpu = sum(part_cpu.values())
        work_h = 0.0
        landings = 0
        for t in tickets:
            if t.delivered and lo <= t.landed_at < hi:
                work_h += t.work_hours
                landings += 1
        if total_cpu == 0 and landings == 0:
            continue
        weeks.append(
            Week(
                week_label(start, stop),
                round(total_cpu, 1),
                round(work_h, 1),
                landings,
                ratio(total_cpu, work_h),
                ratio(part_cpu["tip"], work_h),
                ratio(part_cpu["gate"], work_h),
                ratio(part_cpu["dev"], work_h),
                ratio(part_cpu["rest"], work_h),
            )
        )
    return weeks


def fmt(value: float | None) -> str:
    return "-" if value is None else f"{value:.1f}"


def query(db: sqlite3.Connection, facts: Facts, scope: Scope) -> Result:
    """`just efficiency cpu`: the fleet CPU price index and operations per landing
    (`cpu_index`), then CPU per estimated agent-hour of delivered work with its 4-part
    decomposition and weekly trend."""
    machine_rates, fleet_rate = instruction_rates(db)
    all_records = load_records(db, facts, scope, machine_rates, fleet_rate, since=None)
    all_tickets = load_tickets(db, facts, scope)

    part_cpu: dict[str, float] = {name: 0.0 for name, _ in PARTS}
    converted_cpu = 0.0
    for rec in all_records:
        if scope.range.holds(rec.at):
            part_cpu[rec.part] += rec.t_instructions
            if rec.converted:
                converted_cpu += rec.t_instructions
    total_cpu = sum(part_cpu.values())

    work_hours = 0.0
    delivered_landings = 0
    excluded_landings = 0
    estimated_landings = 0
    for t in all_tickets:
        if not scope.range.holds(t.landed_at):
            continue
        if t.delivered:
            work_hours += t.work_hours
            delivered_landings += 1
            if t.has_estimate:
                estimated_landings += 1
        else:
            excluded_landings += 1

    parts = [
        Part(
            name,
            label,
            round(part_cpu[name], 1),
            ratio(part_cpu[name], work_hours),
            round(100 * part_cpu[name] / total_cpu, 1) if total_cpu > 0 else 0.0,
        )
        for name, label in PARTS
    ]

    if scope.range.until is not None:
        anchor = parse_utc(scope.range.until)
    else:
        moments = [r.at for r in all_records] + [t.landed_at for t in all_tickets]
        anchor = (
            parse_utc(max(moments)) + timedelta(seconds=1)
            if moments
            else datetime.now(timezone.utc)
        )
    weeks = build_weeks(all_records, all_tickets, anchor)
    index_weeks = cpu_index.build(
        db,
        facts,
        all_records,
        all_tickets,
        week_buckets(all_records, all_tickets, anchor),
        week_label,
        format_iso,
    )

    data = FleetCpu(
        scope.range.since,
        scope.range.name,
        scope.describe(),
        ratio(total_cpu, work_hours),
        round(total_cpu, 1),
        round(100 * converted_cpu / total_cpu, 1) if total_cpu > 0 else 0.0,
        round(fleet_rate / BILLION, 2),
        round(work_hours, 1),
        delivered_landings,
        excluded_landings,
        estimated_landings,
        ratio(total_cpu, float(delivered_landings)),
        parts,
        weeks,
        index_weeks,
    )

    lines = [
        f"cpu  since {data.since or 'the start'} ({data.range})"
        + (f"  {data.filters}" if data.filters else ""),
        *cpu_index.lines(data.index_weeks),
        "",
        "estimate-weighted (secondary: the filer sets the estimate, see the doc)",
        f"fleet efficiency  {fmt(data.t_instructions_per_work_hour)} T instr / est work h"
        + f"   ({fmt(data.t_instructions_per_landing)} T instr / delivered landing)",
        f"numerator         {data.total_t_instructions:.1f} T instr"
        + f"   ({data.converted_percent:.1f}% converted from CPU s at"
        + f" {data.fleet_b_instructions_per_second:.2f} B instr/s fleet rate)",
        f"denominator       {data.delivered_work_hours:.1f} est work h"
        + f" across {data.delivered_landings} delivered landings"
        + f" ({data.estimated_landings} estimated, {data.excluded_landings} repairs/faults excluded)",
        "",
        "decomposition",
        *table(
            ["part", "T instr", "T / work h", "share"],
            [
                [
                    p.label,
                    f"{p.t_instructions:.1f}",
                    fmt(p.per_work_hour),
                    f"{p.percent:.1f}%",
                ]
                for p in data.parts
            ],
        ),
    ]
    if data.weeks:
        lines += [
            "",
            "weekly trend (T instr / est work h)",
            *table(
                [
                    "week",
                    "T instr",
                    "work h",
                    "landings",
                    "total",
                    "tip",
                    "gate",
                    "dev",
                    "rest",
                ],
                [
                    [
                        w.week,
                        f"{w.t_instructions:.1f}",
                        f"{w.work_hours:.1f}",
                        w.landings,
                        fmt(w.per_work_hour),
                        fmt(w.tip),
                        fmt(w.gate),
                        fmt(w.dev),
                        fmt(w.rest),
                    ]
                    for w in data.weeks
                ],
            ),
        ]

    return Result(
        "cpu",
        asdict(data),
        lines,
        [
            "efficiency metrics ignite.cpu-per-work --since 30d",
            "efficiency machine",
            "efficiency ci",
        ],
        describe(
            "since",
            "fleet_cpu",
            "fleet_cpu_parts",
            "fleet_cpu_weeks",
            "fleet_cpu_index_weeks",
        ),
    )
