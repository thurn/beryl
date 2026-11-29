"""`just client ios-smoke --upload`: a debug build in the headless Simulator saves a bug report
while nothing listens at its endpoint, and uploads it exactly once to `by bugs serve` when it
next comes to the foreground.

The app replays a recording on a landscape iPad at scale 2. Debug notifications send
touch and text inputs through the host to file the frozen table. The loopback receiver
uses a stand-in for Ignite and supplies the allowed login as Tailscale Serve does.
"""

from __future__ import annotations

import json
import os
import re
import shutil
import socket
import struct
import subprocess
import tempfile
import threading
import time
from collections.abc import Callable
from pathlib import Path
from typing import Any
from zipfile import ZipFile

from .. import bug_receiver, bugs
from .. import mobile_sdk as mobile
from .. import paths as repo_paths, system
from . import app, phone
from .ios_smoke import HOST_LOG, post_notification, read_if_present, simctl
from .phone_log import lines, logged_inputs

LOGIN: str = "smoke@example.com"
IPAD: str = "com.apple.CoreSimulator.SimDeviceType.iPad-Air-11-inch-M4"
IMAGES = ("screenshot.png", "window.png")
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


class CaptureReceiver(bug_receiver.Receiver):
    """Keeps the ZIP so the test can compare all three copies of the capture."""

    def __init__(self, run: Path) -> None:
        super().__init__(run / "received", LOGIN)
        self.archive: Path = run / "upload.zip"

    def receive(self, body: Path, staging: Path) -> str:
        shutil.copyfile(body, self.archive)
        return super().receive(body, staging)


def run_ios_upload(fixture: str) -> int:
    label = "ios-smoke --upload"
    bundle = phone.ios_app("iphonesimulator", release=False, sign=False)
    run = phone.out_dir("phone") / f"{phone.run_name()}-ios-upload"
    run.mkdir()
    recording = run / "capture.json"
    if (
        app.build()
        or subprocess.run(
            [str(app.BINARY), "--fixture", fixture, "--write-fixture", str(recording)],
            check=False,
        ).returncode
    ):
        return 1
    with system.file_lock(repo_paths.cache_root() / "ios-smoke.lock"):
        udid, booted = mobile.simulator("Beryl Capture iPad", IPAD)
        mobile.boot(udid)
        faults: list[str] = []
        try:
            mobile.install(udid, bundle)
            container = Path(
                simctl(udid, "get_app_container", phone.BUNDLE, "data").strip()
            )
            for selection in ("crop", "whole"):
                case = run / selection
                case.mkdir()
                faults.extend(exercise(udid, container, recording, case, selection))
        except (OSError, RuntimeError, ValueError, subprocess.SubprocessError) as error:
            faults.append(str(error))
        finally:
            mobile.run("xcrun", "simctl", "terminate", udid, phone.BUNDLE)
            if not booted:
                mobile.run("xcrun", "simctl", "shutdown", udid)
    print(f"{label}: evidence {run}")
    for fault in faults:
        print(f"{label}: FAILED: {fault}")
    if not faults:
        print(f"{label}: both reports captured, uploaded once and filed")
    return 1 if faults else 0


def exercise(
    udid: str, container: Path, recording: Path, case: Path, selection: str
) -> list[str]:
    documents: Path = container / "Documents"
    support = container / "Library" / "Application Support"
    receipts = support / "bug-uploads" / "receipts"
    mobile.run("xcrun", "simctl", "terminate", udid, phone.BUNDLE)
    documents.mkdir(parents=True, exist_ok=True)
    for old in [
        *documents.glob("*.jsonl"),
        documents / HOST_LOG,
        documents / phone.ERRORS,
    ]:
        old.unlink(missing_ok=True)
    folder = documents / "capture-bugs"
    shutil.rmtree(folder, ignore_errors=True)
    shutil.copyfile(recording, documents / recording.name)
    port = free_port()
    launched = simctl_launch(udid, port, recording.stem, folder)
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

    def frames() -> list[dict[str, Any]]:
        return [
            item
            for log in documents.glob("*.jsonl")
            for item in lines(read_if_present(log))
        ]

    def at_rest() -> str | None:
        return "settled" if any("summary" in item for item in frames()) else None

    def landscape() -> str | None:
        for surface in logged_inputs(frames(), "surface"):
            if (surface["width"], surface["height"], surface["scale"]) == (
                1180,
                820,
                2,
            ):
                return "landscape"
        return None

    wait_for(line("(bug-upload idle)"), alive, "the uploader to learn the bugs folder")
    post_notification(udid, "bug-landscape")
    wait_for(landscape, alive, "the reported iPad size and scale")
    wait_for(at_rest, alive, "the fixture to come to rest")
    post_notification(udid, "bug-open")
    wait_for(
        line("(bug-open ready)"), alive, "the bug report to finish freezing the table"
    )
    post_notification(udid, f"bug-{selection}")
    wait_for(line("(begin-text-entry)"), alive, "the report's description field")
    post_notification(udid, "bug-submit")

    # The receiver is offline for the first attempt. Foregrounding the app retries it.
    key = wait_for(line(r"bug-upload failed: (\S+)"), alive, "the offline try to fail")
    shutil.copytree(folder / key, case / "saved")
    background()

    tickets = Tickets()
    original = bugs.ignite_ticket
    # pyre-ignore[9]: a stand-in for the real command
    bugs.ignite_ticket = tickets
    receiver = CaptureReceiver(case)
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
        stored = [p.name for p in receiver.root.iterdir() if not p.name.startswith(".")]
    finally:
        server.shutdown()
        server.server_close()
        receiver.stop()
        bugs.ignite_ticket = original
    (case / HOST_LOG).write_text("\n".join(host()) + "\n", encoding="utf-8")
    (case / "attachments.json").write_text(
        json.dumps(tickets.attached), encoding="utf-8"
    )
    faults = faults_of(tickets, stored, key, receipts, host())
    if not faults:
        faults.extend(capture_faults(case, key, selection))
    return [f"{selection}: {fault}" for fault in faults]


