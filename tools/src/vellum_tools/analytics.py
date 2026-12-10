"""`vl analytics`: what players' installs sent to PostHog, and the replays they uploaded.

Answering "what happened in the last game a player played?" used to take hand-written HogQL
against PostHog's API, a listing of the reports bucket and `just review`. The subcommands do
those steps: `query` runs any HogQL, `events` lists events, `installs` and `games` summarise
them, and `game` prints one game's events and its transcript. The PostHog client is
`dashboards.Client` and the bucket is the `R2Store` that `intake reports` reads, so the
secrets are the ones those two use. Nothing here prints a key.

A game's replay is uploaded as `replays/<UTC date>/<install id>/<game id>.json.gz`, and the
game id is the `game` property of the game's `match_started` and `game_finished` events.
"""

from __future__ import annotations

import argparse
import gzip
import json
import re
import subprocess
import sys
import tempfile
from collections.abc import Callable, Sequence
from pathlib import Path
from typing import Any, Protocol

from . import paths, secrets
from .dashboards import DEFAULT_APP_HOST, Client, DashboardError
from .publish.r2 import R2Error, R2Store

REPLAYS = "replays/"
POSTHOG_KEYS: tuple[str, ...] = ("posthog_key", "posthog_project")
BUCKET_KEYS: tuple[str, ...] = (
    "r2_account_id",
    "r2_reports_bucket",
    "r2_reports_access_key_id",
    "r2_reports_secret_access_key",
)
# Properties that every event repeats because they describe the machine or the build, not the
# event. `events` leaves them out unless asked (`--facts`). They are the keys of
# `vellum_telemetry::facts::KEYS`, plus PostHog's own `$`-prefixed ones.
FACT_KEYS: frozenset[str] = frozenset(
    {
        "commit",
        "channel",
        "platform",
        "os_version",
        "cpu_brand",
        "cores",
        "memory_gb",
        "tier",
        "locale",
        "input_kind",
    }
)
FACT_PREFIXES = ("adapter_", "display_", "host_")
INSTALL_WIDTH = 8
SINCE: re.Pattern[str] = re.compile(r"([0-9]+)([mhdw])")
UNITS = {"m": "minute", "h": "hour", "d": "day", "w": "week"}
# What may be put inside a HogQL string literal. Anything else is refused rather than escaped.
SAFE: re.Pattern[str] = re.compile(r"[A-Za-z0-9_.$-]+")


class AnalyticsError(Exception):
    pass


class Bucket(Protocol):
    def list(self, prefix: str) -> list[str]: ...

    def get(self, key: str) -> tuple[bytes, str] | None: ...


class Posthog(Protocol):
    def call(self, method: str, path: str, body: Any = None) -> Any: ...


def is_fact(name: str) -> bool:
    return name in FACT_KEYS or name.startswith(FACT_PREFIXES) or name.startswith("$")


def interval(since: str) -> str:
    """The HogQL interval for `--since` such as `2h` or `7d`."""
    found = SINCE.fullmatch(since)
    if found is None:
        raise AnalyticsError(f"--since {since!r}: use a number and m, h, d or w, as 2h")
    count, unit = found.groups()
    return f"interval {int(count)} {UNITS[unit]}"


def literal(value: str, what: str) -> str:
    """`value` as a HogQL string literal, if it is plain enough to need no escaping."""
    if SAFE.fullmatch(value) is None:
        raise AnalyticsError(
            f"{what} {value!r} has characters other than letters, digits and _.$-"
        )
    return f"'{value}'"


def run_query(client: Posthog, hogql: str) -> tuple[list[str], list[list[Any]]]:
    answer = client.call(
        "POST", "/query/", {"query": {"kind": "HogQLQuery", "query": hogql}}
    )
    return list(answer.get("columns", [])), [
        list(row) for row in answer.get("results", [])
    ]


def short_time(value: Any) -> str:
    """An ISO timestamp as `YYYY-MM-DD HH:MM:SS`, or what it is when it is not one."""
    text = "" if value is None else str(value)
    return text.replace("T", " ")[:19] if re.match(r"\d{4}-\d\d-\d\dT", text) else text


def table(columns: Sequence[str], rows: Sequence[Sequence[Any]]) -> str:
    cells = [[("" if v is None else str(v)) for v in row] for row in rows]
    widths = [max([len(c)] + [len(r[i]) for r in cells]) for i, c in enumerate(columns)]
    lines = ["  ".join(c.ljust(w) for c, w in zip(columns, widths)).rstrip()]
    lines += ["  ".join(v.ljust(w) for v, w in zip(r, widths)).rstrip() for r in cells]
    return "\n".join(lines)


