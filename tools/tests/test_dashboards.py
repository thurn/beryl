"""`by dashboards` against a loopback stand-in for PostHog's API."""

import copy
import json
import re
import threading
from collections.abc import Iterator
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from typing import Any

import pytest

from beryl_tools import dashboards

KEY = "phx_secret_personal_key"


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


def test_definition_properties_listed() -> None:
    assert dashboards.load_definition()["properties"]


def test_unconfigured_sync_exits_zero(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Any
) -> None:
    monkeypatch.setenv("BERYL_SECRETS", str(tmp_path / "none.toml"))
    args = type("A", (), {"dry_run": False})()
    assert dashboards.run_sync(args) == 0  # type: ignore[arg-type]
