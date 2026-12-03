"""Moving versions from the canary channel to the public channel, the hold, and `status`.

The canary channel is what the owner's own installs follow; the nightly publishes each night's
`master` there. `promote --due` runs every 30 minutes and publishes to public the newest canary
version that has been on canary for twelve hours, when public is switched on, no hold is set and
Sentry has no issue for that commit. `promote <sha>` is the owner doing the same by hand.

"Newer" is always a higher canary serial than the canary serial that public was last promoted
from (`promoted` in `channel/state.json`). That claim is written in the same compare-and-swap that
reserves the public serial, so two `--due` runs at once publish once: the second finds the claim
taken and skips.
"""

from __future__ import annotations

import json
from dataclasses import dataclass
from datetime import datetime, timedelta, timezone
from typing import Any, Callable

from . import manifest, minisign
from .state import ChannelState
from .store import Store

CANARY: str = "canary"
PUBLIC: str = "public"
CHANNELS: tuple[str, ...] = (CANARY, PUBLIC)
ELIGIBLE_AFTER: timedelta = timedelta(hours=12)
# `latest.json` is read by the download page through the same five-minute cache as the state.
LATEST_CACHE_CONTROL: str = "public, max-age=300"

Clock = Callable[[], datetime]
# Whether Sentry has an issue for a commit (None: could not ask), with the reason to print.
CrashCheck = Callable[[str], tuple[bool | None, str]]
Print = Callable[[str], None]


class Refused(Exception):
    """A promotion that must not happen; the message says why."""


def system_clock() -> datetime:
    return datetime.now(timezone.utc)


def parse_time(stamp: str) -> datetime:
    return datetime.strptime(stamp, "%Y-%m-%dT%H:%M:%SZ").replace(tzinfo=timezone.utc)


def format_time(when: datetime) -> str:
    return when.astimezone(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def _hours(delta: timedelta) -> str:
    return f"{delta.total_seconds() / 3600:.1f} h"


def versions_key(platform: str, sha: str) -> str:
    return f"versions/{platform}/{sha}.json"


def latest_key(platform: str) -> str:
    return f"installers/{platform}/latest.json"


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


@dataclass(frozen=True)
class Signer:
    """Signs manifests with the key at the secrets file's `manifest_key_path`."""

    secret: minisign.SecretKey

    def sign(self, data: bytes, name: str, now: datetime) -> bytes:
        comment = f"timestamp:{int(now.timestamp())}\tfile:{name}"
        return minisign.sign(self.secret, data, comment)

    def verify(self, data: bytes, signature: bytes) -> None:
        """Raises `minisign.FormatError` unless this key signed `data`."""
        minisign.verify(self.secret.public(), data, signature)


def stored_body(store: Store, signer: Signer, platform: str, sha: str) -> bytes:
    """The manifest `sha` was published with: `versions/<platform>/<sha>.json`, or the canary
    channel's manifest when it names `sha` and no stored copy exists. Either must carry this key's
    signature beside it, so the tool never signs a bucket object it did not sign before.
    """
    for key in (versions_key(platform, sha), manifest.channel_key(CANARY, platform)):
        found = store.get(key)
        if found is None:
            continue
        body = found[0]
        if manifest.parse(body).sha != sha:
            continue
        signature = store.get(key + ".sig")
        if signature is None:
            raise Refused(f"{key} has no signature beside it")
        try:
            signer.verify(body, signature[0])
        except minisign.FormatError as e:
            raise Refused(f"{key} does not verify: {e}") from None
        return body
    raise Refused(f"no stored manifest for {sha[:12]} on {platform}")


def write_latest(
    store: Store, platform: str, sha: str, serial: int, out: Print
) -> None:
    """Points the download page at the installer uploaded for `sha`."""
    keys = store.list(f"installers/{platform}/{sha[:12]}/")
    if not keys:
        out(
            f"{platform}: no installer under installers/{platform}/{sha[:12]}/; latest.json unchanged"
        )
        return
    latest = {"platform": platform, "sha": sha, "serial": serial, "installer": keys[0]}
    data = (json.dumps(latest, indent=2) + "\n").encode()
    store.put(latest_key(platform), data, "application/json", LATEST_CACHE_CONTROL)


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
    public serial. `check` sees the state inside the compare-and-swap that reserves the serial and
    claims the canary serial, and raises `Refused` to stop with nothing written."""
    reserved: dict[str, Any] = {}

    def change(s: dict[str, Any]) -> None:
        check(s)
        serials = s["serials"].setdefault(PUBLIC, {})
        serials[platform] = serials.get(platform, 0) + 1
        s["promoted"][platform] = max(promoted_serial(s, platform), entry["serial"])
        reserved.update(serial=serials[platform], bad=list(s["bad"]))

    state.update(change)
    old = manifest.parse(body)
    new = manifest.build(
        serial=reserved["serial"],
        sha=old.sha,
        built_at=old.built_at,
        platform=platform,
        interface=old.interface,
        save_format=old.save_format,
        files=list(old.files),
        bad=reserved["bad"],
    )
    data = manifest.to_bytes(new)
    signature = signer.sign(data, f"{platform}.json", now)
    manifest.publish_to_channel(
        store, state, PUBLIC, platform, data, signature, published_at=format_time(now)
    )
    write_latest(store, platform, new.sha, new.serial, out)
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
) -> None:
    s = state.read()
    waiting = pending(s, platform)
    if not waiting:
        out(f"{platform}: skipped: no canary version is newer than public")
        return
    ready = [e for e in waiting if now - _first(s, platform, e) >= ELIGIBLE_AFTER]
    if not ready:
        newest = waiting[-1]
        left = ELIGIBLE_AFTER - (now - _first(s, platform, newest))
        out(
            f"{platform}: skipped: {newest['sha'][:12]} has been on canary under twelve hours"
            f" (eligible in {_hours(left)})"
        )
        return
    entry: dict[str, Any] = ready[-1]
    sha: str = entry["sha"]
    if sha in s["bad"]:
        out(f"{platform}: skipped: {sha[:12]} is in the bad list")
        return
    if sha in s["crashed"]:
        out(f"{platform}: skipped: Sentry reported a crash for {sha[:12]} earlier")
        return
    public = _history(s, PUBLIC, platform)
    if public and public[-1]["sha"] == sha:
        out(f"{platform}: skipped: public already holds {sha[:12]}")
        return
    crashed, why = crash_check(sha)
    if crashed is None:
        out(f"{platform}: skipped this time: {why}")
        return
    if crashed:
        # Recorded so that a later run never promotes it, even if the issue is deleted.
        def record(st: dict[str, Any]) -> None:
            if sha not in st["crashed"]:
                st["crashed"].append(sha)

        state.update(record)
        out(f"{platform}: skipped: {why}")
        return
    body = stored_body(store, signer, platform, sha)

    def check(st: dict[str, Any]) -> None:
        if not st["public_on"]:
            raise Refused("public is off")
        if st["hold"]["on"]:
            raise Refused(f"hold is set: {st['hold']['reason']}")
        if promoted_serial(st, platform) >= entry["serial"]:
            raise Refused(
                f"another run already promoted canary serial {entry['serial']}"
            )

    publish_public(store, state, signer, platform, entry, body, now, check, out)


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
    for platform in manifest.PLATFORMS:
        try:
            _due_platform(store, state, signer, platform, now, crash_check, out)
        except Refused as e:
            out(f"{platform}: skipped: {e}")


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

    return [
        publish_public(store, state, signer, p, e, bodies[p], now, check, out)
        for p, e in found.items()
    ]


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
