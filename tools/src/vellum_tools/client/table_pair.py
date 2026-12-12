"""Open two native debug clients at the same local table."""

from __future__ import annotations

import argparse
import json
import os
import shutil
import subprocess
import sys
import threading
import time
from collections.abc import Iterator
from contextlib import contextmanager

from .. import deps, paths as repo_paths, system
from . import app, paths, stand_in
from .command import Command
from .stand_in import press_button, wait_control


@contextmanager
def client(profile: str, headless: bool) -> Iterator[stand_in.Running]:
    window = "none" if headless else "foreground"
    command = [str(app.BINARY), "--window", window]
    if headless:
        command += [*app.NO_IMAGES, "--for", "120s"]
    process = subprocess.Popen(
        command,
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        env={**os.environ, "VELLUM_PROFILE": profile},
    )
    running = stand_in.Running(process)
    reader = threading.Thread(target=running.read, daemon=True)
    reader.start()
    try:
        stand_in.wait_tree(running, "start")
        yield running
    finally:
        if process.poll() is None:
            try:
                running.quit()
            except stand_in.StandInError:
                process.kill()
        process.wait()
        reader.join()
        if process.stdout is not None:
            process.stdout.close()
        if headless:
            data = stand_in.data_folder(running)
            if data is not None and data.name == profile:
                shutil.rmtree(data, ignore_errors=True)


def join(host: stand_in.Running, guest: stand_in.Running) -> None:
    press_button(host, "Multiplayer")
    press_button(host, "Host a table")
    wait_control(host, "field", "table name")
    host.act('type field "table name" "Host"')
    host.act('press toggle "Local only"')
    press_button(host, "Host")
    prefix = "Invite code "
    deadline = time.monotonic() + stand_in.START_LIMIT_S
    while True:
        texts = host.tree().named("text")
        invite = next(
            (name[len(prefix) :] for name in texts if name.startswith(prefix)), None
        )
        if invite is not None:
            break
        if time.monotonic() > deadline:
            raise stand_in.StandInError("the host did not show an invite code")
        time.sleep(stand_in.POLL_S)
    if not invite.startswith("vellum-local:"):
        raise stand_in.StandInError("the host did not create a localhost invite")
    press_button(guest, "Multiplayer")
    press_button(guest, "Join a table")
    wait_control(guest, "field", "table name")
    guest.act('type field "table name" "Guest"')
    guest.act(f'type field "invite code" {json.dumps(invite)}')
    press_button(guest, "Join")
    stand_in.wait_tree(guest, "lobby")


def start_and_leave(host: stand_in.Running, guest: stand_in.Running) -> None:
    """Exercise both native sessions and wait for each peer's changes to arrive."""
    for seat in (host, guest):
        press_button(seat, "Change")
        press_button(seat, "Paste decklist")
        wait_control(seat, "field", "deck name")
        seat.act('type field "deck name" "Islands"')
        seat.act('type field "decklist" "60 Island"')
        press_button(seat, "Import")

    press_button(guest, "Ready")
    press_button(host, "Start")
    for seat in (host, guest):
        stand_in.wait_tree(seat, "table")

    # Once the guest leaves, the host can only act on the disconnect notice.
    guest.act("key Cmd+K")
    wait_control(guest, "field", "Search commands")
    guest.act('type field "Search commands" "Leave table"')
    wait_control(guest, "menuitem", "Leave table")
    guest.act("key Enter")
    wait_control(guest, "button", "Join a table")
    press_button(host, "Lobby")
    wait_control(host, "button", "Join a table")


def run(args: argparse.Namespace) -> int:
    if repo_paths.is_agent() and not args.headless:
        print("table-pair: use --headless when running as an agent", file=sys.stderr)
        return 2
    if not args.no_build and app.build() != 0:
        return deps.CANNOT_RUN
    suffix = f"-headless-{os.getpid()}" if args.headless else ""
    try:
        with (
            system.file_lock(paths.cache() / "table-pair.lock", timeout=0),
            client(f"host{suffix}", args.headless) as host,
            client(f"guest{suffix}", args.headless) as guest,
        ):
            join(host, guest)
            print("table-pair: host and guest joined the same local table", flush=True)
            if args.headless:
                start_and_leave(host, guest)
                print("table-pair: both seats started and returned to Multiplayer")
            else:
                while host.process.poll() is None and guest.process.poll() is None:
                    time.sleep(0.1)
            return host.process.poll() or guest.process.poll() or 0
    except (OSError, stand_in.StandInError, system.LockHeld) as error:
        print(f"table-pair: {error}", file=sys.stderr)
        return 1


def arguments(parser: argparse.ArgumentParser) -> None:
    parser.add_argument("--no-build", action="store_true")
    parser.add_argument(
        "--headless",
        action="store_true",
        help="verify both seats can join, start and leave a local table",
    )


COMMANDS = (
    Command(
        "table-pair",
        "opens a host and guest at the same native local table",
        (
            ("just client table-pair", "open the native lobby in two windows"),
            (
                "just client table-pair --headless",
                "verify the native localhost connection",
            ),
        ),
        run,
        arguments,
    ),
)
