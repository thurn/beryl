"""`vl bugs serve` as a phone reaches it: the real server on a loopback port, a temporary bugs
folder, and the stand-in for `ignite` from `test_bugs`."""

import http.client
import io
import json
import socket
import stat
import struct
import threading
import zipfile
from collections.abc import Callable, Iterator
from contextlib import contextmanager
from dataclasses import dataclass
from pathlib import Path

import pytest

from vellum_tools import bug_bundles, bug_receiver, bugs

from .test_bugs import REPORT, Ignite, fake_ignite

KEY = "20261108-143012-arrow-jumps"
LOGIN = "phone@example.com"
RUN = "a" * 32
# Waits on the worker are hang guards: each pass takes milliseconds.
HANG = 30.0


def report_text(key: str = KEY, run: str = RUN, front_id: str | None = None) -> str:
    text = REPORT.replace("20261108-143012-arrow-jumps", key)
    text = text.replace(f"id: {key}", f"id: {front_id or key}")
    return text.replace("status: open", f"client_run: {run}\nstatus: open")


def phone_bundle(
    key: str = KEY,
    run: str = RUN,
    files: dict[str, bytes] | None = None,
    reports: list[str] | None = None,
    front_id: str | None = None,
) -> bytes:
    """A version 2 bundle of one report as a phone writes it: its report.md, screenshot,
    replay, element tree and frame log, or `files` in place of those beside report.md.
    """
    if files is None:
        files = {
            "screenshot.png": b"png",
            "replay.json": b"{}",
            "tree.txt": b"tree",
            "frames.jsonl": b'{"input": {"at_ms": 1.0}}\n',
        }
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as archive:
        archive.writestr(
            "manifest.json",
            json.dumps(
                {
                    "format": "vellum-bug-reports",
                    "version": 2,
                    "reports": reports or [key],
                }
            ),
        )
        archive.writestr(f"reports/{key}/report.md", report_text(key, run, front_id))
        for name, data in files.items():
            archive.writestr(f"reports/{key}/{name}", data)
    return out.getvalue()


@dataclass
class Served:
    root: Path
    ignite: Ignite
    receiver: bug_receiver.Receiver
    port: int

    def post(
        self,
        body: bytes,
        headers: dict[str, str] | None = None,
        path: str = "/bug-reports",
    ) -> tuple[int, str]:
        """Posts `body` with the allowed login, the ZIP type and its length, or `headers` in
        their place (an empty value leaves a header out). The body is sent only when the
        length sent allows it."""
        sent = {
            bug_receiver.LOGIN_HEADER: LOGIN,
            "Content-Type": "application/zip",
            "Content-Length": str(len(body)),
            **(headers or {}),
        }
        connection = http.client.HTTPConnection("127.0.0.1", self.port, timeout=HANG)
        try:
            connection.putrequest("POST", path, skip_accept_encoding=True)
            for name, value in sent.items():
                if value:
                    connection.putheader(name, value)
            connection.endheaders()
            length = sent["Content-Length"]
            if length and int(length) <= bug_receiver.MAX_BODY:
                connection.send(body)
            response = connection.getresponse()
            return response.status, response.read().decode()
        finally:
            connection.close()

    def settle(self) -> None:
        assert self.receiver.wait_settled(HANG), "the worker left pending reports"

    def stored(self) -> list[str]:
        return sorted(p.name for p in self.root.iterdir() if not p.name.startswith("."))


@contextmanager
def start(root: Path, ignite: Ignite) -> Iterator[Served]:
    receiver = bug_receiver.Receiver(root, LOGIN, backoff=(0.01, 0.05))
    receiver.start()
    server = bug_receiver.Server(receiver, 0)
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    try:
        yield Served(root, ignite, receiver, server.server_port)
    finally:
        server.shutdown()
        server.server_close()
        receiver.stop()


