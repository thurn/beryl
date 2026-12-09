"""The cloud report hook posts a session's digest and usage once, retries after a failure and
does nothing without a report token."""

import json
import shutil
import threading
from collections.abc import Iterator
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

import pytest

from vellum_tools import cloud_report

FIXTURE: Path = Path(__file__).parent / "fixtures" / "cloud-session-transcript.jsonl"
SESSION: str = "sess-1"


class FakeHub:
    """A hub on localhost that records every request and can be made to fail."""

    def __init__(self) -> None:
        self.requests: list[tuple[str, str, str | None, bytes]] = []
        self.status: int = 200
        hub = self

        class Handler(BaseHTTPRequestHandler):
            def handle_request(self) -> None:
                length = int(self.headers.get("Content-Length", "0"))
                body = self.rfile.read(length)
                hub.requests.append(
                    (self.command, self.path, self.headers.get("Authorization"), body)
                )
                self.send_response(hub.status)
                self.send_header("Content-Length", "2")
                self.end_headers()
                self.wfile.write(b"{}")

            do_POST = handle_request  # noqa: N815
            do_PUT = handle_request  # noqa: N815

            def log_message(self, *args: object) -> None:
                pass

        self.server: ThreadingHTTPServer = ThreadingHTTPServer(
            ("127.0.0.1", 0), Handler
        )
        self.thread: threading.Thread = threading.Thread(
            target=self.server.serve_forever, daemon=True
        )
        self.thread.start()

    @property
    def address(self) -> str:
        return f"http://127.0.0.1:{self.server.server_address[1]}"

    def posted(self, path: str) -> list[dict[str, object]]:
        return [
            json.loads(body)
            for _, route, _, body in self.requests
            if route == f"/cloud/v1{path}"
        ]


@pytest.fixture
def hub() -> Iterator[FakeHub]:
    fake = FakeHub()
    yield fake
    fake.server.shutdown()
    fake.server.server_close()


class Session:
    """A home with the transcript, a cloud directory with a report token and a state directory."""

    def __init__(self, root: Path, hub: FakeHub) -> None:
        self.home: Path = root / "home"
        self.projects: Path = self.home / ".claude" / "projects" / "-home-user-vellum"
        self.projects.mkdir(parents=True)
        self.transcript: Path = self.projects / f"{SESSION}.jsonl"
        self.cloud: Path = root / "cloud"
        self.cloud.mkdir()
        self.write_session(hub.address)
        self.state: Path = root / "state"
        self.state.mkdir()
        self.env: dict[str, str] = {
            "IGNITE_CLOUD_DIR": str(self.cloud),
            "CLAUDE_CODE_SESSION_ID": SESSION,
        }

    def write_session(self, listener: str, report_token: str = "igcr_token") -> None:
        """The session file as `ignite start --cloud-code` writes it (`CloudSessionFile`)."""
        tokens = {
            "session": SESSION,
            "ticket": "T.1",
            "machine": f"cloud-{SESSION}",
            "work_token": "igcw_work",
            "work_expires_at": "2026-12-03T00:00:00Z",
            "report_token": report_token,
            "report_expires_at": "2026-12-03T02:00:00Z",
        }
        session_file = self.cloud / "session.json"
        session_file.write_text(json.dumps({"listener": listener, "tokens": tokens}))

    def call(self, name: str = "PostToolUse") -> int:
        return cloud_report.run(
            {"hook_event_name": name}, self.env, self.home, self.state
        )


@pytest.fixture
def session(tmp_path: Path, hub: FakeHub) -> Session:
    made = Session(tmp_path, hub)
    shutil.copy(FIXTURE, made.transcript)
    return made


def test_digest_lines_are_posted_once(session: Session, hub: FakeHub) -> None:
    assert session.call() == 0
    assert session.call() == 0
    digests = hub.posted("/digest")
    assert len(digests) == 1
    lines = digests[0]["lines"]
    assert [(line["kind"], line["text"]) for line in lines] == [  # type: ignore[index]
        ("assistant", "Reading the files."),
        ("tool", "Bash: ls tools"),
        ("tool_result", "a.py\nb.py"),
        ("tool", "Bash: ignite land"),
        ("tool_result", "landed"),
        ("assistant", "Done."),
    ]
    assert [line["index"] for line in lines] == list(range(6))  # type: ignore[index]
    assert [line.get("call") for line in lines] == [None, None, 1, None, 3, None]  # type: ignore[attr-defined]
    assert {line["session"] for line in lines} == {SESSION}  # type: ignore[index]
    assert digests[0]["model"] == "claude-sonnet-5-5"
    assert {auth for _, _, auth, _ in hub.requests} == {"Bearer igcr_token"}


