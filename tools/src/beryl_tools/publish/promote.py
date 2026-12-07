"""Moving versions from the canary channel to the public channel, the hold, and `status`.

The canary channel is what the owner's own installs follow; the nightly publishes each night's
`master` there. `promote --due` runs every 30 minutes and publishes to public the newest canary
version that has been on canary for twelve hours, when public is switched on, no hold is set and
Sentry has no issue for that commit. `promote <sha>` is the owner doing the same by hand.

"Newer" is always a higher canary serial than the canary serial that public was last promoted
from (`promoted` in `channel/state.json`). The publisher advances it only after writing the
public manifest, signature and download pointer. Until then, another run can retry the publish.
"""

from __future__ import annotations

from datetime import datetime, timedelta, timezone
from typing import Any, Callable

from . import manifest, retention
from .state import ChannelState
from .store import Store

# Promotion's tests and the command line reach these through this module.
from .versions import (
    Refused,
    Signer,
    latest_key as latest_key,
    publish_body,
    stored_body,
    version_key as versions_key,
)

CANARY: str = "canary"
PUBLIC: str = "public"
CHANNELS: tuple[str, ...] = (CANARY, PUBLIC)
ELIGIBLE_AFTER: timedelta = timedelta(hours=12)
Clock = Callable[[], datetime]
# Whether Sentry has an issue for a commit (None: could not ask), with the reason to print.
CrashCheck = Callable[[str], tuple[bool | None, str]]
Print = Callable[[str], None]


def system_clock() -> datetime:
    return datetime.now(timezone.utc)


def parse_time(stamp: str) -> datetime:
    return datetime.strptime(stamp, "%Y-%m-%dT%H:%M:%SZ").replace(tzinfo=timezone.utc)


