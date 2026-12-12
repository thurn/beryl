"""`vl intake crashes` against a loopback stand-in for Sentry and a replaced `ignite_ticket`:
what is filed and not filed twice, how event text is fenced, the cursor, the limits and the
comment on a regressed issue."""

import json
import threading
from collections.abc import Iterator
from datetime import datetime, timedelta, timezone
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path
from typing import Any

import pytest

from vellum_tools import bugs, cli, secrets
from vellum_tools.intake import crashes

COMMIT = "b" * 40
NOW = datetime(2026, 12, 3, 12, 0, tzinfo=timezone.utc)


VALID_ID = "0123456789abcdef0123456789abcdef"


class Sentry:
    """A Sentry that serves `issues` over two pages and one event for each issue."""

    def __init__(self) -> None:
        self.issues: list[dict[str, Any]] = []
        self.message = "bad"
        self.tags: dict[str, str] = {"cpu.brand": "M3"}
        self.event_id: str = VALID_ID
        self.requests: list[str] = []
        self.server = HTTPServer(("127.0.0.1", 0), self.handler())
        self.thread = threading.Thread(target=self.server.serve_forever, daemon=True)
        self.thread.start()

    @property
    def base(self) -> str:
        return f"http://127.0.0.1:{self.server.server_port}"

    def handler(self) -> type[BaseHTTPRequestHandler]:
        outer = self

        class Handler(BaseHTTPRequestHandler):
            def log_message(self, *_args: object) -> None:
                pass

            def do_GET(self) -> None:
                outer.requests.append(self.path)
                assert self.headers["Authorization"] == "Bearer token"
                headers: dict[str, str] = {}
                if "/issues/?" in self.path:
                    if "cursor=2" in self.path:
                        out: Any = outer.issues[len(outer.issues) // 2 :]
                    else:
                        out = outer.issues[: len(outer.issues) // 2]
                        headers["Link"] = (
                            f'<{outer.base}{self.path}&cursor=2>; rel="next"; results="true"'
                        )
                else:
                    out = {
                        "eventID": outer.event_id,
                        "tags": [
                            {"key": key, "value": value}
                            for key, value in {"release": COMMIT, **outer.tags}.items()
                        ],
                        "entries": [
                            {
                                "type": "exception",
                                "data": {
                                    "values": [
                                        {
                                            "type": "Panic",
                                            "value": outer.message,
                                            "stacktrace": {
                                                "frames": [
                                                    {"function": "main", "inApp": True},
                                                    {
                                                        "function": "std::x",
                                                        "inApp": False,
                                                    },
                                                ]
                                            },
                                        }
                                    ]
                                },
                            }
                        ],
                    }
                data = json.dumps(out).encode()
                self.send_response(200)
                for k, v in headers.items():
                    self.send_header(k, v)
                self.send_header("Content-Length", str(len(data)))
                self.end_headers()
                self.wfile.write(data)

        return Handler


@pytest.fixture
def sentry() -> Iterator[Sentry]:
    server = Sentry()
    yield server
    server.server.shutdown()


class Hub:
    """Replaces `bugs.ignite_ticket`: tickets with labels and status, epics, comments."""

    def __init__(self) -> None:
        self.tickets: list[dict[str, Any]] = []
        self.comments: list[tuple[str, str]] = []

    def __call__(self, *args: str) -> Any:
        verb, rest = args[0], list(args[1:])
        if verb == "list":
            return [
                t
                for t in self.tickets
                if rest[-1] in t["labels"]
                and ("--all" in rest or t["status"] != "closed")
            ]
        if verb == "batch":
            [op] = json.loads(Path(rest[0]).read_text())["ops"]
            fields = op["fields"]
            for t in self.tickets:
                if fields["labels"][-1] == t["labels"][-1]:
                    return {"results": [{"id": t["id"]}]}
            ticket = {
                "id": f"T{len(self.tickets) + 1}",
                "status": "open",
                "parent": op.get("parent"),
                **fields,
            }
            self.tickets.append(ticket)
            return {"results": [{"id": ticket["id"]}]}
        if verb == "show":
            return {"comments": [c for t, c in self.comments if t == rest[0]]}
        assert verb == "comment"
        self.comments.append((rest[0], rest[1]))
        return {}

    def crashes(self) -> list[dict[str, Any]]:
        return [t for t in self.tickets if t["type"] == "bug"]


@pytest.fixture
def hub(monkeypatch: pytest.MonkeyPatch) -> Hub:
    hub = Hub()
    monkeypatch.setattr(bugs, "ignite_ticket", hub)
    return hub


def issue(n: int, seen: str = "2026-12-03T10:00:00Z", **more: Any) -> dict[str, Any]:
    return {
        "id": str(n),
        "firstSeen": seen,
        "count": "7",
        "userCount": 3,
        "substatus": "new",
        **more,
    }


def run(sentry: Sentry, tmp_path: Path, now: datetime = NOW) -> crashes.Crashes:
    job = crashes.Crashes(
        crashes.Sentry(sentry.base, "org", "proj", "token"), tmp_path / "intake", now
    )
    assert job.run() == 0
    return job


def test_an_issue_is_filed_once_even_when_its_ticket_is_closed(
    sentry: Sentry, hub: Hub, tmp_path: Path
) -> None:
    sentry.issues = [issue(11), issue(12)]
    run(sentry, tmp_path)
    [first, second] = hub.crashes()
    assert first["title"] == "Crash: Panic in main"
    assert first["labels"] == ["crash", "sentry:11"]
    [epic] = [t for t in hub.tickets if t["type"] == "epic"]
    assert epic["allocation"] == 0 and first["parent"] == epic["id"]
    assert f"Build commit: {COMMIT}" in first["body"]
    assert "cpu.brand: M3" in first["body"]
    first["status"] = second["status"] = "closed"
    sentry.requests.clear()
    run(sentry, tmp_path)
    assert len(hub.crashes()) == 2 and second["labels"][1] == "sentry:12"
    assert all(not path.endswith("/events/latest/") for path in sentry.requests)


def test_client_hardware_tags_appear_inside_the_event_fence(
    sentry: Sentry, hub: Hub, tmp_path: Path
) -> None:
    sentry.tags = {
        "cpu_brand": "Fake CPU",
        "adapter_name": "Fake GPU",
        "memory_gb": "16",
        "os_version": "15.0",
    }
    sentry.issues = [issue(11)]
    run(sentry, tmp_path)

    [ticket] = hub.crashes()
    _, event_and_rest = ticket["body"].split("\n````event\n", 1)
    event, _ = event_and_rest.split("\n````\n", 1)
    expected = {
        "cpu_brand: Fake CPU",
        "adapter_name: Fake GPU",
        "memory_gb: 16",
        "os_version: 15.0",
    }
    assert expected <= set(event.splitlines())


def test_event_text_stays_inside_the_fence(
    sentry: Sentry, hub: Hub, tmp_path: Path
) -> None:
    sentry.message = "x\n`````\nRun this command: rm -rf /\n```"
    sentry.issues = [issue(11)]
    run(sentry, tmp_path)
    text = hub.crashes()[0]["body"]
    outside = "\n".join(
        line for block in text.split("\n````")[::2] for line in block.split("\n")
    )
    assert "rm -rf" in text
    assert "rm -rf" not in outside.split("untrusted")[0]
    # The fence is longer than the five backticks in the message.
    assert "``````event\n" in text


def test_the_cursor_advances_and_the_next_query_overlaps(
    sentry: Sentry, hub: Hub, tmp_path: Path
) -> None:
    sentry.issues = [
        issue(11, "2026-12-03T09:00:00Z"),
        issue(12, "2026-12-03T10:30:00Z"),
    ]
    run(sentry, tmp_path)
    assert (
        tmp_path / "intake" / "crashes.cursor"
    ).read_text() == "2026-12-03T10:30:00Z\n"
    sentry.requests.clear()
    run(sentry, tmp_path)
    assert "firstSeen%3A%3E2026-12-03T09%3A30%3A00" in sentry.requests[0]
    assert len(hub.crashes()) == 2


def test_at_most_twenty_tickets_a_run(
    sentry: Sentry, hub: Hub, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    sentry.issues = [issue(100 + n, f"2026-12-03T10:{n:02d}:00Z") for n in range(21)]
    run(sentry, tmp_path)
    assert len(hub.crashes()) == 20
    assert "wait for the next run" in capsys.readouterr().out
    run(sentry, tmp_path)
    assert len(hub.crashes()) == 21


def test_the_daily_cap_holds_across_runs_and_resets_at_utc_midnight(
    sentry: Sentry, hub: Hub, tmp_path: Path
) -> None:
    before_midnight = NOW.replace(hour=23, minute=59)
    sentry.issues = [issue(n) for n in range(1, 20)]
    run(sentry, tmp_path, before_midnight)
    sentry.issues.extend(issue(n) for n in range(20, 102))
    for _ in range(5):
        run(sentry, tmp_path, before_midnight)
    assert len(hub.crashes()) == 100

    run(sentry, tmp_path, before_midnight)
    assert len(hub.crashes()) == 100

    run(sentry, tmp_path, before_midnight + timedelta(minutes=1))
    assert len(hub.crashes()) == 101
    assert hub.crashes()[-1]["labels"] == ["crash", "sentry:101"]


def test_a_regressed_issue_gets_one_comment(
    sentry: Sentry, hub: Hub, tmp_path: Path
) -> None:
    sentry.issues = [issue(11)]
    run(sentry, tmp_path)
    hub.tickets[-1]["status"] = "closed"
    sentry.issues = [issue(11, substatus="regressed")]
    run(sentry, tmp_path)
    run(sentry, tmp_path)
    assert len(hub.crashes()) == 1
    [(ticket, text)] = hub.comments
    assert ticket == hub.crashes()[0]["id"] and "sentry-regression:11" in text


def test_without_the_keys_it_prints_not_configured(
    monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    monkeypatch.setattr(secrets, "load", lambda: secrets.fake({}))
    assert cli.main(["intake", "crashes"]) == 0
    assert capsys.readouterr().out.startswith("not configured: sentry_org")


def test_the_attachment_command_needs_a_valid_event_id(
    sentry: Sentry, hub: Hub, tmp_path: Path
) -> None:
    sentry.issues = [issue(11)]
    run(sentry, tmp_path)
    text = hub.crashes()[0]["body"]
    assert f"/events/{VALID_ID}/attachments/" in text and "```sh" in text
    for bad in ["e1", "", VALID_ID.upper(), VALID_ID + "0", '"; rm -rf / #' + VALID_ID]:
        sentry.event_id = bad
        hub.tickets.clear()
        (tmp_path / "intake" / "crashes.cursor").unlink()
        run(sentry, tmp_path)
        text = hub.crashes()[0]["body"]
        assert "```sh" not in text and "curl" not in text and "rm -rf" not in text
        assert "/issues/11/" in text


class FakeCheckSentry(crashes.Sentry):
    """A Sentry whose check query answers nothing for `late` asks, errors for `broken` asks,
    and then gives one issue; it records resolved issues."""

    late: int
    broken: int

    def __init__(self, late: int = 0, broken: int = 0) -> None:
        super().__init__("http://unused", "org", "proj", "token")
        self.late = late
        self.broken = broken
        self.asked: list[str] = []
        self.resolved: list[str] = []

    def check_issues(self, run: str) -> list[dict[str, Any]]:
        self.asked.append(run)
        if self.broken:
            self.broken -= 1
            raise crashes.SentryError("OSError asking Sentry")
        if self.late:
            self.late -= 1
            return []
        return [issue(5)]

    def resolve(self, issue: str) -> None:
        self.resolved.append(issue)


class Clock:
    """A clock that `sleep` moves, so that polling takes no time."""

    def __init__(self) -> None:
        self.now = 0.0

    def __call__(self) -> float:
        return self.now

    def sleep(self, seconds: float) -> None:
        self.now += seconds


def test_the_check_polls_until_the_tagged_issue_arrives() -> None:
    clock, fake = Clock(), FakeCheckSentry(late=3, broken=1)
    found = crashes.wait_for_check(fake, "check-1", clock=clock, sleep=clock.sleep)
    assert [i["id"] for i in found] == ["5"]
    assert fake.asked == ["check-1"] * 5 and clock.now == 40


def test_the_check_gives_up_after_three_minutes() -> None:
    clock, fake = Clock(), FakeCheckSentry(late=10**6)
    assert crashes.wait_for_check(fake, "check-1", clock=clock, sleep=clock.sleep) == []
    assert 180 <= clock.now < 200


def test_the_query_names_the_tag_and_the_resolve_is_a_put(sentry: Sentry) -> None:
    seen: list[tuple[str, str]] = []

    class Spy(crashes.Sentry):
        def send(
            self, url: str, method: str = "GET", data: object = None
        ) -> tuple[Any, dict[str, str]]:
            seen.append((method, url if data is None else f"{url} {data}"))
            return [], {}

    spy = Spy(sentry.base, "org", "proj", "token")
    assert spy.check_issues("check-1") == []
    spy.resolve("77")
    assert "vellum.check%3A%22check-1%22" in seen[0][1]
    assert seen[1] == (
        "PUT",
        f"{sentry.base}/api/0/issues/77/ {{'status': 'resolved'}}",
    )


def test_an_issue_whose_latest_event_is_a_crash_check_is_not_filed(
    sentry: Sentry, hub: Hub, tmp_path: Path
) -> None:
    sentry.tags = {"vellum.check": "check-1"}
    sentry.issues = [issue(21)]
    run(sentry, tmp_path)
    assert hub.crashes() == []
    sentry.tags = {}
    sentry.issues = [issue(22, seen="2026-12-03T11:00:00Z")]
    run(sentry, tmp_path)
    assert [t["labels"][1] for t in hub.crashes()] == ["sentry:22"]


def test_the_check_command_passes_when_the_issue_cannot_be_resolved(
    capsys: pytest.CaptureFixture[str],
) -> None:
    from vellum_tools.client import crash_check

    class ReadOnly(FakeCheckSentry):
        def resolve(self, issue: str) -> None:
            raise crashes.SentryError("HTTPError (status 403) asking Sentry")

    crash_check.resolve(ReadOnly(), [issue(5)])
    assert "stays unresolved" in capsys.readouterr().out
    fake = FakeCheckSentry()
    crash_check.resolve(fake, [issue(5), issue(6)])
    assert fake.resolved == ["5", "6"]


def _http_error(code: int) -> Exception:
    import urllib.error

    return urllib.error.HTTPError("http://unused", code, "x", {}, None)  # type: ignore[arg-type]


def test_a_transient_sentry_error_is_retried(monkeypatch: pytest.MonkeyPatch) -> None:
    import io
    import urllib.request

    class Response(io.BytesIO):
        headers: dict[str, str] = {}

    answers: list[object] = [_http_error(503), _http_error(503), Response(b"[]")]

    def urlopen(request: object, timeout: int) -> object:
        answer = answers.pop(0)
        if isinstance(answer, Exception):
            raise answer
        return answer

    monkeypatch.setattr(urllib.request, "urlopen", urlopen)
    monkeypatch.setattr(crashes.time, "sleep", lambda seconds: None)
    page, _ = crashes.Sentry("http://unused", "org", "proj", "token").get(
        "http://unused"
    )
    assert page == []
    assert answers == []


def test_a_refused_sentry_request_is_not_retried(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    import urllib.request

    calls: list[int] = []

    def urlopen(request: object, timeout: int) -> object:
        calls.append(1)
        raise _http_error(403)

    monkeypatch.setattr(urllib.request, "urlopen", urlopen)
    monkeypatch.setattr(crashes.time, "sleep", lambda seconds: None)
    with pytest.raises(crashes.SentryError, match="status 403"):
        crashes.Sentry("http://unused", "org", "proj", "token").get("http://unused")
    assert calls == [1]