def test_new_lines_continue_the_numbering(session: Session, hub: FakeHub) -> None:
    whole = FIXTURE.read_text().splitlines(keepends=True)
    session.transcript.write_text("".join(whole[:4]))
    session.call()
    session.transcript.write_text("".join(whole))
    session.call()
    first, second = hub.posted("/digest")
    assert [line["index"] for line in second["lines"]] == [3, 4, 5]  # type: ignore[index]
    assert second["lines"][1]["call"] == 3  # type: ignore[index]
    assert len(first["lines"]) == 3  # type: ignore[arg-type]


def test_a_partial_last_line_waits(session: Session, hub: FakeHub) -> None:
    whole = FIXTURE.read_text()
    session.transcript.write_text(whole + '{"type":"assistant","message":')
    session.call("Stop")
    assert len(hub.posted("/digest")[0]["lines"]) == 6  # type: ignore[arg-type]


def test_usage_is_one_request_per_request_id(session: Session, hub: FakeHub) -> None:
    session.call("Stop")
    (usage,) = hub.posted("/usage")
    requests = usage["requests"]
    assert [request["request"] for request in requests] == ["req_1", "req_2", "req_3"]  # type: ignore[index]
    # `req_1` was written twice, and its later, larger usage counts once.
    assert requests[0]["output_tokens"] == 20  # type: ignore[index]
    assert sum(request["output_tokens"] for request in requests) == 31  # type: ignore[index, union-attr]
    assert sum(request["cache_read_input_tokens"] for request in requests) == 230  # type: ignore[index, union-attr]
    assert requests[0]["at"] == "2026-12-01T10:00:02.000Z"  # type: ignore[index]
    session.call("Stop")
    assert len(hub.posted("/usage")) == 1


def test_the_request_still_streaming_waits_for_the_stop(
    session: Session, hub: FakeHub
) -> None:
    session.call("PostToolUse")
    (usage,) = hub.posted("/usage")
    assert [r["request"] for r in usage["requests"]] == ["req_1", "req_2"]  # type: ignore[index]
    session.call("Stop")
    assert [r["request"] for r in hub.posted("/usage")[1]["requests"]] == ["req_3"]  # type: ignore[index]


def test_a_failed_post_is_retried_from_where_it_stopped(
    session: Session, hub: FakeHub
) -> None:
    hub.status = 500
    assert session.call("Stop") == 0
    assert not hub.posted("/usage")
    first_try = len(hub.posted("/digest"))
    assert first_try == 1
    hub.status = 200
    assert session.call("Stop") == 0
    assert len(hub.posted("/digest")) == 2
    assert hub.posted("/digest")[1] == hub.posted("/digest")[0]
    assert len(hub.posted("/usage")) == 1
    session.call("Stop")
    assert len(hub.posted("/digest")) == 2


def test_an_unreachable_hub_is_retried_later(session: Session, hub: FakeHub) -> None:
    session.write_session("http://127.0.0.1:1")
    assert session.call() == 0
    session.write_session(hub.address)
    session.call()
    assert len(hub.posted("/digest")) == 1


def test_the_whole_transcript_goes_once_after_land(
    session: Session, hub: FakeHub
) -> None:
    session.call("PostToolUse")
    assert not [r for r in hub.requests if r[0] == "PUT"]
    session.call("Stop")
    session.call("Stop")
    puts = [r for r in hub.requests if r[0] == "PUT"]
    assert len(puts) == 1
    assert puts[0][1] == "/cloud/v1/transcript"
    assert puts[0][3] == FIXTURE.read_bytes()


def test_no_transcript_before_the_ticket_ends(session: Session, hub: FakeHub) -> None:
    kept = FIXTURE.read_text().splitlines(keepends=True)[:4]
    session.transcript.write_text("".join(kept))
    session.call("Stop")
    assert not [r for r in hub.requests if r[0] == "PUT"]


def test_nothing_is_posted_or_read_without_a_report_token(
    session: Session, hub: FakeHub
) -> None:
    (session.cloud / "session.json").unlink()
    # A transcript that cannot be read would raise if the hook opened it.
    session.transcript.unlink()
    session.transcript.mkdir()
    assert session.call("Stop") == 0
    assert hub.requests == []
    assert list(session.state.iterdir()) == []


def test_no_transcript_found_is_a_no_op(session: Session, hub: FakeHub) -> None:
    session.transcript.unlink()
    assert session.call() == 0
    assert hub.requests == []


def test_the_transcript_path_of_the_hook_input_is_read(
    session: Session, hub: FakeHub
) -> None:
    """In a cloud container the hook may not see `CLAUDE_CODE_SESSION_ID`; its input names the
    transcript."""
    moved = session.home / "elsewhere.jsonl"
    session.transcript.rename(moved)
    env = {"IGNITE_CLOUD_DIR": str(session.cloud)}
    event = {"hook_event_name": "PostToolUse", "transcript_path": str(moved)}
    assert cloud_report.run(event, env, session.home, session.state) == 0
    assert hub.posted("/digest")
