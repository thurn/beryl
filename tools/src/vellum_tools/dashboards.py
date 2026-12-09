"""`vl dashboards`: creates and updates the PostHog dashboard and insights that
`data/telemetry/posthog-insights.json` defines.

`sync` finds the dashboard and each insight by exact name among those tagged `vellum-managed`,
creates what is missing, updates what differs, attaches every insight to the dashboard, and never
deletes anything, so a second run writes nothing. `check` validates the file offline.

PostHog's API (checked against its OpenAPI schema): insights are at
`/api/projects/<id>/insights/` and dashboards at `/api/projects/<id>/dashboards/`; both lists take
`limit` and `offset`, and the insights list takes `tags` as a JSON array. An insight's `query` is
stored verbatim, and its (deprecated but still writable) `dashboards` field is a list of dashboard
ids. A personal API key goes in `Authorization: Bearer`.
"""

from __future__ import annotations

import argparse
import json
import sys
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path
from typing import Any, Callable

from . import paths, secrets

TAG = "vellum-managed"
DEFAULT_APP_HOST = "https://eu.posthog.com"
DEFINITION = Path("data/telemetry/posthog-insights.json")
PAGE = 100
# The events the client sends, in snake_case (the epic's event table).
EVENTS: frozenset[str] = frozenset(
    {
        "app_started",
        "match_started",
        "game_finished",
        "tier_chosen",
        "tier_changed",
        "error",
        "update_failed",
    }
)


class DashboardError(Exception):
    """A definition problem or a failed API call. Never holds the key."""


def definition_path() -> Path:
    return paths.REPO / DEFINITION


def load_definition(path: Path | None = None) -> dict[str, Any]:
    return json.loads((path or definition_path()).read_text(encoding="utf-8"))


def _events_in(node: Any) -> set[str]:
    """Every `event` name of an `EventsNode` anywhere in a query."""
    found: set[str] = set()
    if isinstance(node, dict):
        if node.get("kind") == "EventsNode" and "event" in node:
            found.add(node["event"])
        for v in node.values():
            found |= _events_in(v)
    elif isinstance(node, list):
        for v in node:
            found |= _events_in(v)
    return found


def problems(definition: dict[str, Any]) -> list[str]:
    """What is wrong with a definition, one line each."""
    out: list[str] = []
    dash = definition.get("dashboard")
    if not isinstance(dash, dict) or not dash.get("name"):
        out.append("the dashboard has no name")
    seen: set[str] = set()
    for i, ins in enumerate(definition.get("insights", [])):
        name = ins.get("name")
        if not name:
            out.append(f"insight {i} has no name")
            continue
        if name in seen:
            out.append(f"duplicate insight name: {name}")
        seen.add(name)
        query = ins.get("query")
        if not isinstance(query, dict) or "kind" not in query:
            out.append(f"{name}: the query has no kind")
            continue
        for event in sorted(_events_in(query) - EVENTS):
            out.append(f"{name}: unknown event {event}")
    if not seen:
        out.append("no insights")
    return out


class Client:
    """PostHog's API for one project. The key only ever goes in the header."""

    def __init__(self, host: str, project: str, key: str) -> None:
        self.base = f"{host.rstrip('/')}/api/projects/{project}"
        self._key = key

    def call(self, method: str, path: str, body: Any = None) -> Any:
        data = None if body is None else json.dumps(body).encode()
        req = urllib.request.Request(self.base + path, data=data, method=method)
        req.add_header("Authorization", f"Bearer {self._key}")
        req.add_header("Content-Type", "application/json")
        try:
            with urllib.request.urlopen(req, timeout=60) as resp:
                return json.loads(resp.read() or b"null")
        except urllib.error.HTTPError as e:
            raise DashboardError(f"{method} {path}: HTTP {e.code}") from None
        except urllib.error.URLError as e:
            raise DashboardError(f"{method} {path}: {e.reason}") from None

    def list_all(
        self, path: str, extra: dict[str, str] | None = None
    ) -> list[dict[str, Any]]:
        out: list[dict[str, Any]] = []
        while True:
            q = {"limit": str(PAGE), "offset": str(len(out)), **(extra or {})}
            page = self.call("GET", f"{path}?{urllib.parse.urlencode(q)}")
            results = page.get("results", [])
            out += results
            if not results or not page.get("next"):
                return out


def _differs(have: dict[str, Any], want: dict[str, Any]) -> dict[str, Any]:
    """The fields of `want` that `have` lacks. Tags only need to include the wanted ones."""
    change: dict[str, Any] = {}
    for k, v in want.items():
        if k == "tags":
            if not set(v) <= set(have.get("tags") or []):
                change[k] = sorted(set(v) | set(have.get("tags") or []))
        elif have.get(k) != v:
            change[k] = v
    return change


