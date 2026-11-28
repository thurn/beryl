"""`by bugs serve`: receives the bug reports phones upload and files a ticket for each.

A phone build with an endpoint (docs/beryl-3d.md, "Bug reports") posts one bundle per saved
report (`bug_bundles`, version 2) to `POST /bug-reports`. The server listens on 127.0.0.1 only.
Tailscale Serve publishes it over HTTPS to the tailnet and names the tailnet user who sent each
request in the `Tailscale-User-Login` header. A request without that header (Funnel traffic, a
tagged device) or from another user gets 403.

A valid upload is stored as a report in the bugs folder (`bugs.bugs_dir()`), where `by bugs
list`, `file` and `done` see it, and a pending marker `.receiver/pending/<id>` is written
beside it. Both are on disk before the phone gets its 202. One worker thread files a ticket for
each marker, attaches the report's files, and then deletes the marker. A marker left by a
restart is filed when the server starts again.

With `--https-port`, the server also records the HTTPS URL that Tailscale Serve publishes it
at in `.receiver/endpoint` while it runs. An iOS device build that is given no
`BERYL_BUG_ENDPOINT` reads that record (`published_endpoint`), so a phone built on the machine
that receives reports uploads to it, and a build anywhere else uploads nothing.
"""

from __future__ import annotations

import argparse
import json
import os
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import threading
import traceback
import zipfile
import zlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from . import bug_bundles, bugs, system

ROUTE: str = "/bug-reports"
LOGIN_HEADER: str = "Tailscale-User-Login"
# The largest upload accepted, before its body is read.
MAX_BODY: int = 64 * 1024**2
# How long the worker waits after a pass that failed, doubling to the cap.
BACKOFF: tuple[float, float] = (30.0, 30 * 60.0)
# What reading or checking a malformed ZIP can raise, besides `ValueError`.
BAD_ZIP: tuple[type[Exception], ...] = (
    zipfile.BadZipFile,
    zlib.error,
    EOFError,
    NotImplementedError,
    RuntimeError,
)


def endpoint_file(root: Path) -> Path:
    """Where a running receiver records the URL its uploads go to."""
    return root / ".receiver" / "endpoint"


def tailnet_host() -> str | None:
    """This machine's name on the tailnet, such as `jarvis.example.ts.net`, or `None` when
    Tailscale is missing or signed out."""
    tailscale = shutil.which("tailscale")
    if tailscale is None:
        return None
    try:
        done = subprocess.run(
            [tailscale, "status", "--json"],
            capture_output=True,
            text=True,
            timeout=30,
            check=True,
        )
        name = json.loads(done.stdout)["Self"]["DNSName"]
    except (OSError, subprocess.SubprocessError, ValueError, KeyError, TypeError):
        return None
    return name.rstrip(".") if isinstance(name, str) and name else None


def publish_endpoint(root: Path, https_port: int, local_port: int) -> str | None:
    """Records the URL Tailscale Serve publishes the receiver at, and the loopback port it
    listens on, and returns the URL. Returns `None`, recording nothing, when the machine's
    tailnet name is unknown."""
    host = tailnet_host()
    if host is None:
        return None
    url = f"https://{host}:{https_port}{ROUTE}"
    file = endpoint_file(root)
    file.parent.mkdir(parents=True, exist_ok=True)
    file.write_text(json.dumps({"endpoint": url, "port": local_port}))
    return url


def published_endpoint(root: Path) -> str | None:
    """The URL of the receiver for the bugs folder `root`, or `None` when none is running:
    no record, an unreadable one, or nothing listening on the recorded loopback port (a
    receiver that was killed leaves its record behind)."""
    try:
        record = json.loads(endpoint_file(root).read_text())
        url, port = record["endpoint"], record["port"]
        if not isinstance(url, str) or not isinstance(port, int):
            return None
        with socket.create_connection(("127.0.0.1", port), timeout=2):
            return url
    except (OSError, ValueError, KeyError, TypeError):
        return None


class Rejected(ValueError):
    """The upload is invalid, and resending it would not help (400)."""


def log(message: str) -> None:
    print(f"bug-receiver: {message}", file=sys.stderr, flush=True)


def fsync_dir(folder: Path) -> None:
    """Makes the entries of `folder` durable. Windows cannot open a folder to sync it."""
    if sys.platform == "win32":
        return
    descriptor = os.open(folder, os.O_RDONLY)
    try:
        os.fsync(descriptor)
    finally:
        os.close(descriptor)


def fsync_tree(folder: Path) -> None:
    """Makes every file in `folder`, and the folder's entries, durable."""
    for path in folder.iterdir():
        with path.open("rb") as file:
            os.fsync(file.fileno())
    fsync_dir(folder)