def properties_of(raw: Any) -> dict[str, Any]:
    """An event's properties, which PostHog gives as an object or as JSON text."""
    if isinstance(raw, str):
        try:
            raw = json.loads(raw)
        except ValueError:
            return {}
    return raw if isinstance(raw, dict) else {}


def event_rows(
    client: Posthog,
    since: str,
    install: str | None = None,
    event: str | None = None,
    game: str | None = None,
    limit: int = 1000,
) -> list[dict[str, Any]]:
    """The matching events oldest first, each as `time`, `event`, `install` (the whole id)
    and `properties`."""
    where = [f"timestamp > now() - {interval(since)}"]
    if install:
        where.append(f"startsWith(distinct_id, {literal(install, 'install')})")
    if event:
        where.append(f"event = {literal(event, 'event')}")
    if game:
        where.append(f"properties.game = {literal(game, 'game')}")
    hogql = (
        "select timestamp, event, distinct_id, properties from events where "
        + " and ".join(where)
        + f" order by timestamp asc limit {int(limit)}"
    )
    _, rows = run_query(client, hogql)
    return [
        {
            "time": short_time(r[0]),
            "event": r[1],
            "install": str(r[2]),
            "properties": properties_of(r[3]),
        }
        for r in rows
    ]


def own_properties(properties: dict[str, Any], facts: bool) -> dict[str, Any]:
    return {k: v for k, v in properties.items() if facts or not is_fact(k)}


def events_table(events: list[dict[str, Any]], facts: bool) -> str:
    rows = [
        [
            e["time"],
            e["event"],
            e["install"][:INSTALL_WIDTH],
            json.dumps(own_properties(e["properties"], facts), sort_keys=True),
        ]
        for e in events
    ]
    return table(["time", "event", "install", "properties"], rows)


def games(client: Posthog, since: str) -> tuple[list[str], list[list[Any]]]:
    """One row per `match_started`, with the result of the `game_finished` of the same `game`."""
    events = event_rows(client, since, limit=10000)
    finished: dict[str, dict[str, Any]] = {}
    for e in events:
        if e["event"] == "game_finished" and e["properties"].get("game"):
            finished[str(e["properties"]["game"])] = e["properties"]
    columns = [
        "time",
        "install",
        "decks",
        "effort",
        "result",
        "turns",
        "duration",
        "game",
    ]
    rows: list[list[Any]] = []
    for e in events:
        if e["event"] != "match_started":
            continue
        props = e["properties"]
        game = props.get("game")
        done = finished.get(str(game)) if game else None
        decks = props.get("decks")
        duration = None if done is None else done.get("duration_s")
        rows.append(
            [
                e["time"],
                e["install"][:INSTALL_WIDTH],
                " v ".join(decks) if isinstance(decks, list) else decks,
                props.get("effort"),
                "no result" if done is None else done.get("result"),
                None if done is None else done.get("turns"),
                None if duration is None else f"{float(duration):.0f}s",
                game,
            ]
        )
    return columns, rows


def installs(client: Posthog, since: str) -> tuple[list[str], list[list[Any]]]:
    hogql = (
        "select distinct_id, min(timestamp), max(timestamp), "
        "argMax(properties.platform, timestamp), argMax(properties.commit, timestamp), "
        "count(), countIf(event = 'match_started'), countIf(event = 'game_finished') "
        f"from events where timestamp > now() - {interval(since)} "
        "group by distinct_id order by min(timestamp) asc limit 1000"
    )
    _, rows = run_query(client, hogql)
    columns = [
        "install",
        "first seen",
        "last seen",
        "platform",
        "commit",
        "events",
        "matches",
        "finished",
    ]
    out = [
        [
            str(r[0])[:INSTALL_WIDTH],
            short_time(r[1]),
            short_time(r[2]),
            r[3],
            None if r[4] is None else str(r[4])[:10],
            r[5],
            r[6],
            r[7],
        ]
        for r in rows
    ]
    return columns, out


def last_game(client: Posthog) -> str:
    """The `game` id of the newest `match_started` that has one."""
    hogql = (
        "select properties.game from events where event = 'match_started' "
        "and properties.game is not null order by timestamp desc limit 1"
    )
    _, rows = run_query(client, hogql)
    if not rows or not rows[0][0]:
        raise AnalyticsError("no match_started event with a game id was found")
    return str(rows[0][0])


def replay_key(bucket: Bucket, game: str) -> str | None:
    """The key of the game's replay, found by listing `replays/` for the game id."""
    wanted = f"/{game}.json.gz"
    found = [k for k in bucket.list(REPLAYS) if k.endswith(wanted)]
    return max(found) if found else None


