"""Deleting objects no recent version needs, run after each publish and by
`by publish retention [--dry-run]`.

An object under `files/`, `versions/` or `installers/` is kept when one of the last fourteen
history entries of either channel needs it: the entry's body under `versions/` and its
signature, every file that
body lists, the entry's installers, and the installer `installers/<platform>/latest.json` names.
A body whose commit is in no history entry and was built after every entry is a publish still in
progress, so it and its files are kept too. Everything else under those three prefixes is deleted.
Nothing outside them, such as `channel/` or `index.html` and its assets, is ever listed or
deleted.

Deleting a file a version still needs would break every install that follows it, so any doubt
stops the run before the first delete: a listing that fails, or a body or `latest.json` that is
missing or unreadable.
"""

from __future__ import annotations

import json
from typing import Any, Callable

from .manifest import PLATFORMS, Manifest
from .store import Store
from .versions import VersionError, read_version

KEEP: int = 14
PREFIXES: tuple[str, ...] = ("files/", "versions/", "installers/")


class RetentionError(Exception):
    """Retention stopped before deleting anything; the message says why."""


def _list_all(store: Store) -> dict[str, list[str]]:
    listings: dict[str, list[str]] = {}
    for prefix in PREFIXES:
        try:
            listings[prefix] = list(store.list(prefix))
        except Exception as e:  # Any failure means the listing may be incomplete.
            raise RetentionError(f"listing {prefix} failed: {e}") from None
    return listings


def _body(store: Store, platform: str, sha: str) -> Manifest:
    try:
        return read_version(store, platform, sha)
    except VersionError as e:
        raise RetentionError(str(e)) from None


def _latest_names(store: Store, platform: str) -> set[str]:
    """`installers/<platform>/latest.json` and the installer key its `installer` names."""
    key = f"installers/{platform}/latest.json"
    found = store.get(key)
    if found is None:
        return set()
    try:
        raw = json.loads(found[0])
        installer = raw["installer"]
    except (ValueError, UnicodeDecodeError, KeyError, TypeError) as e:
        raise RetentionError(f"{key} is unreadable: {e}") from None
    if not isinstance(installer, str):
        raise RetentionError(f"{key} is unreadable: installer is not a key")
    return {key, installer}


def plan(store: Store, state: dict[str, Any]) -> list[str]:
    """The keys to delete, in order. Raises `RetentionError` instead of guessing."""
    listings = _list_all(store)
    keep: set[str] = set()
    for platform in PLATFORMS:
        history = [
            e
            for channel in state["history"].values()
            for e in channel.get(platform, [])
        ]
        recent = {
            e["sha"]
            for channel in state["history"].values()
            for e in channel.get(platform, [])[-KEEP:]
        }
        newest = max((e["published_at"] for e in history), default="")
        published = {e["sha"] for e in history}
        folder = f"versions/{platform}/"
        for key in listings["versions/"]:
            if not key.startswith(folder) or not key.endswith(".json"):
                continue
            sha = key[len(folder) : -len(".json")]
            if sha not in published and _body(store, platform, sha).built_at > newest:
                recent.add(sha)
        for sha in recent:
            body = _body(store, platform, sha)
            keep.add(f"versions/{platform}/{sha}.json")
            keep.add(f"versions/{platform}/{sha}.json.sig")
            keep.update(f"files/{f.sha256}" for f in body.files)
            own = f"installers/{platform}/{sha[:12]}/"
            keep.update(k for k in listings["installers/"] if k.startswith(own))
        keep.update(_latest_names(store, platform))
    doomed = [
        key
        for prefix in PREFIXES
        for key in listings[prefix]
        if key.startswith(prefix) and key not in keep
    ]
    return doomed


def run(
    store: Store,
    state: dict[str, Any],
    dry_run: bool = False,
    out: Callable[[str], None] = print,
) -> list[str]:
    """Deletes what `plan` returns, or with `dry_run` only prints it. Returns the keys."""
    doomed = plan(store, state)
    for key in doomed:
        if dry_run:
            out(f"would delete {key}")
        else:
            store.delete(key)
            out(f"deleted {key}")
    return doomed
