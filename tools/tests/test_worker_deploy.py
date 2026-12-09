"""`vl worker deploy` and `status` against a loopback server that records every request and
behaves like the parts of Cloudflare's API the tool calls."""

import json
from typing import Any
import threading
from collections.abc import Iterator
from contextlib import contextmanager
from dataclasses import dataclass, field
from email import message_from_bytes
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path

import pytest

from vellum_tools import cli, worker_deploy

TOKEN = "tok-SECRET-0123456789"
ACCOUNT = "acct123"


@dataclass
class Cloud:
    port: int = 0
    buckets: set[str] = field(default_factory=set)
    rules: list[dict[str, Any]] = field(default_factory=list)
    scripts: set[str] = field(default_factory=set)
    requests: list[tuple[str, str, dict[str, str], bytes]] = field(default_factory=list)

    def calls(self) -> list[str]:
        return [f"{m} {p}" for m, p, _, _ in self.requests]


@contextmanager
def serve() -> Iterator[Cloud]:
    cloud = Cloud()

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *args: object) -> None:
            pass

        def reply(self, status: int, result: object) -> None:
            ok = status < 300
            data = json.dumps(
                {
                    "success": ok,
                    "result": result if ok else None,
                    "errors": [] if ok else [{"code": 10006, "message": "not found"}],
                }
            ).encode()
            self.send_response(status)
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)

        def handle_any(self) -> None:
            length = int(self.headers.get("Content-Length") or 0)
            body = self.rfile.read(length)
            cloud.requests.append(
                (self.command, self.path, dict(self.headers.items()), body)
            )
            base = f"/accounts/{ACCOUNT}"
            path = self.path
            if path == f"{base}/r2/buckets" and self.command == "POST":
                cloud.buckets.add(json.loads(body)["name"])
                self.reply(200, {"name": json.loads(body)["name"]})
            elif path.startswith(f"{base}/r2/buckets/"):
                name = path.split("/")[5]
                if name not in cloud.buckets:
                    self.reply(404, None)
                elif path.endswith("/lifecycle") and self.command == "PUT":
                    cloud.rules = json.loads(body)["rules"]
                    self.reply(200, {})
                elif path.endswith("/lifecycle"):
                    self.reply(200, {"rules": cloud.rules})
                else:
                    self.reply(200, {"name": name})
            elif (
                path == f"{base}/workers/scripts/vellum-intake"
                and self.command == "PUT"
            ):
                cloud.scripts.add("vellum-intake")
                self.reply(200, {})
            elif path == f"{base}/workers/scripts":
                self.reply(
                    200,
                    [
                        {"id": s, "modified_on": "2026-12-03T01:02:03Z"}
                        for s in cloud.scripts
                    ],
                )
            elif path.endswith("/subdomain") and "/scripts/" in path:
                self.reply(200, {"enabled": True})
            elif path == f"{base}/workers/subdomain":
                self.reply(200, {"subdomain": "owner"})
            else:
                self.reply(404, None)

        do_GET = do_POST = do_PUT = handle_any

    server = HTTPServer(("127.0.0.1", 0), Handler)
    cloud.port = server.server_address[1]
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    try:
        yield cloud
    finally:
        server.shutdown()
        server.server_close()


