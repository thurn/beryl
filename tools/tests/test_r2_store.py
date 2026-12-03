"""`R2Store` against a loopback server that checks the signed headers."""

import hashlib
import http.server
import logging
import threading
import urllib.parse
from typing import Any, cast
from collections.abc import Iterator
from pathlib import Path

import pytest

from beryl_tools.publish import r2
from beryl_tools.publish.store import MUST_NOT_EXIST, PreconditionFailed

SECRET: str = "s3cr3t-value-never-logged"
KEY_ID: str = "AKIDLOOPBACK"


class Server(http.server.ThreadingHTTPServer):
    def __init__(self) -> None:
        super().__init__(("127.0.0.1", 0), Handler)
        self.objects: dict[str, tuple[bytes, str]] = {}
        self.requests: list[dict[str, Any]] = []
        self.fail_next = 0  # answer this many requests with 503 first
        self.auth_headers: list[str] = []


class Handler(http.server.BaseHTTPRequestHandler):

    def log_message(self, format: str, *args: Any) -> None:
        pass

    def _reply(self, status: int, body: bytes = b"", etag: str | None = None) -> None:
        self.send_response(status)
        if etag:
            self.send_header("ETag", f'"{etag}"')
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(body)

    def _handle(self) -> None:
        length = int(self.headers.get("Content-Length", 0))
        body = self.rfile.read(length) if length else b""
        srv = cast(Server, self.server)
        srv.auth_headers.append(self.headers.get("Authorization", ""))
        assert self.headers["x-amz-content-sha256"] == hashlib.sha256(body).hexdigest()
        assert self.headers["Authorization"].startswith(
            f"AWS4-HMAC-SHA256 Credential={KEY_ID}/20260101/auto/s3/aws4_request"
        )
        assert "host" in self.headers["Authorization"]
        srv.requests.append(
            {
                "method": self.command,
                "path": self.path,
                "headers": {k.lower(): v for k, v in self.headers.items()},
            }
        )
        if srv.fail_next:
            srv.fail_next -= 1
            return self._reply(503)
        path, _, query = self.path.partition("?")
        assert path.startswith("/bucket")
        key = path[len("/bucket/") :]
        current = srv.objects.get(key)
        if self.command == "PUT":
            if self.headers.get("If-None-Match") == "*" and current:
                return self._reply(412)
            match = self.headers.get("If-Match")
            if match and (current is None or f'"{current[1]}"' != match):
                return self._reply(412)
            etag = hashlib.md5(body).hexdigest()
            srv.objects[key] = (body, etag)
            return self._reply(200, etag=etag)
        if self.command in ("GET", "HEAD") and path == "/bucket":
            return self._list(query)
        if self.command == "DELETE":
            srv.objects.pop(key, None)
            return self._reply(204)
        if current is None:
            return self._reply(404)
        self._reply(200, current[0], current[1])

    def _list(self, query: str) -> None:
        params = {
            k: v[0]
            for k, v in urllib.parse.parse_qs(query, keep_blank_values=True).items()
        }
        assert params["list-type"] == "2"
        keys = sorted(
            k
            for k in cast(Server, self.server).objects
            if k.startswith(params["prefix"])
        )
        start = (
            int(params["continuation-token"]) if "continuation-token" in params else 0
        )
        page = keys[start : start + 2]
        more = start + 2 < len(keys)
        xml = '<?xml version="1.0"?><ListBucketResult xmlns="http://s3.amazonaws.com/doc/2006-03-01/">'
        xml += f"<IsTruncated>{'true' if more else 'false'}</IsTruncated>"
        xml += "".join(f"<Contents><Key>{k}</Key></Contents>" for k in page)
        if more:
            xml += f"<NextContinuationToken>{start + 2}</NextContinuationToken>"
        xml += "</ListBucketResult>"
        self._reply(200, xml.encode())

    def do_GET(self) -> None:
        self._handle()

    def do_PUT(self) -> None:
        self._handle()

    def do_HEAD(self) -> None:
        self._handle()

    def do_DELETE(self) -> None:
        self._handle()


@pytest.fixture
def server() -> Iterator[Server]:
    srv = Server()
    thread = threading.Thread(target=srv.serve_forever, daemon=True)
    thread.start()
    yield srv
    srv.shutdown()
    srv.server_close()


@pytest.fixture
def delays() -> list[float]:
    return []


