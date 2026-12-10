"""`vl dashboards` against a loopback stand-in for PostHog's API."""

import copy
import json
import re
import threading
from collections.abc import Iterator
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from typing import Any

import pytest

from vellum_tools import dashboards

KEY = "phx_secret_personal_key"

# Representative properties from Facts and Event in vellum_telemetry.
COMMON_PROPERTIES = {
    "os_version": "15.0",
    "adapter_name": "Apple M2",
    "display_width": 2560,
    "display_height": 1440,
    "display_scale": 2.0,
    "display_hz": 120.0,
    "commit": "abc123",
    "cpu_brand": "Apple M2",
    "cores": 8,
}
EVENT_PROPERTIES: dict[str, dict[str, Any]] = {
    "app_started": {"first_frame_ms": 450, "last_run_clean": True},
    "match_started": {
        "decks": ["legacy_jeskai_control", "legacy_jeskai_control"],
        "effort": "medium",
    },
    "tier_chosen": {"setting": "automatic", "tier": "enhanced"},
    "tier_changed": {"from": "enhanced", "to": "60hz", "reason": "rate_rule"},
    "game_finished": {
        "result": "win",
        "turns": 12,
        "duration_s": 180.0,
        "frame_ms": [8.3, 12.2, 16.7],
        "decision_thinking_ms": [12.4, 71.5, 96.3, 107.2],
        "decision_wall_ms": [19.8, 84.9, 111.2, 125.4],
        "errors": {},
    },
    "error": {"kind": "save", "code": "write"},
    "update_failed": {"from": "1", "to": "2", "reason": "hash"},
}


class Fake:
    """Dashboards and insights in memory, with the endpoints `sync` uses."""

    def __init__(self) -> None:
        self.dashboards: list[dict[str, Any]] = []
        self.insights: list[dict[str, Any]] = []
        self.requests: list[tuple[str, str, Any, dict[str, str]]] = []

    def tiles(self, dash_id: int) -> list[dict[str, Any]]:
        return [
            {"insight": {"id": i["id"]}}
            for i in self.insights
            if dash_id in i["dashboards"]
        ]

    def handle(self, method: str, path: str, body: Any) -> Any:
        path = path.split("?")[0]
        if m := re.fullmatch(r"/api/projects/7/(dashboards|insights)/", path):
            store = self.dashboards if m.group(1) == "dashboards" else self.insights
            if method == "GET":
                return {"results": store, "next": None}
            item = {"id": len(store) + 1, "dashboards": [], **body}
            store.append(item)
            return item
        if m := re.fullmatch(r"/api/projects/7/dashboards/(\d+)/", path):
            d = next(d for d in self.dashboards if d["id"] == int(m.group(1)))
            return {**d, "tiles": self.tiles(d["id"])}
        m = re.fullmatch(r"/api/projects/7/insights/(\d+)/", path)
        assert m and method == "PATCH", (method, path)
        item = next(i for i in self.insights if i["id"] == int(m.group(1)))
        item.update(body)
        return item

    def writes(self) -> list[tuple[str, str, Any, dict[str, str]]]:
        return [r for r in self.requests if r[0] != "GET"]


@contextmanager
def serve(fake: Fake) -> Iterator[dashboards.Client]:
    class Handler(BaseHTTPRequestHandler):
        def do_any(self) -> None:
            n = int(self.headers.get("Content-Length") or 0)
            body = json.loads(self.rfile.read(n)) if n else None
            auth = {"authorization": self.headers.get("Authorization", "")}
            fake.requests.append((self.command, self.path, body, auth))
            data = json.dumps(fake.handle(self.command, self.path, body)).encode()
            self.send_response(200)
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)

        do_GET = do_POST = do_PATCH = do_any

        def log_message(self, *args: Any) -> None:
            pass

    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    try:
        yield dashboards.Client(f"http://127.0.0.1:{server.server_port}", "7", KEY)
    finally:
        server.shutdown()
        server.server_close()


def test_first_sync_creates_everything_and_second_writes_nothing() -> None:
    definition = dashboards.load_definition()
    assert len(definition["insights"]) == 7
    fake = Fake()
    with serve(fake) as client:
        first = dashboards.sync(definition, client, say=lambda s: None)
        assert len(fake.dashboards) == 1
        assert len(fake.insights) == len(definition["insights"])
        assert all(i["dashboards"] == [fake.dashboards[0]["id"]] for i in fake.insights)
        assert first == 1 + 2 * len(definition["insights"])
        fake.requests.clear()
        assert dashboards.sync(definition, client, say=lambda s: None) == 0
        assert fake.writes() == []