class Receiver:
    """The bugs folder `root`, the uploads it accepts and the worker that files them."""

    def __init__(
        self, root: Path, allow_login: str, backoff: tuple[float, float] = BACKOFF
    ) -> None:
        self.root: Path = root
        self.allow_login: str = allow_login
        self.pending: Path = root / ".receiver" / "pending"
        self.backoff: tuple[float, float] = backoff
        self.wake: threading.Event = threading.Event()
        self.stopping: threading.Event = threading.Event()
        # Notified after each pass of the worker, with `settled` true when it left no marker.
        self.passed: threading.Condition = threading.Condition()
        self.settled: bool = False
        self.worker: threading.Thread = threading.Thread(
            target=self.work, name="bug-filer", daemon=True
        )

    def start(self) -> None:
        self.pending.mkdir(parents=True, exist_ok=True)
        self.worker.start()

    def stop(self) -> None:
        self.stopping.set()
        self.wake.set()
        self.worker.join()

    def receive(self, body: Path, staging: Path) -> str:
        """Stores the bundle at `body` as a report and marks it pending, using the empty
        folder `staging`. Returns the report's ID. Raises `Rejected` for an invalid bundle and
        `OSError` when the report could not be stored."""
        try:
            with zipfile.ZipFile(body) as archive:
                ids = bug_bundles.stage_bundle(archive, staging, bug_bundles.UPLOAD)
        except BAD_ZIP as error:
            raise Rejected(f"not a readable ZIP: {error}") from error
        except ValueError as error:
            raise Rejected(str(error)) from error
        if len(ids) != 1:
            raise Rejected("the bundle names no report")
        (key,) = ids
        fsync_tree(staging / key)
        fsync_dir(staging)
        if bug_bundles.adopt_report(staging / key, self.root):
            fsync_dir(self.root)
            self.mark(key)
            log(f"{key}: stored")
        else:
            # A repeat, such as after the phone lost the 202: the stored report stands. It is
            # filed again only if no ticket is known for it yet.
            stored = bugs.load(self.root / key) or bugs.load(
                self.root / bugs.DONE / key
            )
            if stored is None or not stored.ticket:
                self.mark(key)
            log(f"{key}: already stored")
        self.wake.set()
        return key

    def mark(self, key: str) -> None:
        """Writes the pending marker of report `key` durably."""
        marker = self.pending / key
        with marker.open("wb") as file:
            os.fsync(file.fileno())
        fsync_dir(self.pending)

    def work(self) -> None:
        """Files the pending reports, oldest first, until stopped. A pass in which any failed
        is followed by a wait that doubles each time, and a pass with none by a wait for the
        next upload."""
        delay = self.backoff[0]
        while not self.stopping.is_set():
            self.wake.clear()
            failed = False
            for marker in sorted(self.pending.iterdir()):
                if self.stopping.is_set():
                    return
                try:
                    self.file(marker.name)
                    marker.unlink(missing_ok=True)
                except (OSError, bugs.TicketError) as error:
                    log(f"{marker.name}: filing failed, will retry: {error}")
                    failed = True
                except Exception:
                    # Anything else is a bug here or a report this code cannot read. It is
                    # retried like any failure, so that the worker, and the reports after
                    # this one, carry on.
                    log(
                        f"{marker.name}: filing failed, will retry:\n{traceback.format_exc()}"
                    )
                    failed = True
            with self.passed:
                self.settled = not failed and not any(self.pending.iterdir())
                self.passed.notify_all()
            if failed:
                self.wake.wait(delay)
                delay = min(delay * 2, self.backoff[1])
            else:
                delay = self.backoff[0]
                self.wake.wait()

    def file(self, key: str) -> None:
        """Finds or files the ticket of report `key`, records it on the report, and attaches
        what the ticket lacks."""
        with system.file_lock(self.root / ".triage.lock"):
            report = bugs.load(self.root / key) or bugs.load(
                self.root / bugs.DONE / key
            )
            if report is None:
                log(f"{key}: the report is gone, dropping its pending marker")
                return
            # The report's own field, then the `bug-report:<id>` label, then a new ticket.
            ticket = report.ticket or bugs.file_ticket(report)
            if report.ticket != ticket:
                status = {"status": "filed"} if report.status == "open" else {}
                bugs.update(report, ticket=ticket, **status)
            names = bugs.attach_missing(report, ticket)
        attached = f", attached {', '.join(names)}" if names else ""
        log(f"{key}: filed as {ticket}{attached}")

    def wait_settled(self, timeout: float) -> bool:
        """Waits for a pass of the worker that leaves no marker. For tests."""
        with self.passed:
            self.settled = False
            self.wake.set()
            return self.passed.wait_for(lambda: self.settled, timeout)


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    @property
    def receiver(self) -> Receiver:
        server = self.server
        assert isinstance(server, Server)
        return server.receiver

    def log_message(self, format: str, *args: object) -> None:
        log(f"{self.address_string()} {format % args}")

    def login(self) -> str | None:
        return self.headers.get(LOGIN_HEADER)

    def reply(self, status: int, body: dict[str, str] | str) -> None:
        data = (
            json.dumps(body) if isinstance(body, dict) else body.rstrip("\n") + "\n"
        ).encode()
        self.send_response(status)
        content_type = "application/json" if isinstance(body, dict) else "text/plain"
        self.send_header("Content-Type", f"{content_type}; charset=utf-8")
        self.send_header("Content-Length", str(len(data)))
        if status >= 300:
            # The body of a refused request is left unread.
            self.close_connection = True
            self.send_header("Connection", "close")
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(data)

    def refused(self) -> bool:
        """Answers a request that is not a POST of a bundle from the allowed login, and
        returns whether it did."""
        receiver = self.receiver
        if self.login() != receiver.allow_login:
            self.reply(403, "forbidden")
        elif self.path != ROUTE:
            self.reply(404, "not found")
        elif self.command != "POST":
            self.reply(405, "method not allowed")
        else:
            return False
        return True

    def do_GET(self) -> None:
        self.refused()

    def do_HEAD(self) -> None:
        self.refused()

    def do_PUT(self) -> None:
        self.refused()

    def do_DELETE(self) -> None:
        self.refused()

    def do_PATCH(self) -> None:
        self.refused()

    def do_POST(self) -> None:
        if self.refused():
            return
        if self.headers.get_content_type() != "application/zip":
            self.reply(415, "the body must be application/zip")
            return
        declared = self.headers.get("Content-Length")
        if declared is None:
            self.reply(411, "Content-Length is required")
            return
        try:
            length = int(declared)
        except ValueError:
            length = -1
        if length < 0:
            self.reply(400, "invalid Content-Length")
            return
        if length > MAX_BODY:
            self.reply(413, f"the body is over {MAX_BODY} bytes")
            return
        receiver = self.receiver
        try:
            receiver.root.mkdir(parents=True, exist_ok=True)
            with tempfile.TemporaryDirectory(
                dir=receiver.root, prefix=".upload-"
            ) as temp:
                body = Path(temp) / "upload.zip"
                with body.open("wb") as file:
                    left = length
                    while left:
                        chunk = self.rfile.read(min(left, 1024**2))
                        if not chunk:
                            raise Rejected("the body ended early")
                        file.write(chunk)
                        left -= len(chunk)
                staging = Path(temp) / "reports"
                staging.mkdir()
                key = receiver.receive(body, staging)
        except ValueError as error:
            log(f"rejected an upload: {error}")
            self.reply(400, str(error))
            return
        except OSError as error:
            log(f"could not store an upload: {error}")
            self.reply(503, "could not store the report")
            return
        self.reply(202, {"id": key})