@pytest.fixture
def store(server: Server, delays: list[float]) -> r2.R2Store:
    import datetime

    return r2.R2Store(
        "acct", "bucket", KEY_ID, SECRET,
        endpoint=f"http://127.0.0.1:{server.server_port}",
        now=lambda: datetime.datetime(2026, 1, 1, tzinfo=datetime.timezone.utc),
        sleep=delays.append,
    )  # fmt: skip


CC: str = "public, max-age=300"


def test_put_get_exists_delete(store: r2.R2Store) -> None:
    assert store.get("a/b c.json") is None
    assert not store.exists("a/b c.json")
    etag = store.put("a/b c.json", b"hello", "application/json", CC)
    assert store.get("a/b c.json") == (b"hello", etag)
    assert store.exists("a/b c.json")
    store.delete("a/b c.json")
    assert not store.exists("a/b c.json")


def test_put_sends_content_type_and_cache_control(
    store: r2.R2Store, server: Server
) -> None:
    store.put("k", b"x", "text/html", "public, max-age=31536000, immutable")
    headers = server.requests[-1]["headers"]
    assert headers["content-type"] == "text/html"
    assert headers["cache-control"] == "public, max-age=31536000, immutable"


def test_conditional_put_succeeds_then_conflicts(store: r2.R2Store) -> None:
    etag = store.put("state", b"1", "application/json", CC, if_match=MUST_NOT_EXIST)
    with pytest.raises(PreconditionFailed):
        store.put("state", b"2", "application/json", CC, if_match=MUST_NOT_EXIST)
    new = store.put("state", b"2", "application/json", CC, if_match=etag)
    with pytest.raises(PreconditionFailed):
        store.put("state", b"3", "application/json", CC, if_match=etag)
    assert store.get("state") == (b"2", new)


def test_list_spans_two_pages(store: r2.R2Store, server: Server) -> None:
    for i in range(3):
        store.put(f"files/{i}", b"x", "application/octet-stream", CC)
    store.put("other/0", b"x", "application/octet-stream", CC)
    assert store.list("files/") == ["files/0", "files/1", "files/2"]
    pages = [r for r in server.requests if r["method"] == "GET"]
    assert len(pages) == 2
    assert "continuation-token=2" in pages[1]["path"]


def test_retries_503_then_succeeds(
    store: r2.R2Store, server: Server, delays: list[float]
) -> None:
    server.fail_next = 3
    store.put("k", b"x", "text/plain", CC)
    assert len(server.requests) == 4
    assert len(delays) == 3


def test_gives_up_after_three_retries(store: r2.R2Store, server: Server) -> None:
    server.fail_next = 4
    with pytest.raises(r2.R2Error):
        store.put("k", b"x", "text/plain", CC)
    assert len(server.requests) == 4


def test_retries_connection_errors(delays: list[float]) -> None:
    dead = r2.R2Store(
        "a",
        "bucket",
        KEY_ID,
        SECRET,
        endpoint="http://127.0.0.1:1",
        sleep=delays.append,
    )
    with pytest.raises(r2.R2Error):
        dead.exists("k")
    assert len(delays) == 3


def test_put_file_streams_and_put_if_absent_skips(
    store: r2.R2Store, server: Server, tmp_path: Path
) -> None:
    f = tmp_path / "blob"
    f.write_bytes(b"z" * 6_000_000)  # over 5 MiB, still one PUT
    assert store.put_if_absent("files/abc", f, "application/octet-stream", CC)
    puts = [r for r in server.requests if r["method"] == "PUT"]
    assert len(puts) == 1
    assert (
        puts[0]["headers"]["x-amz-content-sha256"]
        == hashlib.sha256(f.read_bytes()).hexdigest()
    )
    assert not store.put_if_absent("files/abc", f, "application/octet-stream", CC)
    assert len([r for r in server.requests if r["method"] == "PUT"]) == 1


def test_no_secret_or_signature_in_logs(
    store: r2.R2Store, server: Server, caplog: pytest.LogCaptureFixture
) -> None:
    with caplog.at_level(logging.DEBUG):
        store.put("k", b"x", "text/plain", CC)
        store.get("k")
        server.fail_next = 1
        store.exists("k")
        with pytest.raises(PreconditionFailed):
            store.put("k", b"y", "text/plain", CC, if_match=MUST_NOT_EXIST)
    assert caplog.records
    text = caplog.text + repr(store)
    assert SECRET not in text
    for auth in server.auth_headers:
        assert auth.rsplit("Signature=", 1)[1] not in text