def transcript(replay: Path) -> str:
    """The transcript that `just review <replay>` prints."""
    done = subprocess.run(
        ["just", "--justfile", str(paths.REPO / "justfile"), "review", str(replay)],
        stdout=subprocess.PIPE,
        text=True,
        check=False,
    )
    if done.returncode != 0:
        raise AnalyticsError(f"just review failed with exit code {done.returncode}")
    return done.stdout


def show_game(
    client: Posthog,
    bucket: Bucket,
    game: str,
    out: Path | None,
    review: Callable[[Path], str] = transcript,
) -> int:
    if game == "last":
        game = last_game(client)
    print(f"game {game}")
    print(events_table(event_rows(client, "90d", game=game), facts=False))
    key = replay_key(bucket, game)
    if key is None:
        print(f"\nno replay for {game} in the reports bucket", file=sys.stderr)
        return 1
    fetched = bucket.get(key)
    if fetched is None:
        raise AnalyticsError(f"{key} vanished from the bucket")
    print(f"\nreplay {key}\n")
    replay = gzip.decompress(fetched[0])
    with tempfile.TemporaryDirectory() as scratch:
        folder = out if out is not None else Path(scratch)
        folder.mkdir(parents=True, exist_ok=True)
        if out is not None:
            (folder / f"{game}.json.gz").write_bytes(fetched[0])
        path = folder / f"{game}.json"
        path.write_bytes(replay)
        text = review(path)
        if out is not None:
            (folder / f"{game}.transcript.txt").write_text(text, encoding="utf-8")
    print(text, end="")
    return 0


def connect(need_bucket: bool) -> tuple[Client, Bucket | None]:
    have = secrets.load()
    missing = have.missing(POSTHOG_KEYS + (BUCKET_KEYS if need_bucket else ()))
    if missing:
        raise secrets.NotConfigured(tuple(missing))
    host = (
        have.get("posthog_app_host")
        if have.has("posthog_app_host")
        else DEFAULT_APP_HOST
    )
    client = Client(host, str(have.get("posthog_project")), have.get("posthog_key"))
    bucket = None
    if need_bucket:
        bucket = R2Store(*(have.get(k) for k in BUCKET_KEYS))
    return client, bucket


def run(args: argparse.Namespace) -> int:
    try:
        client, bucket = connect(args.verb == "game")
    except secrets.NotConfigured as error:
        print(f"not configured: {', '.join(error.keys)}")
        return 1
    except secrets.SecretsError as error:
        print(f"analytics: {error}", file=sys.stderr)
        return 1
    try:
        return dispatch(args, client, bucket)
    except (AnalyticsError, DashboardError, R2Error, OSError) as error:
        print(f"analytics: {error}", file=sys.stderr)
        return 1


def dispatch(args: argparse.Namespace, client: Posthog, bucket: Bucket | None) -> int:
    if args.verb == "query":
        columns, rows = run_query(client, args.hogql)
        print(
            json.dumps({"columns": columns, "results": rows})
            if args.json
            else table(columns, rows)
        )
    elif args.verb == "events":
        events = event_rows(client, args.since, args.install, args.event)
        print(events_table(events, args.facts))
    elif args.verb == "installs":
        print(table(*installs(client, args.since)))
    elif args.verb == "games":
        print(table(*games(client, args.since)))
    else:
        assert bucket is not None
        return show_game(
            client, bucket, args.game, Path(args.out) if args.out else None
        )
    return 0


def register(sub: argparse._SubParsersAction[argparse.ArgumentParser]) -> None:
    p = sub.add_parser(
        "analytics", help="PostHog events, installs and games, and a game's replay"
    )
    verbs = p.add_subparsers(dest="verb", required=True)
    v = verbs.add_parser("query", help="run a HogQL query and print its rows")
    v.add_argument("hogql")
    v.add_argument("--json", action="store_true", help="print JSON, not a table")
    v = verbs.add_parser("events", help="list events, oldest first")
    v.add_argument("--since", default="2h", help="how far back, as 30m, 2h, 7d or 2w")
    v.add_argument("--install", help="an install id prefix")
    v.add_argument("--event", help="an event name")
    v.add_argument("--facts", action="store_true", help="keep the device facts")
    v = verbs.add_parser("installs", help="one row per install")
    v.add_argument("--since", default="7d")
    v = verbs.add_parser("games", help="one row per match_started, with its result")
    v.add_argument("--since", default="7d")
    v = verbs.add_parser("game", help="a game's events, replay and transcript")
    v.add_argument("game", help="a game id, or `last`")
    v.add_argument("--out", help="a directory to save the replay and transcript in")
    p.set_defaults(func=run)
