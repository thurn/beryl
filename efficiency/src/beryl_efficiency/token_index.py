"""Fleet token efficiency without estimates of work (docs/efficiency-dashboard.md, "Fleet
token efficiency"): `just efficiency tokens`.

Dollars per delivered landing are split into a price index and a volume. The operation is
one model request, named by its provider and model, and its unit cost in a week is its mean
dollars. The price index compares the unit costs of consecutive weeks over a fixed basket of
models (a chained Fisher index), so a shift between models does not move it, while longer
contexts or fewer cache hits do. The volume is dollars per landing divided by the price index.
Beside them stand what drives each: context, prefix and output tokens per request, the share
of input read from the cache, requests and transcripts per landing, the models' shares of
dollars, and repairs per 100 delivered landings, so that work made cheaper by being made worse
shows.

Reads `requests` and, through `fleet_cpu`, the landed tickets. Writes nothing.
"""

from __future__ import annotations

import math
import sqlite3
import statistics
from collections import Counter, defaultdict
from dataclasses import asdict, dataclass
from datetime import datetime, timedelta

from .facts import Facts
from .fleet_cpu import (
    format_iso,
    load_tickets,
    parse_utc,
    week_buckets,
    week_label,
)
from .render import Result, describe, table
from .scope import Scope

# A model enters the comparison of two weeks only when it served at least this many priced
# requests in each, so that a handful of requests does not set its unit cost.
MIN_REQUESTS = 20
# The models' shares of dollars name this many models, largest first.
TOP_MODELS = 3

Basket = dict[str, tuple[int, float]]


@dataclass(frozen=True)
class Request:
    time: str
    transcript: str
    model: str
    dollars: float | None
    context: int
    prefix: int
    output: int
    fresh_input: int
    cache_read: int


@dataclass
class TokenWeek:
    week: str
    dollars: float
    requests: int
    landings: int
    # Mean dollars per request at a fixed mix of models, 100 in the first week shown.
    price_index: float
    # Share of the week's dollars in models that the previous week also served.
    matched_percent: float | None
    dollars_per_landing: float | None
    # Dollars per landing divided by the price index, 100 in the first week shown.
    volume_index: float | None
    requests_per_landing: float | None
    transcripts_per_landing: float | None
    median_context_tokens: int
    median_prefix_tokens: int
    mean_output_tokens: int
    cache_read_percent: float
    unpriced_percent: float
    repairs_per_100_landings: float | None
    models: dict[str, float]


def load_requests(db: sqlite3.Connection, scope: Scope) -> list[Request]:
    """Every model request, on `scope.host` when one is given. Requests the transcript
    marks `<synthetic>` are the client's own and cost nothing."""
    clause = "model IS NOT NULL AND model != '<synthetic>'"
    params: list[object] = []
    if scope.host is not None:
        clause += " AND host = ?"
        params.append(scope.host)
    found: list[Request] = []
    for row in db.execute(
        f"""SELECT time, host || ' ' || provider || ' ' || transcript, provider || ' ' || model,
            dollars, coalesce(context_tokens, 0), coalesce(prefix_tokens, 0),
            coalesce(output_tokens, 0),
            coalesce(input_tokens, 0) + coalesce(cache_write_tokens, 0),
            coalesce(cache_read_tokens, 0)
        FROM requests WHERE {clause} ORDER BY time""",
        params,
    ):
        found.append(
            Request(
                str(row[0]),
                str(row[1]),
                str(row[2]),
                None if row[3] is None else float(row[3]),
                int(row[4]),
                int(row[5]),
                int(row[6]),
                int(row[7]),
                int(row[8]),
            )
        )
    return found


def basket(requests: list[Request]) -> Basket:
    """Each model's priced requests and their dollars."""
    counts: Counter[str] = Counter()
    dollars: dict[str, float] = defaultdict(float)
    for req in requests:
        if req.dollars is not None:
            counts[req.model] += 1
            dollars[req.model] += req.dollars
    return {model: (counts[model], dollars[model]) for model in counts}


def fisher(before: Basket, after: Basket) -> tuple[float, float] | None:
    """The Fisher price relative from `before` to `after` over the models both served at
    least `MIN_REQUESTS` times, with the matched share of `after`'s dollars. None when no
    model matches."""
    models = [
        m
        for m, (n, _) in after.items()
        if n >= MIN_REQUESTS and m in before and before[m][0] >= MIN_REQUESTS
    ]
    old_q_new_p = old_q_old_p = new_q_new_p = new_q_old_p = 0.0
    for m in models:
        n0, d0 = before[m]
        n1, d1 = after[m]
        p0, p1 = d0 / n0, d1 / n1
        old_q_new_p += n0 * p1
        old_q_old_p += n0 * p0
        new_q_new_p += n1 * p1
        new_q_old_p += n1 * p0
    if not models or min(old_q_old_p, new_q_old_p) <= 0:
        return None
    total = math.fsum(d for _, d in after.values())
    matched = math.fsum(after[m][1] for m in models)
    relative = math.sqrt((old_q_new_p / old_q_old_p) * (new_q_new_p / new_q_old_p))
    return relative, (matched / total if total > 0 else 0.0)


def repairs(db: sqlite3.Connection, lo: str, hi: str) -> int:
    (count,) = db.execute(
        """SELECT count(*) FROM ignite_tickets
        WHERE repair = 1 AND landed_at >= ? AND landed_at < ?""",
        (lo, hi),
    ).fetchone()
    return int(count)


