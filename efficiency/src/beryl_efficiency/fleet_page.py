"""The Fleet view of the page (docs/efficiency-dashboard.md, "The fleet view"): a tile for each
headline metric of `just efficiency fleet`, with its latest trailing-week value, its change on
the week and a small trend, each leading to the metric's own page, which draws its whole trend
as a chart with labelled axes and lists its weekly values. Every number is the query's own.
"""

from __future__ import annotations

import math
from collections.abc import Mapping
from html import escape

from . import page
from .page import line_grid, mapping, number, rows, sparkline, text

# The chart's value axis has about this many gridlines, at round steps.
TICKS = 4


def shown(m: Mapping[str, object], value: object) -> str:
    digits = int(str(m["digits"]))
    unit = str(m["unit"])
    if value is None:
        return "-"
    figure = number(value, digits)
    return f"${figure}" if unit == "$" else f"{figure} {unit}".rstrip()


def change(m: Mapping[str, object]) -> str:
    """The change on the week, and whether it is beyond the metric's noise level."""
    found = m.get("change_percent")
    if found is None:
        return '<span class="chg">no week before</span>'
    value = float(str(found))
    noise = m.get("noise_percent")
    beyond = noise is not None and abs(value) >= float(str(noise))
    note = (
        ""
        if noise is None
        else (" beyond noise" if beyond else f" within noise (±{number(noise, 0)}%)")
    )
    return f'<span class="chg{" big" if beyond else ""}">{value:+.1f}% on the week{note}</span>'


def tile(m: Mapping[str, object]) -> str:
    trend: list[Mapping[str, object]] = [
        {"at": str(p["at"])[:10], "median": p["value"], "count": 1}
        for p in rows(m["points"])
    ]
    return (
        f'<a class="tile" href="/fleet/{escape(str(m["name"]))}">'
        f'<span class="name">{text(m["title"])}</span>'
        f'<span class="big">{shown(m, m["latest"])}</span>'
        f"{change(m)}"
        f'{sparkline(trend, int(str(m["digits"])), kind="spark")}</a>'
    )


def ticks(low: float, high: float) -> list[float]:
    """Round gridline values that span `low` to `high`: steps of 1, 2, 2.5 or 5 times a
    power of ten."""
    raw = (high - low) / TICKS or 1.0
    power = 10 ** math.floor(math.log10(raw))
    step = next(power * m for m in (1, 2, 2.5, 5, 10) if power * m >= raw)
    first = math.floor(low / step) * step
    count = math.ceil((high - first) / step - 1e-9)
    return [round(first + k * step, 10) for k in range(count + 1)]