def format_time(when: datetime) -> str:
    return when.astimezone(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def _hours(delta: timedelta) -> str:
    return f"{delta.total_seconds() / 3600:.1f} h"


def _history(
    state: dict[str, Any], channel: str, platform: str
) -> list[dict[str, Any]]:
    return state["history"].get(channel, {}).get(platform, [])


def first_published(state: dict[str, Any], platform: str, sha: str) -> datetime | None:
    """When `sha` first reached canary on `platform`. A commit that a rollback published again
    keeps its first time, so it never looks new."""
    times = [
        parse_time(e["published_at"])
        for e in _history(state, CANARY, platform)
        if e["sha"] == sha
    ]
    return min(times) if times else None


def promoted_serial(state: dict[str, Any], platform: str) -> int:
    """The canary serial that public was last promoted from, 0 before the first promotion."""
    return state["promoted"].get(platform, 0)


def pending(state: dict[str, Any], platform: str) -> list[dict[str, Any]]:
    """Canary entries newer than what public was promoted from, oldest first."""
    floor = promoted_serial(state, platform)
    entries = [e for e in _history(state, CANARY, platform) if e["serial"] > floor]
    return sorted(entries, key=lambda e: e["serial"])


def publish_public(
    store: Store,
    state: ChannelState,
    signer: Signer,
    platform: str,
    entry: dict[str, Any],
    body: bytes,
    now: datetime,
    check: Callable[[dict[str, Any]], None],
    out: Print,
) -> int:
    """Publishes the canary `entry` (whose stored manifest is `body`) to public and returns the
    public serial. `check` sees the state inside the compare-and-swap that reserves the serial.
    """
    new = publish_body(
        store,
        state,
        signer,
        PUBLIC,
        platform,
        body,
        now,
        check,
        published_at=format_time(now),
        promoted_from=entry["serial"],
    )
    out(f"{platform}: published {new.sha[:12]} to public as serial {new.serial}")
    return new.serial


def _due_platform(
    store: Store,
    state: ChannelState,
    signer: Signer,
    platform: str,
    now: datetime,
    crash_check: CrashCheck,
    out: Print,
) -> int | None:
    s = state.read()
    waiting = pending(s, platform)
    if not waiting:
        out(f"{platform}: skipped: no canary version is newer than public")
        return None
    ready = [e for e in waiting if now - _first(s, platform, e) >= ELIGIBLE_AFTER]
    if not ready:
        newest = waiting[-1]
        left = ELIGIBLE_AFTER - (now - _first(s, platform, newest))
        out(
            f"{platform}: skipped: {newest['sha'][:12]} has been on canary under twelve hours"
            f" (eligible in {_hours(left)})"
        )
        return None
    entry: dict[str, Any] = ready[-1]
    sha: str = entry["sha"]
    if sha in s["bad"]:
        out(f"{platform}: skipped: {sha[:12]} is in the bad list")
        return None
    if sha in s["crashed"]:
        out(f"{platform}: skipped: Sentry reported a crash for {sha[:12]} earlier")
        return None
    public = _history(s, PUBLIC, platform)
    if public and public[-1]["sha"] == sha:
        out(f"{platform}: skipped: public already holds {sha[:12]}")
        return None
    crashed, why = crash_check(sha)
    if crashed is None:
        out(f"{platform}: skipped this time: {why}")
        return None
    if crashed:
        # Recorded so that a later run never promotes it, even if the issue is deleted.
        def record(st: dict[str, Any]) -> None:
            if sha not in st["crashed"]:
                st["crashed"].append(sha)

        state.update(record)
        out(f"{platform}: skipped: {why}")
        return None
    body = stored_body(store, signer, platform, sha)

    def check(st: dict[str, Any]) -> None:
        if not st["public_on"]:
            raise Refused("public is off")
        if st["hold"]["on"]:
            raise Refused(f"hold is set: {st['hold']['reason']}")
        if sha in st["bad"] or sha in st["crashed"]:
            raise Refused(f"{sha[:12]} was marked bad or crashed")
        if promoted_serial(st, platform) >= entry["serial"]:
            raise Refused(
                f"another run already promoted canary serial {entry['serial']}"
            )

    return publish_public(store, state, signer, platform, entry, body, now, check, out)


def _first(s: dict[str, Any], platform: str, entry: dict[str, Any]) -> datetime:
    return first_published(s, platform, entry["sha"]) or parse_time(
        entry["published_at"]
    )


def due(
    store: Store,
    state: ChannelState,
    signer: Signer,
    clock: Clock,
    crash_check: CrashCheck,
    out: Print = print,
) -> None:
    """`promote --due`: one decision per platform, each printed."""
    s = state.read()
    if not s["public_on"]:
        out("skipped: public is off (`publish public on` switches it on)")
        return
    if s["hold"]["on"]:
        out(f"skipped: hold is set: {s['hold']['reason']}")
        return
    now = clock()
    published = False
    try:
        for platform in manifest.PLATFORMS:
            try:
                serial = _due_platform(
                    store, state, signer, platform, now, crash_check, out
                )
                if serial is not None:
                    published = True
            except Refused as e:
                out(f"{platform}: skipped: {e}")
    finally:
        if published:
            retention.after_publish(store, state, out)


def resolve(s: dict[str, Any], platform: str, sha: str) -> dict[str, Any] | None:
    """The newest canary entry on `platform` whose commit is `sha` or starts with it (seven or
    more digits)."""
    if len(sha) < 7:
        return None
    found = [e for e in _history(s, CANARY, platform) if e["sha"].startswith(sha)]
    if len({e["sha"] for e in found}) != 1:
        return None
    return max(found, key=lambda e: e["serial"])


def promote_now(
    store: Store,
    state: ChannelState,
    signer: Signer,
    sha: str,
    clock: Clock,
    force: bool = False,
    out: Print = print,
) -> list[int]:
    """`promote <sha>`: publishes `sha` to public on every platform whose canary history holds it,
    regardless of age, Sentry and the public switch. Raises `Refused` when no platform's canary
    history holds it, when it is in the bad list, or when a hold is set without `force`.
    """
    s = state.read()
    entries = {p: resolve(s, p, sha) for p in manifest.PLATFORMS}
    found = {p: e for p, e in entries.items() if e is not None}
    if not found:
        raise Refused(f"{sha} is not on canary history for any platform")
    full: str = next(iter(found.values()))["sha"]
    if full in s["bad"]:
        raise Refused(f"{full[:12]} is in the bad list")
    bodies = {p: stored_body(store, signer, p, full) for p in found}
    now = clock()

    def check(st: dict[str, Any]) -> None:
        if st["hold"]["on"] and not force:
            raise Refused(
                f"hold is set: {st['hold']['reason']} (--force publishes anyway)"
            )
        if full in st["bad"]:
            raise Refused(f"{full[:12]} is in the bad list")

    published: list[int] = []
    try:
        for p, e in found.items():
            published.append(
                publish_public(store, state, signer, p, e, bodies[p], now, check, out)
            )
    finally:
        if published:
            retention.after_publish(store, state, out)
    return published


def status_lines(s: dict[str, Any], now: datetime) -> list[str]:
    """`status`: the switch, the hold, each channel's version, and each pending canary entry's
    hours until it is eligible."""
    hold = s["hold"]
    lines = [
        f"public channel: {'on' if s['public_on'] else 'off'}",
        f"hold: on: {hold['reason']}" if hold["on"] else "hold: off",
    ]
    for channel in CHANNELS:
        for platform in manifest.PLATFORMS:
            history = _history(s, channel, platform)
            if not history:
                lines.append(f"{channel} {platform}: nothing published")
                continue
            last = history[-1]
            age = now - parse_time(last["published_at"])
            lines.append(
                f"{channel} {platform}: {last['sha'][:12]} serial {last['serial']},"
                f" {_hours(age)} old"
            )
    for platform in manifest.PLATFORMS:
        for e in pending(s, platform):
            left = ELIGIBLE_AFTER - (now - _first(s, platform, e))
            if e["sha"] in s["bad"]:
                when = "never (bad list)"
            elif e["sha"] in s["crashed"]:
                when = "never (Sentry reported a crash)"
            elif left <= timedelta(0):
                when = "eligible now"
            else:
                when = f"eligible in {_hours(left)}"
            lines.append(
                f"canary {platform} serial {e['serial']} {e['sha'][:12]}: {when}"
            )
    return lines