def each_landing(count: float, landings: int, digits: int = 2) -> float | None:
    return round(count / landings, digits) if landings else None


def build(
    db: sqlite3.Connection, facts: Facts, scope: Scope, anchor: datetime | None
) -> list[TokenWeek]:
    """The price index, the volume and their drivers for each week ending at `anchor` (the
    last request when None) that starts after the first request."""
    requests = load_requests(db, scope)
    tickets = load_tickets(db, facts, scope)
    if not requests:
        return []
    first = requests[0].time
    end = anchor or parse_utc(requests[-1].time) + timedelta(seconds=1)
    weeks: list[TokenWeek] = []
    previous: Basket | None = None
    index = 100.0
    first_per_landing: float | None = None
    for start, stop in week_buckets([], tickets, end):
        lo, hi = format_iso(start), format_iso(stop)
        if lo < first:
            continue
        week = [r for r in requests if lo <= r.time < hi]
        landed = [t for t in tickets if t.delivered and lo <= t.landed_at < hi]
        if not week:
            continue
        current = basket(week)
        matched: float | None = None
        if previous is not None:
            step = fisher(previous, current)
            if step is not None:
                index *= step[0]
                matched = 100 * step[1]
        previous = current
        dollars = math.fsum(d for _, d in current.values())
        landings = len(landed)
        per_landing = dollars / landings if landings else None
        volume: float | None = None
        if per_landing is not None:
            if first_per_landing is None:
                first_per_landing = per_landing / (index / 100)
            volume = 100 * per_landing / (index / 100) / first_per_landing
        read = sum(r.cache_read for r in week)
        fresh = sum(r.fresh_input for r in week)
        by_model = sorted(current.items(), key=lambda kv: -kv[1][1])[:TOP_MODELS]
        weeks.append(
            TokenWeek(
                week_label(start, stop),
                round(dollars, 1),
                len(week),
                landings,
                round(index, 1),
                None if matched is None else round(matched, 1),
                None if per_landing is None else round(per_landing, 2),
                None if volume is None else round(volume, 1),
                each_landing(len(week), landings, 1),
                each_landing(len({r.transcript for r in week}), landings),
                int(statistics.median(r.context for r in week)),
                int(statistics.median(r.prefix for r in week)),
                round(statistics.fmean(r.output for r in week)),
                round(100 * read / (read + fresh), 1) if read + fresh else 0.0,
                round(100 * sum(r.dollars is None for r in week) / len(week), 1),
                each_landing(100 * repairs(db, lo, hi), landings, 1),
                {
                    model: round(100 * d / dollars, 1) if dollars else 0.0
                    for model, (_, d) in by_model
                },
            )
        )
    return weeks


def fmt(value: float | None, digits: int = 1) -> str:
    return "-" if value is None else f"{value:.{digits}f}"


def query(db: sqlite3.Connection, facts: Facts, scope: Scope) -> Result:
    """`just efficiency tokens`: the token price index and volume per landing by week, with
    what drives each."""
    anchor = parse_utc(scope.range.until) if scope.range.until is not None else None
    weeks = build(db, facts, scope, anchor)
    lines = [
        f"tokens  weeks ending {weeks[-1].week.split('..')[1] if weeks else '-'}"
        + (f"  {scope.describe()}" if scope.describe() else "")
    ]
    if weeks:
        last = weeks[-1]
        lines += [
            f"price index       {last.price_index:.1f}"
            + f"   (dollars per request at a fixed mix of models, 100 = week of "
            + f"{weeks[0].week.split('..')[0]})",
            f"volume / landing  {fmt(last.volume_index)}"
            + f"   (${fmt(last.dollars_per_landing, 2)} per delivered landing)",
            "",
            "cost per request by week",
            *table(
                [
                    "week",
                    "dollars",
                    "requests",
                    "index",
                    "matched",
                    "context",
                    "prefix",
                    "output",
                    "cache read",
                    "unpriced",
                    "models (share of dollars)",
                ],
                [
                    [
                        w.week,
                        f"{w.dollars:.0f}",
                        w.requests,
                        f"{w.price_index:.1f}",
                        (
                            "-"
                            if w.matched_percent is None
                            else f"{w.matched_percent:.0f}%"
                        ),
                        w.median_context_tokens,
                        w.median_prefix_tokens,
                        w.mean_output_tokens,
                        f"{w.cache_read_percent:.1f}%",
                        f"{w.unpriced_percent:.1f}%",
                        " ".join(
                            f"{m.split(' ')[-1]} {p:.0f}%" for m, p in w.models.items()
                        ),
                    ]
                    for w in weeks
                ],
            ),
            "",
            "per delivered landing by week",
            *table(
                [
                    "week",
                    "landings",
                    "$ / landing",
                    "volume",
                    "requests",
                    "transcripts",
                    "repairs / 100",
                ],
                [
                    [
                        w.week,
                        w.landings,
                        fmt(w.dollars_per_landing, 2),
                        fmt(w.volume_index),
                        fmt(w.requests_per_landing),
                        fmt(w.transcripts_per_landing, 2),
                        fmt(w.repairs_per_100_landings),
                    ]
                    for w in weeks
                ],
            ),
        ]
    else:
        lines.append("no requests in the store")
    return Result(
        "tokens",
        {"weeks": [asdict(w) for w in weeks]},
        lines,
        ["efficiency dollars --by model", "efficiency cpu", "efficiency summary"],
        describe("token_weeks"),
    )
