"""`channel/state.json`: serials, the hold flag, whether public is on, bad commits and history.

`promoted` holds, per platform, the canary serial that public was last promoted from, and
`crashed` the commits Sentry reported a crash for, which promotion never publishes.

Staged publishes register the objects they need before using them. A retention sweep acquires
its guard and takes a snapshot of those registrations in the same state write.

Every write is a compare-and-swap on the store's etag, retried a few times, so two publishers
cannot lose each other's update. A serial only rises.
"""

from __future__ import annotations

import json
from collections.abc import Iterable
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


class PublishLease:
    def __init__(self, state: ChannelState, key: str, token: str) -> None:
        self.state = state
        self.key = key
        self.token = token

    def _check(self, state: dict[str, Any]) -> None:
        active = state["publishing"].get(self.key)
        if active is None or active["token"] != self.token:
            raise Refused(f"{self.key} publishing lease was replaced")

    def check(self) -> None:
        self._check(self.state.read())

    def update(self, change: Callable[[dict[str, Any]], None]) -> dict[str, Any]:
        """Checks ownership inside the same state write, including on a CAS retry."""

        def owned(state: dict[str, Any]) -> None:
            self._check(state)
            change(state)

        return self.state.update(owned)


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
        "staged": {},
        "retaining": None,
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
    ) -> Iterator[PublishLease]:
        """Holds a ten-minute lease while writing and recording a channel update."""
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

        self.update(acquire)
        try:
            yield PublishLease(self, key, token)
        finally:
            self.update(release)

    @contextmanager
    def protect(self, platform: str, sha: str, hashes: Iterable[str]) -> Iterator[None]:
        """Registers the objects a publisher will use, starting before its first upload."""
        token: str = uuid4().hex
        entry: dict[str, str | list[str]] = {
            "platform": platform,
            "sha": sha,
            "hashes": sorted(set(hashes)),
        }

        def register(state: dict[str, Any]) -> None:
            if state["retaining"] is not None:
                raise Refused("retention is sweeping the releases bucket; try again")
            state["staged"][token] = entry

        def unregister(state: dict[str, Any]) -> None:
            state["staged"].pop(token)

        self.update(register)
        try:
            yield
        finally:
            self.update(unregister)

    @contextmanager
    def retaining(self) -> Iterator[dict[str, Any]]:
        """Takes the sweep's snapshot and excludes new publishers until deletion ends.

        Existing publishers can finish. Their objects stay protected by this snapshot even
        if they unregister during the sweep. The guard cannot expire while a delete may
        still be running.
        """
        token: str = uuid4().hex

        def acquire(state: dict[str, Any]) -> None:
            if state["retaining"] is not None:
                raise Refused("another retention sweep is guarding the releases bucket")
            state["retaining"] = token

        def release(state: dict[str, Any]) -> None:
            if state["retaining"] == token:
                state["retaining"] = None

        snapshot = self.update(acquire)
        try:
            yield snapshot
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
        *,
        lease: PublishLease | None = None,
        promoted_from: int | None = None,
    ) -> None:
        """Records completion after the channel objects and the public pointer are written."""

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
            if promoted_from is not None:
                promoted = state["promoted"]
                promoted[platform] = max(promoted.get(platform, 0), promoted_from)

        update = self.update if lease is None else lease.update
        update(change)

    def set_hold(self, on: bool, reason: str = "") -> None:
        self.update(lambda s: s.update(hold={"on": on, "reason": reason if on else ""}))

    def set_public(self, on: bool) -> None:
        self.update(lambda s: s.update(public_on=on))

    def mark_bad(self, sha: str) -> None:
        def change(state: dict[str, Any]) -> None:
            if sha not in state["bad"]:
                state["bad"].append(sha)

        self.update(change)