def test_changed_query_is_patched() -> None:
    definition = dashboards.load_definition()
    fake = Fake()
    with serve(fake) as client:
        dashboards.sync(definition, client, say=lambda s: None)
        changed = copy.deepcopy(definition)
        changed["insights"][0]["query"]["source"]["interval"] = "day"
        fake.requests.clear()
        assert dashboards.sync(changed, client, say=lambda s: None) == 1
        ((method, path, body, _),) = fake.writes()
        assert method == "PATCH" and path.startswith("/api/projects/7/insights/")
        assert body == {"query": changed["insights"][0]["query"]}


def test_dry_run_writes_nothing() -> None:
    fake = Fake()
    with serve(fake) as client:
        assert (
            dashboards.sync(dashboards.load_definition(), client, True, lambda s: None)
            > 0
        )
        assert fake.writes() == []


def test_key_only_in_authorization_header() -> None:
    fake = Fake()
    with serve(fake) as client:
        dashboards.sync(dashboards.load_definition(), client, say=lambda s: None)
    assert fake.requests
    for method, path, body, auth in fake.requests:
        assert auth["authorization"] == f"Bearer {KEY}"
        assert KEY not in path and KEY not in json.dumps(body)


def test_check_rejects_duplicate_name_missing_kind_and_unknown_event() -> None:
    good = dashboards.load_definition()
    assert dashboards.problems(good) == []
    dup = copy.deepcopy(good)
    dup["insights"].append(copy.deepcopy(dup["insights"][0]))
    assert any("duplicate" in p for p in dashboards.problems(dup))
    nokind = copy.deepcopy(good)
    del nokind["insights"][0]["query"]["kind"]
    assert any("no kind" in p for p in dashboards.problems(nokind))
    unknown = copy.deepcopy(good)
    unknown["insights"][0]["query"]["source"]["series"][0]["event"] = "bogus"
    assert any("unknown event bogus" in p for p in dashboards.problems(unknown))


def test_queries_reference_properties_on_their_source_events() -> None:
    definition = dashboards.load_definition()
    used: set[str] = set()
    for insight in definition["insights"]:
        source = insight["query"]["source"]
        breakdowns = source.get("breakdownFilter", {}).get("breakdowns", [])
        breakdown_keys = {b["property"] for b in breakdowns if b["type"] == "event"}
        for breakdown in breakdowns:
            if breakdown["type"] == "hogql":
                breakdown_keys.update(
                    re.findall(r"properties\.(\w+)", breakdown["property"])
                )
        for series in source["series"]:
            keys = breakdown_keys | set(
                re.findall(r"properties\.(\w+)", series.get("math_hogql", ""))
            )
            if "math_property" in series:
                keys.add(series["math_property"])
            event = series["event"]
            properties = COMMON_PROPERTIES | EVENT_PROPERTIES[event]
            assert keys <= properties.keys(), (
                insight["name"],
                event,
                keys - properties.keys(),
            )
            used.update(keys)
    assert used == set(definition["properties"])


def test_game_timing_series_average_the_reported_components() -> None:
    values: dict[str, float] = {}
    for insight in dashboards.load_definition()["insights"]:
        source = insight["query"]["source"]
        if source["kind"] != "TrendsQuery":
            continue
        for series in source["series"]:
            if series["event"] != "game_finished":
                continue
            assert series["math"] == "hogql"
            name = series["custom_name"]
            # HogQL indexes arrays from one. Missing elements convert to null in the average.
            component = re.fullmatch(
                r"avg\(toFloatOrNull\(arrayElement\(JSONExtractArrayRaw\("
                r"properties\.(\w+) \?\? '\[\]'\), ([1-9]\d*)\)\)\)",
                series["math_hogql"],
            )
            assert component, name
            key, index = component.groups()
            sample = EVENT_PROPERTIES["game_finished"][key]
            assert isinstance(sample, list) and int(index) <= len(sample), name
            value = sample[int(index) - 1]
            assert type(value) in (int, float), name
            assert name not in values
            values[name] = value
    assert values == {
        "Mean game p50": 8.3,
        "Mean game p95": 12.2,
        "Mean game p99": 16.7,
        "Mean game thinking p50": 12.4,
        "Mean game thinking p95": 71.5,
        "Mean game thinking p99": 96.3,
        "Mean game thinking max": 107.2,
        "Mean game wall p50": 19.8,
        "Mean game wall p95": 84.9,
        "Mean game wall p99": 111.2,
        "Mean game wall max": 125.4,
    }


def test_unconfigured_sync_exits_zero(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Any
) -> None:
    monkeypatch.setenv("VELLUM_SECRETS", str(tmp_path / "none.toml"))
    args = type("A", (), {"dry_run": False})()
    assert dashboards.run_sync(args) == 0  # type: ignore[arg-type]