def simctl_launch(udid: str, port: int, fixture: str, folder: Path) -> str:
    return subprocess.run(
        ["xcrun", "simctl", "launch", udid, phone.BUNDLE],
        env={
            **os.environ,
            "SIMCTL_CHILD_BERYL_CLIENT_FIXTURE": fixture,
            "SIMCTL_CHILD_BERYL_BUGS": str(folder),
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
        wanted = {
            *IMAGES,
            "report.md",
            "tree.txt",
            "frames.jsonl.gz",
            "fixture.json",
            "ui.json",
        }
        if not wanted <= attached:
            faults.append(f"the ticket lacks {sorted(wanted - attached)}")
    receipt = receipts / f"{key}.json"
    if not receipt.is_file() or json.loads(receipt.read_text())["status"] != "uploaded":
        faults.append(f"no receipt of the upload at {receipt}")
    return faults


def capture_faults(case: Path, key: str, selection: str) -> list[str]:
    saved = case / "saved"
    ui = json.loads((saved / "ui.json").read_text())
    page = ui["page"]
    if (page["width"], page["height"], page["scale"]) != (1180, 820, 2):
        return [f"expected the iPad surface at scale 2, got {page}"]
    region = ui["region"]
    bounds = tuple(
        round(region[k] * page["scale"]) for k in ("x", "y", "width", "height")
    )
    intended = (466, 1232, 1491, 395) if selection == "crop" else (0, 0, 2360, 1640)
    if bounds != intended:
        return [f"selected {bounds}, expected {intended} in physical pixels"]
    with ZipFile(case / "upload.zip") as archive:
        manifest = json.loads(archive.read("manifest.json"))
        if manifest["reports"] != [key]:
            return [f"the upload manifest does not name just {key}"]
        if (
            archive.read(f"reports/{key}/report.md")
            != (saved / "report.md").read_bytes()
        ):
            return ["the report text changed between the saved report and the ZIP"]
        for name in (*IMAGES, "fixture.json", "tree.txt", "ui.json"):
            original = (saved / name).read_bytes()
            if archive.read(f"reports/{key}/{name}") != original:
                return [f"{name} changed between the saved report and the ZIP"]
            if (case / "received" / key / name).read_bytes() != original:
                return [f"{name} changed between the saved report and the receiver"]

    filed = (case / "received" / key / "report.md").read_text()
    if "Native iPad capture smoke" not in filed:
        return ["the filed report lost the submitted description"]
    if 'region "bug report"' in (saved / "tree.txt").read_text():
        return ["the picture includes the report sheet"]
    with tempfile.TemporaryDirectory(prefix="beryl-bitmaps-") as directory:
        temp = Path(directory)
        full_size, full = decode_png(saved / "window.png", temp / "window.bmp")
        shot_size, shot = decode_png(saved / "screenshot.png", temp / "screenshot.bmp")
        x, y, width, height = intended
        if full_size != (2360, 1640) or shot_size != (width, height):
            return [
                f"unexpected PNG dimensions, window {full_size}, screenshot {shot_size}"
            ]
        row = full_size[0] * 4
        crop = b"".join(
            full[py * row + x * 4 : py * row + (x + width) * 4]
            for py in range(y, y + height)
        )
        if shot != crop:
            return [
                "the screenshot pixels differ from the selected region of the window"
            ]
    return []


def decode_png(image: Path, target: Path) -> tuple[tuple[int, int], bytes]:
    """Returns the dimensions and top-down pixel rows decoded by macOS ImageIO."""
    result = subprocess.run(
        ["sips", "-s", "format", "bmp", str(image), "--out", str(target)],
        capture_output=True,
        text=True,
        check=False,
    )
    if result.returncode:
        raise RuntimeError(f"could not decode {image}: {result.stderr.strip()}")
    bitmap = target.read_bytes()
    offset = struct.unpack_from("<I", bitmap, 10)[0]
    width, height, _, depth = struct.unpack_from("<iiHH", bitmap, 18)
    pixels = bitmap[offset:]
    if depth != 32 or len(pixels) != width * abs(height) * 4:
        raise RuntimeError(f"unexpected bitmap format decoding {image}")
    if height > 0:
        row = width * 4
        pixels = b"".join(
            pixels[i * row : (i + 1) * row] for i in reversed(range(height))
        )
    return (width, abs(height)), pixels