@pytest.fixture
def secrets_file(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> Path:
    path = tmp_path / "secrets.toml"
    path.write_text(f'cloudflare_api_token = "{TOKEN}"\nr2_account_id = "{ACCOUNT}"\n')
    path.chmod(0o600)
    monkeypatch.setenv("VELLUM_SECRETS", str(path))
    return path


def run(cloud: Cloud, *args: str) -> int:
    return cli.main(["worker", "--api", f"http://127.0.0.1:{cloud.port}", *args])


def test_deploy_calls_in_order_with_metadata(
    secrets_file: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    with serve() as cloud:
        assert run(cloud, "deploy") == 0
    base = f"/accounts/{ACCOUNT}"
    assert cloud.calls() == [
        f"GET {base}/r2/buckets/vellum-reports",
        f"POST {base}/r2/buckets",
        f"PUT {base}/r2/buckets/vellum-reports/lifecycle",
        f"PUT {base}/workers/scripts/vellum-intake",
        f"POST {base}/workers/scripts/vellum-intake/subdomain",
        f"GET {base}/workers/subdomain",
    ]
    assert [r["conditions"]["prefix"] for r in cloud.rules] == ["", "counts/"]
    ages = [r["deleteObjectsTransition"]["condition"]["maxAge"] for r in cloud.rules]
    assert ages == [90 * 86400, 2 * 86400]
    _, _, headers, body = cloud.requests[3]
    message = message_from_bytes(
        b"Content-Type: " + headers["Content-Type"].encode() + b"\r\n\r\n" + body
    )
    parts = {
        p.get_param("name", header="content-disposition"): p
        for p in message.get_payload()
    }
    # The main module imports `limits.mjs`; Cloudflare refuses an upload that lacks it.
    assert set(parts) == {"metadata", "worker.mjs", "limits.mjs"}
    metadata = json.loads(parts["metadata"].get_payload())
    assert metadata["main_module"] == "worker.mjs"
    assert metadata["compatibility_date"]
    bindings = {b["name"]: b for b in metadata["bindings"]}
    assert bindings["BUCKET"] == {
        "type": "r2_bucket",
        "name": "BUCKET",
        "bucket_name": "vellum-reports",
    }
    assert bindings["SALT"]["type"] == "secret_text"
    assert len(bindings["SALT"]["text"]) == 64
    assert parts["worker.mjs"].get_payload().startswith("// The intake Worker")
    assert TOKEN.encode() not in body
    out = capsys.readouterr()
    assert "https://vellum-intake.owner.workers.dev" in out.out
    assert TOKEN not in out.out + out.err
    # The salt is kept for the next deploy, in a file still private, and never printed.
    salt = bindings["SALT"]["text"]
    assert f'worker_salt = "{salt}"' in secrets_file.read_text()
    assert secrets_file.stat().st_mode & 0o777 == 0o600
    assert salt not in out.out + out.err
    assert all(r[2]["Authorization"] == f"Bearer {TOKEN}" for r in cloud.requests)


def test_second_deploy_creates_nothing_twice(secrets_file: Path) -> None:
    with serve() as cloud:
        assert run(cloud, "deploy") == 0
        first_salt = secrets_file.read_text()
        assert run(cloud, "deploy") == 0
    assert cloud.calls().count(f"POST /accounts/{ACCOUNT}/r2/buckets") == 1
    assert secrets_file.read_text() == first_salt
    assert len(cloud.rules) == 2


def test_missing_token_lists_permissions(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    path = tmp_path / "s.toml"
    path.write_text('r2_account_id = "x"\n')
    path.chmod(0o600)
    monkeypatch.setenv("VELLUM_SECRETS", str(path))
    with serve() as cloud:
        assert run(cloud, "deploy") == 1
    assert cloud.requests == []
    err = capsys.readouterr().err
    assert "Workers Scripts" in err and "Workers R2 Storage" in err and "Edit" in err
    assert "dashboard" in err


def test_dry_run_sends_nothing_and_needs_no_token(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    monkeypatch.setenv("VELLUM_SECRETS", str(tmp_path / "none.toml"))
    with serve() as cloud:
        assert run(cloud, "deploy", "--dry-run") == 0
    assert cloud.requests == []
    out = capsys.readouterr().out
    assert "r2/buckets/vellum-reports/lifecycle" in out
    assert not (tmp_path / "none.toml").exists()


def test_dry_run_hides_token(
    secrets_file: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    with serve() as cloud:
        assert run(cloud, "deploy", "--dry-run") == 0
    assert cloud.requests == []
    assert TOKEN not in capsys.readouterr().out
    assert "worker_salt" not in secrets_file.read_text()


def test_api_error_is_reported_without_token(
    secrets_file: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    with serve() as cloud:
        cloud.port = cloud.port  # the server answers 404 to the unknown account below
        secrets_file.write_text(
            f'cloudflare_api_token = "{TOKEN}"\nr2_account_id = "other"\n'
        )
        assert run(cloud, "deploy") == 1
    err = capsys.readouterr().err
    assert "not found" in err and TOKEN not in err


def test_status_uses_only_get(
    secrets_file: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    with serve() as cloud:
        assert run(cloud, "status") == 0
        before = capsys.readouterr().out
        assert "absent" in before
        assert run(cloud, "deploy") == 0
        capsys.readouterr()
        cloud.requests.clear()
        assert run(cloud, "status") == 0
    out = capsys.readouterr().out
    assert "bucket vellum-reports: present" in out
    assert "expire-90-days" in out and "expire-counts-2-days" in out
    assert "2026-12-03T01:02:03Z" in out
    assert {m for m, _, _, _ in cloud.requests} == {"GET"}
    assert TOKEN not in out
