"""`just client ios-smoke --upload`: a debug build in the headless Simulator saves a bug report
while nothing listens at its endpoint, and uploads it exactly once to `by bugs serve` when it
next comes to the foreground.

The app is launched as a player starts it, with no recording, so it saves reports in
`Documents/bugs`, and with `BERYL_BUG_ENDPOINT` set to a loopback port, which a debug build
accepts from its launch environment. The report is the one the debug host's `save-bug` hook
writes and announces, as a save does. The receiver runs in this process on a temporary bugs
folder, with a stand-in for `ignite` and a handler that stands in for Tailscale Serve by naming
the allowed login on every request.
"""

from __future__ import annotations

import json
import os
import re
import shutil
import socket
import subprocess
import tempfile
import threading
import time
from collections.abc import Callable
from pathlib import Path
from typing import Any

from .. import bug_receiver, bugs
from .. import mobile_sdk as mobile
from .. import paths as repo_paths, system
from . import phone
from .ios_smoke import HOST_LOG, post_notification, read_if_present, simctl

LOGIN: str = "smoke@example.com"
# How long one step may take before it counts as hung. A failed try waits 5 seconds first.
STEP_LIMIT_S: int = 90


class Tickets:
    """A stand-in for `ignite ticket`: makes one ticket per request key and records what is
    attached to each."""

    def __init__(self) -> None:
        self.created: dict[str, dict[str, Any]] = {}
        self.attached: dict[str, list[str]] = {}

    def __call__(self, *args: str) -> Any:
        verb = args[0]
        if verb == "list":
            return []
        if verb == "batch":
            [create] = json.loads(Path(args[1]).read_text(encoding="utf-8"))["ops"]
            key = create["request_key"]
            if key not in self.created:
                self.created[key] = {**create, "id": f"T{len(self.created) + 1}"}
            return {"results": [{"id": self.created[key]["id"]}]}
        if verb == "attachment":
            names = self.attached.get(args[2], [])
            return {"attachments": [{"name": name} for name in names]}
        assert verb == "attach", args
        files = [Path(a).name for a in args[2:] if a != "--no-comment"]
        self.attached.setdefault(args[1], []).extend(files)
        return {"id": args[1]}


class TailnetHandler(bug_receiver.Handler):
    """Names the allowed login on every request, as Tailscale Serve does for that user."""

    def login(self) -> str | None:
        return LOGIN


def free_port() -> int:
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        return int(probe.getsockname()[1])


def wait_for(
    check: Callable[[], str | None], alive: Callable[[], bool], what: str
) -> str:
    """Polls `check` until it returns a value, or raises when the app dies or the step hangs."""
    deadline = time.monotonic() + STEP_LIMIT_S
    while time.monotonic() < deadline:
        if (found := check()) is not None:
            return found
        if not alive():
            raise RuntimeError(f"the app stopped while waiting for {what}")
        time.sleep(0.25)
    raise RuntimeError(f"timed out waiting for {what}")


def run_ios_upload() -> int:
    label = "ios-smoke --upload"
    bundle = phone.ios_app("iphonesimulator", release=False, sign=False)
    port = free_port()
    with system.file_lock(repo_paths.cache_root() / "ios-smoke.lock"):
        udid, booted = mobile.simulator()
        mobile.boot(udid)
        try:
            mobile.install(udid, bundle)
            container = Path(
                simctl(udid, "get_app_container", phone.BUNDLE, "data").strip()
            )
            faults = exercise(udid, container, port)
        except RuntimeError as error:
            faults = [str(error)]
        finally:
            mobile.run("xcrun", "simctl", "terminate", udid, phone.BUNDLE)
            if not booted:
                mobile.run("xcrun", "simctl", "shutdown", udid)
    for fault in faults:
        print(f"{label}: FAILED: {fault}")
    if not faults:
        print(f"{label}: the report was uploaded once and filed")
    return 1 if faults else 0