def sync(
    definition: dict[str, Any],
    client: Client,
    dry_run: bool = False,
    say: Callable[[str], None] = print,
) -> int:
    """Brings PostHog to the definition. Returns the number of writes made (or planned)."""
    writes = 0

    def write(
        method: str, path: str, body: dict[str, Any], what: str
    ) -> dict[str, Any]:
        nonlocal writes
        writes += 1
        say(f"{'would ' if dry_run else ''}{what}")
        if dry_run:
            return {"id": None, **body}
        return client.call(method, path, body)

    dash_def = definition["dashboard"]
    want_dash = {
        "name": dash_def["name"],
        "description": dash_def.get("description", ""),
        "tags": [TAG],
    }
    dashboards = client.list_all("/dashboards/")
    dash = next(
        (
            d
            for d in dashboards
            if d["name"] == want_dash["name"] and TAG in (d.get("tags") or [])
        ),
        None,
    )
    if dash is None:
        dash = write(
            "POST", "/dashboards/", want_dash, f"create dashboard {want_dash['name']}"
        )
    else:
        change = _differs(dash, want_dash)
        if change:
            write(
                "PATCH",
                f"/dashboards/{dash['id']}/",
                change,
                f"update dashboard {dash['name']}",
            )
    dash_id = dash["id"]

    tiled: set[Any] = set()
    if dash_id is not None:
        detail = client.call("GET", f"/dashboards/{dash_id}/")
        for tile in detail.get("tiles") or []:
            if tile.get("insight"):
                tiled.add(tile["insight"]["id"])
    existing = client.list_all("/insights/", {"tags": json.dumps([TAG])})
    for ins_def in definition["insights"]:
        want = {
            "name": ins_def["name"],
            "description": ins_def.get("description", ""),
            "query": ins_def["query"],
            "tags": [TAG],
        }
        ins = next((i for i in existing if i["name"] == want["name"]), None)
        if ins is None:
            ins = write("POST", "/insights/", want, f"create insight {want['name']}")
            attached: list[Any] = []
        else:
            attached = list(ins.get("dashboards") or [])
            change = _differs(ins, want)
            if change:
                write(
                    "PATCH",
                    f"/insights/{ins['id']}/",
                    change,
                    f"update insight {want['name']}",
                )
        if ins["id"] in tiled or dash_id in attached:
            continue
        # The new insight is attached by the same request that lists its dashboards.
        write(
            "PATCH",
            f"/insights/{ins['id']}/",
            {"dashboards": attached + [dash_id]},
            f"attach insight {want['name']} to the dashboard",
        )
    if writes == 0:
        say("nothing to change")
    return writes


def run_sync(args: argparse.Namespace) -> int:
    definition = load_definition()
    bad = problems(definition)
    if bad:
        print("\n".join(f"dashboards: {p}" for p in bad), file=sys.stderr)
        return 1
    try:
        have = secrets.load()
        have.require("posthog_key", "posthog_project")
    except secrets.NotConfigured as e:
        # Normal until the owner has created the PostHog project.
        print(f"dashboards: {e}")
        return 0
    except secrets.SecretsError as e:
        print(f"dashboards: {e}", file=sys.stderr)
        return 1
    host = (
        have.get("posthog_app_host")
        if have.has("posthog_app_host")
        else DEFAULT_APP_HOST
    )
    client = Client(host, str(have.get("posthog_project")), have.get("posthog_key"))
    try:
        sync(definition, client, args.dry_run)
    except DashboardError as e:
        print(f"dashboards: {e}", file=sys.stderr)
        return 1
    return 0


def run_check(args: argparse.Namespace) -> int:
    bad = problems(load_definition())
    for p in bad:
        print(f"dashboards: {p}", file=sys.stderr)
    if not bad:
        print("definition ok")
    return 1 if bad else 0


def register(sub: argparse._SubParsersAction[argparse.ArgumentParser]) -> None:
    p = sub.add_parser(
        "dashboards", help="PostHog dashboard and insights from a definition file"
    )
    verbs = p.add_subparsers(dest="verb", required=True)
    v = verbs.add_parser("sync", help="create and update the insights")
    v.add_argument("--dry-run", action="store_true", help="print the writes, make none")
    v.set_defaults(func=run_sync)
    v = verbs.add_parser("check", help="validate the definition file offline")
    v.set_defaults(func=run_check)
