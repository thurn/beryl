"""`channel/state.json`: serials, the hold flag, whether public is on, bad commits and history.

`promoted` holds, per platform, the canary serial that public was last promoted from, and
`crashed` the commits Sentry reported a crash for, which promotion never publishes.

Every write is a compare-and-swap on the store's etag, retried a few times, so two publishers
cannot lose each other's update. A serial only rises.
"""

from __future__ import annotations

import json
from contextlib import contextmanager
from datetime import datetime, timedelta
from typing import Any, Callable, Iterator
from uuid import uuid4

from .store import MUST_NOT_EXIST, PreconditionFailed, Store

STATE_KEY = "channel/state.json"
HISTORY_LIMIT = 30
ATTEMPTS = 5
# The state is read through a five-minute cache by clients, so its lifetime says so.
CACHE_CONTROL = "max-age=300"


class Refused(Exception):
    """A publish that must not proceed. The message says why."""


class Conflict(Exception):
    """Every attempt lost the race to another writer."""


def empty() -> dict[str, Any]:
    return {
        "serials": {},
        "hold": {"on": False, "reason": ""},
        "public_on": False,
        "bad": [],
        "history": {},
        "promoted": {},
        "crashed": [],
        "publishing": {},
    }


class ChannelState:
    def __init__(self, store: Store) -> None:
        self.store = store

    def read(self) -> dict[str, Any]:
        found = self.store.get(STATE_KEY)
        if found is None:
            return empty()
        return {**empty(), **json.loads(found[0])}

    def update(self, change: Callable[[dict[str, Any]], None]) -> dict[str, Any]:
        """Applies `change` to the stored state and writes it conditionally, reading again and
        retrying when another writer got in between. Refuses a change that lowers a serial.
        """
        for _ in range(ATTEMPTS):
            found = self.store.get(STATE_KEY)
            if found is None:
                state, tag = empty(), MUST_NOT_EXIST
            else:
                state, tag = {**empty(), **json.loads(found[0])}, found[1]
            before = json.loads(json.dumps(state["serials"]))
            change(state)
            for channel, platforms in before.items():
                for platform, serial in platforms.items():
                    if state["serials"].get(channel, {}).get(platform, 0) < serial:
                        raise ValueError(f"serial of {channel}/{platform} would fall")
            data = json.dumps(state, indent=2, sort_keys=True).encode()
            try:
                self.store.put(
                    STATE_KEY, data, "application/json", CACHE_CONTROL, if_match=tag
                )
            except PreconditionFailed:
                continue
            return state
        raise Conflict(f"{STATE_KEY} changed under {ATTEMPTS} attempts in a row")

    @contextmanager
    def publishing(
        self, channel: str, platform: str, now: datetime
    ) -> Iterator[Callable[[], None]]:
        """Holds a ten-minute lease while writing a channel's manifest and signature."""
        key: str = f"{channel}/{platform}"
        token: str = uuid4().hex
        expires_at: str = (now + timedelta(minutes=10)).isoformat()

        def acquire(state: dict[str, Any]) -> None:
            active = state["publishing"].get(key)
            if (
                active is not None
                and datetime.fromisoformat(active["expires_at"]) > now
            ):
                raise Refused(
                    f"{key} already has a publisher until {active['expires_at']}"
                )
            state["publishing"][key] = {"token": token, "expires_at": expires_at}

        def release(state: dict[str, Any]) -> None:
            active = state["publishing"].get(key)
            if active is not None and active["token"] == token:
                del state["publishing"][key]

        def check_owner() -> None:
            active = self.read()["publishing"].get(key)
            if active is None or active["token"] != token:
                raise Refused(f"{key} publishing lease was replaced")

        self.update(acquire)
        try:
            yield check_owner
        finally:
            self.update(release)

    def next_serial(self, channel: str, platform: str) -> int:
        """Reserves and returns the stored serial plus one, before anything is published."""
        reserved: list[int] = []

        def change(state: dict[str, Any]) -> None:
            platforms = state["serials"].setdefault(channel, {})
            platforms[platform] = platforms.get(platform, 0) + 1
            reserved[:] = [platforms[platform]]

        self.update(change)
        return reserved[0]

    def record_publish(
        self,
        channel: str,
        platform: str,
        serial: int,
        sha: str,
        published_at: str,
        save_format: int,
    ) -> None:
        def change(state: dict[str, Any]) -> None:
            entries = state["history"].setdefault(channel, {}).setdefault(platform, [])
            entries.append(
                {
                    "serial": serial,
                    "sha": sha,
                    "published_at": published_at,
                    "save_format": save_format,
                }
            )
            del entries[:-HISTORY_LIMIT]

        self.update(change)

    def set_hold(self, on: bool, reason: str = "") -> None:
        self.update(lambda s: s.update(hold={"on": on, "reason": reason if on else ""}))

    def set_public(self, on: bool) -> None:
        self.update(lambda s: s.update(public_on=on))

    def mark_bad(self, sha: str) -> None:
        def change(state: dict[str, Any]) -> None:
            if sha not in state["bad"]:
                state["bad"].append(sha)

        self.update(change)
