"""Deleting objects no recent version needs, run after each publish and by
`vl publish retention [--dry-run]`.

Keep the objects needed by the last fourteen history entries per channel and platform, by
current channel manifests and download pointers, and by staged publishes. A version body newer
than the canary's completed serial or the platform's published history also keeps its objects so
an interrupted nightly can resume. Only objects under `versions/`, `files/` and `installers/` are candidates for deletion.

Read every listing and reference before deleting anything. The bucket's state guards the
snapshot against new publishes until deletion finishes.
"""

from __future__ import annotations

import json
from collections.abc import Iterable
from typing import Any, Callable

from . import manifest
from .manifest import PLATFORMS, Manifest, ManifestError
from .r2 import R2Error
from .state import ChannelState, Conflict, Refused
from .store import Store
from .versions import VersionError, latest_key, read_version, version_key

KEEP: int = 14
# Remove the archive before its dependencies so a sweep that stops during deletion cannot
# leave a pruned version available for promotion or rollback.
PREFIXES: tuple[str, ...] = ("versions/", "files/", "installers/")


class RetentionError(Exception):
    """Retention could not finish safely. The message says where it stopped."""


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


def _latest_names(store: Store, key: str, listed: bool) -> set[str]:
    """`installers/<platform>/latest.json` and the installer key its `installer` names."""
    found = store.get(key)
    if found is None:
        if listed:
            raise RetentionError(f"{key} disappeared during retention")
        return set()
    try:
        raw = json.loads(found[0])
        installer = raw["installer"]
    except (ValueError, UnicodeDecodeError, KeyError, TypeError) as e:
        raise RetentionError(f"{key} is unreadable: {e}") from None
    if not isinstance(installer, str):
        raise RetentionError(f"{key} is unreadable: installer is not a key")
    return {key, installer}


def _live_body(store: Store, channel: str, platform: str) -> Manifest | None:
    key = manifest.channel_key(channel, platform)
    found = store.get(key)
    if found is None:
        return None
    try:
        body = manifest.parse(found[0])
        if body.platform != platform:
            raise ManifestError(f"manifest is for {body.platform}, not {platform}")
    except ManifestError as e:
        raise RetentionError(f"{key} is unreadable: {e}") from None
    return body


def plan(store: Store, state: dict[str, Any]) -> list[str]:
    """The keys to delete, in order. Raises `RetentionError` instead of guessing."""
    listings: dict[str, list[str]] = _list_all(store)
    keep: set[str] = set()

    def retain(platform: str, sha: str, hashes: Iterable[str]) -> None:
        key = version_key(platform, sha)
        keep.update((key, key + ".sig"))
        keep.update(f"files/{digest}" for digest in hashes)
        own = f"installers/{platform}/{sha[:12]}/"
        keep.update(k for k in listings["installers/"] if k.startswith(own))

    for entry in state.get("staged", {}).values():
        retain(entry["platform"], entry["sha"], entry["hashes"])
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
        canary = state["history"].get("canary", {}).get(platform, [])
        canary_serial = canary[-1]["serial"] if canary else 0
        folder = f"versions/{platform}/"
        for key in listings["versions/"]:
            if not key.startswith(folder) or not key.endswith(".json"):
                continue
            sha = key[len(folder) : -len(".json")]
            if sha not in published:
                body = _body(store, platform, sha)
                # A promotion can be published after the next canary seed was built.
                if body.serial > canary_serial or body.built_at > newest:
                    recent.add(sha)
        for sha in recent:
            body = _body(store, platform, sha)
            retain(platform, sha, (f.sha256 for f in body.files))
        # An interrupted publish can have written the live manifest before recording history.
        for channel in ("canary", "public"):
            live = _live_body(store, channel, platform)
            if live is not None:
                retain(platform, live.sha, (f.sha256 for f in live.files))
        key = latest_key(platform)
        keep.update(_latest_names(store, key, key in listings["installers/"]))
    doomed = [
        key
        for prefix in PREFIXES
        for key in sorted(listings[prefix])
        if key.startswith(prefix) and key not in keep
    ]
    return doomed


def run(
    store: Store,
    state: ChannelState,
    dry_run: bool = False,
    out: Callable[[str], None] = print,
) -> list[str]:
    """Applies the policy under the sweep guard, or reports a read-only preview."""
    try:
        if dry_run:
            doomed = plan(store, state.read())
            for key in doomed:
                out(f"would delete {key}")
            return doomed

        with state.retaining() as snapshot:
            doomed = plan(store, snapshot)
            for key in doomed:
                store.delete(key)
                out(f"deleted {key}")
            return doomed
    except (Conflict, Refused, OSError, R2Error, ValueError, KeyError, TypeError) as e:
        raise RetentionError(str(e)) from None


def after_publish(
    store: Store, state: ChannelState, out: Callable[[str], None] = print
) -> None:
    """Reports sweep failures without changing the result of a completed publish."""
    try:
        run(store, state, out=out)
    except RetentionError as e:
        out(f"publish retention: stopped: {e}")