def exercise(udid: str, container: Path, port: int) -> list[str]:
    documents: Path = container / "Documents"
    support: Path = container / "Library" / "Application Support"
    receipts: Path = support / "bug-uploads" / "receipts"
    documents.mkdir(parents=True, exist_ok=True)
    for old in [
        *documents.glob("*.jsonl"),
        documents / HOST_LOG,
        documents / phone.ERRORS,
    ]:
        old.unlink(missing_ok=True)
    for folder in (support / "bug-uploads", documents / "bugs"):
        shutil.rmtree(folder, ignore_errors=True)
    launched = simctl_launch(udid, port)
    pid: int = int(launched.rsplit(":", 1)[1])

    def alive() -> bool:
        return mobile.alive(pid)

    def host() -> list[str]:
        return read_if_present(documents / HOST_LOG).splitlines()

    def line(pattern: str, after: int = 0) -> Callable[[], str | None]:
        compiled: re.Pattern[str] = re.compile(pattern)

        def found() -> str | None:
            for text in host()[after:]:
                if match := compiled.fullmatch(text):
                    return match.group(1)
            return None

        return found

    def background() -> None:
        lost = host().count("surface-lost")
        simctl(udid, "launch", "com.apple.Preferences")
        wait_for(
            lambda: "yes" if host().count("surface-lost") > lost else None,
            alive,
            "Beryl to go to the background",
        )

    # The library names the bugs folder after the first frame. The receiver is not up yet, so
    # the report's first try fails.
    wait_for(line("(bug-upload idle)"), alive, "the uploader to learn the bugs folder")
    post_notification(udid, "save-bug")
    key = wait_for(line(r"bug-upload failed: (\S+)"), alive, "the offline try to fail")
    background()

    tickets = Tickets()
    original = bugs.ignite_ticket
    # pyre-ignore[9]: a stand-in for the real command
    bugs.ignite_ticket = tickets
    with tempfile.TemporaryDirectory(prefix="beryl-receiver-") as root:
        receiver = bug_receiver.Receiver(Path(root), LOGIN)
        receiver.start()
        server = bug_receiver.Server(receiver, port, TailnetHandler)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            seen = len(host())
            simctl(udid, "launch", phone.BUNDLE)
            wait_for(
                line(rf"bug-upload uploaded: ({re.escape(key)})", seen),
                alive,
                "the upload",
            )
            if not receiver.wait_settled(STEP_LIMIT_S):
                return ["the receiver did not file the report"]
            background()
            seen = len(host())
            simctl(udid, "launch", phone.BUNDLE)
            wait_for(line("(bug-upload idle)", seen), alive, "the second foreground")
            stored = [
                p.name for p in Path(root).iterdir() if not p.name.startswith(".")
            ]
        finally:
            server.shutdown()
            server.server_close()
            receiver.stop()
            bugs.ignite_ticket = original
    return faults_of(tickets, stored, key, receipts, host())


def simctl_launch(udid: str, port: int) -> str:
    return subprocess.run(
        [
            *[
                "xcrun",
                "simctl",
                "launch",
                "--terminate-running-process",
                udid,
                phone.BUNDLE,
            ]
        ],
        env={
            **os.environ,
            "SIMCTL_CHILD_BERYL_BUG_ENDPOINT": f"http://127.0.0.1:{port}/bug-reports",
        },
        capture_output=True,
        text=True,
        check=True,
    ).stdout


def faults_of(
    tickets: Tickets, stored: list[str], key: str, receipts: Path, host: list[str]
) -> list[str]:
    faults: list[str] = []
    uploads = [x for x in host if x.startswith("bug-upload uploaded:")]
    if uploads != [f"bug-upload uploaded: {key}"]:
        faults.append(f"expected one upload of {key}, the host logged {uploads}")
    if stored != [key]:
        faults.append(f"the receiver stored {stored}, not [{key}]")
    epics = [c for c in tickets.created.values() if c["fields"]["type"] == "epic"]
    children = [c for c in tickets.created.values() if c["fields"]["type"] == "bug"]
    if len(epics) != 1 or epics[0]["fields"].get("allocation") != 0:
        faults.append(f"expected one parked launch epic, got {epics}")
    elif len(children) != 1 or children[0].get("parent") != epics[0]["id"]:
        faults.append(f"expected one child of {epics[0]['id']}, got {children}")
    else:
        attached = set(tickets.attached.get(children[0]["id"], []))
        wanted = {"screenshot.png", "report.md", "tree.txt", "frames.jsonl.gz"}
        if not wanted <= attached:
            faults.append(f"the ticket lacks {sorted(wanted - attached)}")
    receipt = receipts / f"{key}.json"
    if not receipt.is_file() or json.loads(receipt.read_text())["status"] != "uploaded":
        faults.append(f"no receipt of the upload at {receipt}")
    return faults