def chart(m: Mapping[str, object]) -> str:
    """The metric's whole trend: a line through each day's value over round gridlines, a
    dashed line at its reference, the first, middle and last dates, and the date and value
    of each point on hover. The line stretches to the page's width; its labels are text in
    the page, so they keep their size on a narrow screen."""
    points: list[Mapping[str, object]] = rows(m["points"])
    if len(points) < 2:
        return '<p class="w">Not enough days of records to draw a trend.</p>'
    values = [float(str(p["value"])) for p in points]
    reference = m.get("reference")
    scale = values + ([float(str(reference))] if reference is not None else [])
    lines_at: list[float] = ticks(min(scale), max(scale))
    low: float = lines_at[0]
    high: float = lines_at[-1]
    span: float = (high - low) or 1.0
    digits = int(str(m["digits"]))
    tick_digits = 0 if all(float(v).is_integer() for v in lines_at) else digits

    def x(i: int) -> float:
        return 100 * i / (len(points) - 1)

    def y(v: float) -> float:
        return 100 * (high - v) / span

    grid = "".join(
        f'<line class="gl" x1="0" x2="100" y1="{y(v):.2f}" y2="{y(v):.2f}" '
        'vector-effect="non-scaling-stroke"/>'
        for v in lines_at
    )
    labels = "".join(
        f'<span class="yl" style="top:{y(v):.2f}%">{number(v, tick_digits)}</span>'
        for v in lines_at
    )
    ref = (
        f'<line class="ref" x1="0" x2="100" y1="{y(float(str(reference))):.2f}" '
        f'y2="{y(float(str(reference))):.2f}" vector-effect="non-scaling-stroke"/>'
        if reference is not None
        else ""
    )
    dates = "".join(
        f'<span class="xl {where}" style="left:{x(i):.2f}%">'
        f"{text(str(points[i]['at'])[:10])}</span>"
        for i, where in (
            (0, "first"),
            ((len(points) - 1) // 2, "mid"),
            (len(points) - 1, "last"),
        )
    )
    line = " ".join(f"{x(i):.2f},{y(v):.2f}" for i, v in enumerate(values))
    # A point is a line of no length with a round cap, so that it stays round however far
    # the chart is stretched; a wider transparent one under it is what the pointer finds.
    dots = "".join(
        f'<g class="pt"><title>{text(str(p["at"])[:10])}: {shown(m, p["value"])}</title>'
        f'<line class="hit" x1="{x(i):.2f}" x2="{x(i):.2f}" y1="{y(v):.2f}" '
        f'y2="{y(v):.2f}" vector-effect="non-scaling-stroke"/>'
        f'<line class="dot" x1="{x(i):.2f}" x2="{x(i):.2f}" y1="{y(v):.2f}" '
        f'y2="{y(v):.2f}" vector-effect="non-scaling-stroke"/></g>'
        for i, (v, p) in enumerate(zip(values, points))
    )
    return (
        f'<div class="chart" role="img" aria-label="{text(m["title"])} by day">'
        f'<div class="ylabels">{labels}</div>'
        '<div class="plot"><svg viewBox="0 0 100 100" preserveAspectRatio="none">'
        f'{grid}{ref}<polyline points="{line}" vector-effect="non-scaling-stroke"/>'
        f'{dots}</svg><div class="xlabels">{dates}</div></div></div>'
    )


def weekly(m: Mapping[str, object], fields: Mapping[str, str]) -> str:
    """Every seventh day's value, newest first: weeks that do not overlap."""
    points = rows(m["points"])[::-1][::7]
    return line_grid(
        [("week ending", None), ("value", None), ("", None)],
        [([text(str(p["at"])[:10]), shown(m, p["value"]), ""], None) for p in points],
        fields,
        "fleet-weeks",
    )


def fleet(data: Mapping[str, object], fields: Mapping[str, str]) -> str:
    metrics = rows(data["metrics"])
    if data.get("metric") is None:
        return (
            '<p class="w">Each value covers the 7 days before its date. The price indexes '
            "hold the mix of work fixed; the per-landing figures are their product with "
            "the volume per landing.</p>"
            f'<div class="tiles">{"".join(tile(m) for m in metrics)}</div>'
        )
    m = mapping(metrics[0])
    return (
        f'<p class="w">{text(m["about"])}</p>'
        f'<div class="headline"><span class="big">{shown(m, m["latest"])}</span>'
        f"{change(m)}</div>"
        f"{chart(m)}{weekly(m, fields)}"
    )


def title(data: Mapping[str, object]) -> str:
    if data.get("metric") is None:
        return '<h2><span class="id">Fleet</span></h2>'
    m = mapping(rows(data["metrics"])[0])
    return (
        '<h2><a class="id" href="/fleet">Fleet</a> '
        f'<span class="t">{text(m["title"])}</span></h2>'
    )


page.RENDERERS["fleet"] = fleet
page.TITLES["fleet"] = title
page.STYLES.append("""
.tiles{display:grid;grid-template-columns:repeat(auto-fill,minmax(200px,1fr));gap:12px;
margin:12px 0}
.tile{display:flex;flex-direction:column;gap:4px;padding:12px;border:1px solid var(--line);
border-radius:8px}
.tile:hover{background:var(--hover)}
.tile .name{color:var(--dim);font-size:12px}
.big{font-size:24px;font-weight:600}
.chg{font-size:12px;color:var(--dim)}
.chg.big{font-size:12px;font-weight:600;color:var(--fg)}
.tile .spark{width:100%;height:32px;margin-top:4px}
.headline{display:flex;align-items:baseline;gap:12px;margin:8px 0}
.chart{display:flex;gap:8px;margin:16px 0 8px}
.ylabels{position:relative;width:44px;height:220px;flex:none}
.yl{position:absolute;right:0;transform:translateY(-50%);font-size:11px;color:var(--dim)}
.plot{position:relative;flex:1;min-width:0;padding-bottom:22px}
.plot svg{display:block;width:100%;height:220px;overflow:visible}
.plot polyline{fill:none;stroke:var(--model);stroke-width:2;stroke-linejoin:round}
.plot .gl{stroke:var(--line);stroke-width:1}
.plot .ref{stroke:var(--dim);stroke-width:1;stroke-dasharray:4 4}
.plot .dot{stroke:var(--model);stroke-width:8;stroke-linecap:round;opacity:0}
.plot .hit{stroke:transparent;stroke-width:20;stroke-linecap:round}
.plot .pt:hover .dot{opacity:1}
.xlabels{position:relative;height:16px;margin-top:6px}
.xl{position:absolute;font-size:11px;color:var(--dim);white-space:nowrap}
.xl.mid{transform:translateX(-50%)}
.xl.last{transform:translateX(-100%)}
.fleet-weeks{--cols:120px 120px minmax(0,1fr)}
""")