class Server(ThreadingHTTPServer):
    daemon_threads = True

    def __init__(
        self, receiver: Receiver, port: int, handler: type[Handler] = Handler
    ) -> None:
        self.receiver: Receiver = receiver
        super().__init__(("127.0.0.1", port), handler)


def serve(args: argparse.Namespace) -> int:
    root = bugs.bugs_dir()
    receiver = Receiver(root, args.allow_login)
    receiver.start()
    server = Server(receiver, args.port)
    log(f"receiving {ROUTE} on 127.0.0.1:{server.server_port} into {root}")
    if args.https_port is not None:
        url = publish_endpoint(root, args.https_port, server.server_port)
        log(f"building iOS devices will upload to {url}" if url else "no tailnet name")
    # A stop from launchd is a SIGTERM, which by default ends the process without cleanup.
    signal.signal(signal.SIGTERM, signal.default_int_handler)
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass
    finally:
        endpoint_file(root).unlink(missing_ok=True)
        server.server_close()
    return 0


def register(parser: argparse.ArgumentParser) -> None:
    parser.add_argument(
        "--port", type=int, required=True, help="the loopback port to listen on"
    )
    parser.add_argument(
        "--allow-login",
        required=True,
        help="the tailnet login (Tailscale-User-Login) allowed to upload",
    )
    parser.add_argument(
        "--https-port",
        type=int,
        help="the port Tailscale Serve publishes the receiver on over HTTPS; while the "
        "server runs, iOS device builds without BERYL_BUG_ENDPOINT upload there",
    )
    parser.set_defaults(func=serve)