@pytest.fixture
def served(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> Iterator[Served]:
    root = tmp_path / "bugs"
    monkeypatch.setenv("VELLUM_BUGS", str(root))
    with start(root, fake_ignite(monkeypatch)) as running:
        yield running


def test_only_the_allowed_login_may_post_a_bundle(served: Served) -> None:
    body = phone_bundle()
    assert served.post(body, {bug_receiver.LOGIN_HEADER: ""})[0] == 403
    assert served.post(body, {bug_receiver.LOGIN_HEADER: "other@example.com"})[0] == 403
    assert served.post(body, path="/elsewhere")[0] == 404
    connection = http.client.HTTPConnection("127.0.0.1", served.port, timeout=HANG)
    connection.request(
        "GET", "/bug-reports", headers={bug_receiver.LOGIN_HEADER: LOGIN}
    )
    assert connection.getresponse().status == 405
    connection.close()
    assert served.stored() == [] and served.ignite.commands == []


def test_the_type_and_length_are_checked_before_the_body(served: Served) -> None:
    body = phone_bundle()
    assert served.post(body, {"Content-Type": "text/plain"})[0] == 415
    assert served.post(body, {"Content-Length": ""})[0] == 411
    too_long = str(bug_receiver.MAX_BODY + 1)
    assert served.post(body, {"Content-Length": too_long})[0] == 413
    assert served.stored() == []


def symlink_bundle() -> bytes:
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w") as archive:
        archive.writestr(
            "manifest.json",
            json.dumps(
                {"format": "vellum-bug-reports", "version": 2, "reports": [KEY]}
            ),
        )
        archive.writestr(f"reports/{KEY}/report.md", report_text())
        link = zipfile.ZipInfo(f"reports/{KEY}/replay.json")
        link.external_attr = (stat.S_IFLNK | 0o777) << 16
        archive.writestr(link, "/etc/passwd")
    return out.getvalue()


def understated_bundle() -> bytes:
    """A bundle whose frame log expands to 64 KiB while its headers declare 100 bytes.
    Python's `zipfile` stops reading the entry at the declared size and then fails its CRC
    check. `stage_bundle` also counts the bytes it copies against the limit, as a second
    guard for a reader that would not stop."""
    body = phone_bundle(files={"frames.jsonl": b"0" * 65536})
    name = f"reports/{KEY}/frames.jsonl".encode()
    data = bytearray(body)
    for signature, offset in ((b"PK\x03\x04", 22), (b"PK\x01\x02", 24)):
        at = 0
        while (at := data.find(signature, at)) >= 0:
            header = 30 if signature == b"PK\x03\x04" else 46
            if data[at + header : at + header + len(name)] == name:
                struct.pack_into("<I", data, at + offset, 100)
            at += 4
    return bytes(data)


@pytest.mark.parametrize(
    "body",
    [
        pytest.param(lambda: b"not a zip", id="bad-zip"),
        pytest.param(
            lambda: phone_bundle(reports=[KEY, "20261108-150000-other"]),
            id="two-reports",
        ),
        pytest.param(
            lambda: phone_bundle(files={"notes.txt": b"x"}), id="unknown-file"
        ),
        pytest.param(symlink_bundle, id="symlink"),
        pytest.param(
            lambda: phone_bundle(front_id="20261108-150000-other"), id="id-mismatch"
        ),
        pytest.param(understated_bundle, id="understated-size"),
    ],
)
def test_a_malformed_bundle_is_rejected_and_nothing_is_kept(
    served: Served, monkeypatch: pytest.MonkeyPatch, body: Callable[[], bytes]
) -> None:
    monkeypatch.setattr(bug_bundles, "UPLOAD", bug_bundles.Limits(1, 4096))
    status, reason = served.post(body())
    assert status == 400 and reason.strip()
    assert served.stored() == []
    assert not any(served.receiver.pending.iterdir())
    assert not [p for p in served.root.iterdir() if p.name.startswith(".upload-")]


def test_an_upload_files_one_child_under_a_parked_epic(served: Served) -> None:
    status, text = served.post(phone_bundle())
    assert (status, json.loads(text)) == (202, {"id": KEY})
    served.settle()
    [ticket] = served.ignite.tickets
    [epic] = [i for i in served.ignite.issues if i.get("type") == "epic"]
    assert epic["allocation"] == 0 and epic["labels"] == [f"bug-report-run:{RUN}"]
    assert ticket["parent"] == epic["id"]
    assert ticket["labels"] == ["bug-report", f"bug-report:{KEY}", "needs:arena"]
    assert sorted(served.ignite.attached[ticket["id"]]) == [
        "frames.jsonl.gz",
        "replay.json",
        "report.md",
        "screenshot.png",
        "tree.txt",
    ]
    saved = bugs.load(served.root / KEY)
    assert saved is not None and saved.status == "filed"
    assert saved.ticket == ticket["id"]
    assert not any(served.receiver.pending.iterdir())

    # The phone lost the 202 and sends the report again: the same answer, and nothing filed.
    commands = len(served.ignite.commands)
    assert served.post(phone_bundle())[0] == 202
    served.settle()
    assert len(served.ignite.commands) == commands


def test_reports_from_one_launch_share_its_epic(served: Served) -> None:
    other = "20261108-150000-other"
    assert served.post(phone_bundle())[0] == 202
    assert served.post(phone_bundle(other))[0] == 202
    served.settle()
    assert [t["parent"] for t in served.ignite.tickets] == ["E1", "E1"]
    assert served.stored() == [KEY, other]


def test_concurrent_uploads_of_one_report_file_one_ticket(served: Served) -> None:
    body = phone_bundle()
    statuses: list[int] = []
    threads = [
        threading.Thread(target=lambda: statuses.append(served.post(body)[0]))
        for _ in range(2)
    ]
    for thread in threads:
        thread.start()
    for thread in threads:
        thread.join()
    assert statuses == [202, 202]
    served.settle()
    assert len(served.ignite.tickets) == 1


def test_a_report_already_filed_gets_only_what_its_ticket_lacks(
    served: Served,
) -> None:
    served.ignite.issues.append(
        {"id": "by-desk", "labels": ["bug-report", f"bug-report:{KEY}"]}
    )
    served.ignite.attached["by-desk"] = ["screenshot.png", "report.md"]
    assert served.post(phone_bundle())[0] == 202
    served.settle()
    assert served.ignite.tickets == []
    assert sorted(served.ignite.attached["by-desk"]) == [
        "frames.jsonl.gz",
        "replay.json",
        "report.md",
        "screenshot.png",
        "tree.txt",
    ]
    saved = bugs.load(served.root / KEY)
    assert saved is not None and saved.ticket == "by-desk"


def test_a_restart_files_the_reports_left_pending(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    root = tmp_path / "bugs"
    monkeypatch.setenv("VELLUM_BUGS", str(root))
    folder = root / KEY
    folder.mkdir(parents=True)
    (folder / "report.md").write_text(report_text())
    (folder / "screenshot.png").write_bytes(b"png")
    pending = root / ".receiver" / "pending"
    pending.mkdir(parents=True)
    (pending / KEY).touch()
    ignite = fake_ignite(monkeypatch)
    with start(root, ignite) as served:
        served.settle()
    assert len(ignite.tickets) == 1
    assert ignite.attached[ignite.tickets[0]["id"]] == ["screenshot.png", "report.md"]
    assert not (pending / KEY).exists()


def test_a_frame_log_with_an_unreadable_time_still_files(served: Served) -> None:
    huge = b'{"input": {"at_ms": 1' + b"0" * 400 + b"}}\n"
    assert served.post(phone_bundle(files={"frames.jsonl": huge}))[0] == 202
    assert served.post(phone_bundle("20261108-150000-other"))[0] == 202
    served.settle()
    assert len(served.ignite.tickets) == 2


def test_filing_that_fails_after_the_create_is_retried_on_the_same_ticket(
    served: Served,
) -> None:
    served.ignite.fail = ["attach"]
    assert served.post(phone_bundle())[0] == 202
    served.settle()
    [ticket] = served.ignite.tickets
    assert len(served.ignite.keys) == 2, "one epic and one ticket, each made once"
    assert sorted(served.ignite.attached[ticket["id"]]) == [
        "frames.jsonl.gz",
        "replay.json",
        "report.md",
        "screenshot.png",
        "tree.txt",
    ]


def test_published_endpoint_names_only_a_running_receiver(
    served: Served, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(bug_receiver, "tailnet_host", lambda: "mac.example.ts.net")
    assert bug_receiver.published_endpoint(served.root) is None
    url = bug_receiver.publish_endpoint(served.root, 8444, served.port)
    assert url == "https://mac.example.ts.net:8444/bug-reports"
    assert bug_receiver.published_endpoint(served.root) == url
    # A record left by a receiver that was killed names a port nobody listens on.
    with socket.socket() as closed:
        closed.bind(("127.0.0.1", 0))
        dead = closed.getsockname()[1]
    bug_receiver.publish_endpoint(served.root, 8444, dead)
    assert bug_receiver.published_endpoint(served.root) is None


def test_no_tailnet_name_records_no_endpoint(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(bug_receiver, "tailnet_host", lambda: None)
    assert bug_receiver.publish_endpoint(tmp_path, 8444, 1) is None
    assert bug_receiver.published_endpoint(tmp_path) is None
