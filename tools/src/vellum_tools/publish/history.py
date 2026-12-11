"""`releases.json`: every version the publishing tools have sent out, which the download site's
`releases.html` lists, newest first.

A channel file names only the newest version of each interface major, and an installer folder
holds only its disk image, so neither says what was published before. Each entry says how many
bytes an install of the version published just before downloads to update to it (`download_size`). `release.publish` adds one
entry after it replaces the channel manifest. `vl publish history --rebuild` recovers what a bucket
written before this file existed can still show: each installer folder (its commit prefix, serial,
disk image size and upload time) and each manifest a channel serves now, with its download size
when the manifest before it is archived. A push whose manifest has
since been replaced left nothing behind, so it cannot be recovered.
"""

from __future__ import annotations

import json
import re
from collections.abc import Callable, Iterable
from dataclasses import asdict, dataclass, replace
from datetime import timezone
from email.utils import parsedate_to_datetime
from typing import Any

from . import manifest, patches
from .store import MUST_NOT_EXIST, PreconditionFailed, Store

KEY: str = "releases.json"
FORMAT: int = 1
# The releases page reads the file on every visit, like `latest.json`.
CACHE_CONTROL: str = "public, max-age=300"
INSTALLER: str = "installer"
UPDATE: str = "update"
# How many times `write` rereads the file after another writer changed it under it.
ATTEMPTS: int = 5

_INSTALLER_KEY: re.Pattern[str] = re.compile(
    r"installers/(?P<platform>[a-z0-9-]+)/(?P<sha>[0-9a-f]{12})/(?P<serial>[0-9]+)/[^/]+"
)


class HistoryError(Exception):
    """`releases.json` could not be read or written; the message says why."""


@dataclass(frozen=True)
class Entry:
    """One published version of one platform. A field is None when an entry rebuilt from an
    installer folder cannot know it."""

    serial: int
    platform: str
    # `installer` when the version also went out as a disk image, otherwise `update`.
    kind: str
    # The full commit hash, or its first 12 digits when only an installer folder named it and the
    # local repository does not have the commit.
    commit: str
    # When the manifest was built, in UTC. A rebuilt installer entry has the disk image's upload
    # time instead, a few minutes later.
    built_at: str | None
    interface: tuple[int, int] | None
    save_format: int | None
    # The bytes an install running the version published just before downloads to update to this
    # one, or None when that version's manifest is not archived (`download_size`).
    download: int | None
    # The disk image's bucket key and size in bytes.
    installer: str | None
    installer_size: int | None

    def to_json(self) -> dict[str, Any]:
        out = asdict(self)
        out["interface"] = None if self.interface is None else list(self.interface)
        return out

    @staticmethod
    def from_json(raw: dict[str, Any]) -> Entry:
        interface = raw.get("interface")
        return Entry(
            serial=int(raw["serial"]),
            platform=str(raw["platform"]),
            kind=str(raw["kind"]),
            commit=str(raw["commit"]),
            built_at=raw.get("built_at"),
            interface=None if interface is None else (interface[0], interface[1]),
            save_format=raw.get("save_format"),
            download=raw.get("download"),
            installer=raw.get("installer"),
            installer_size=raw.get("installer_size"),
        )


def download_size(
    store: Store, m: manifest.Manifest, previous: manifest.Manifest | None
) -> int | None:
    """The bytes an install running `previous` downloads to update to `m`, or None without
    `previous`. It counts the files of the group every install has, whose bytes `previous` did not
    list, at the size of what the updater fetches first of those the bucket holds: the patch from
    the file at the same path in `previous`, then the `.zst` copy, then the file itself.
    """
    if previous is None:
        return None
    had = {f.sha256 for f in previous.files}
    before = {f.path: f.sha256 for f in previous.files}
    total = 0
    for f in m.files:
        if f.group != manifest.BASE_GROUP or f.sha256 in had:
            continue
        keys = [f"files/{f.sha256}.zst", f"files/{f.sha256}"]
        if f.path in before:
            keys.insert(0, f"files/{f.sha256}.from-{before[f.path]}")
        stats = (store.stat(key) for key in keys)
        total += next((stat[0] for stat in stats if stat is not None), f.size)
    return total


def from_manifest(
    m: manifest.Manifest,
    download: int | None,
    installer: str | None = None,
    installer_size: int | None = None,
) -> Entry:
    """The entry of a published manifest, with its disk image when it went out as one."""
    return Entry(
        serial=m.serial,
        platform=m.platform,
        kind=INSTALLER if installer else UPDATE,
        commit=m.sha,
        built_at=m.built_at,
        interface=m.interface,
        save_format=m.save_format,
        download=download,
        installer=installer,
        installer_size=installer_size,
    )


def parse(data: bytes) -> list[Entry]:
    try:
        raw = json.loads(data)
        if raw.get("format") != FORMAT:
            raise HistoryError(f"{KEY} has format {raw.get('format')!r}, not {FORMAT}")
        return [Entry.from_json(e) for e in raw["releases"]]
    except (ValueError, KeyError, TypeError, IndexError, AttributeError) as e:
        raise HistoryError(f"{KEY} is not a release history: {e!r}") from None


def to_bytes(entries: Iterable[Entry]) -> bytes:
    ordered = sorted(entries, key=lambda e: (-e.serial, e.platform))
    body = {"format": FORMAT, "releases": [e.to_json() for e in ordered]}
    return (json.dumps(body, indent=2) + "\n").encode()


def read(store: Store) -> tuple[list[Entry], str | None]:
    """The entries and the file's etag, or no entries and None when there is no file yet."""
    found = store.get(KEY)
    if found is None:
        return [], None
    return parse(found[0]), found[1]


def fill(known: Entry, more: Entry) -> Entry:
    """`known` with each field it lacks taken from `more`, an entry of the same version."""
    filled = {
        name: value if value is not None else getattr(more, name)
        for name, value in asdict(known).items()
    }
    filled["interface"] = known.interface or more.interface
    # A 12-digit commit is a prefix that the other entry may know in full.
    if len(more.commit) > len(known.commit) and more.commit.startswith(known.commit):
        filled["commit"] = more.commit
    if filled["installer"] is not None:
        filled["kind"] = INSTALLER
    return replace(known, **filled)


def merge(old: list[Entry], new: list[Entry], replace_existing: bool) -> list[Entry]:
    """`old` with `new` added. An entry of the same platform and serial is replaced when
    `replace_existing` is set; otherwise only the fields it lacks are filled in."""
    by_id = {(e.platform, e.serial): e for e in old}
    for entry in new:
        known = by_id.get((entry.platform, entry.serial))
        if known is None or replace_existing:
            by_id[(entry.platform, entry.serial)] = entry
        else:
            by_id[(entry.platform, entry.serial)] = fill(known, entry)
    return list(by_id.values())


def write(store: Store, new: list[Entry], replace_existing: bool) -> list[Entry]:
    """Merges `new` into the bucket's file, rereading it when another writer changed it between
    the read and the write. Returns every entry. Raises `HistoryError`."""
    for _ in range(ATTEMPTS):
        old, etag = read(store)
        merged = merge(old, new, replace_existing)
        try:
            store.put(
                KEY,
                to_bytes(merged),
                "application/json",
                CACHE_CONTROL,
                if_match=MUST_NOT_EXIST if etag is None else etag,
            )
        except PreconditionFailed:
            continue
        return merged
    raise HistoryError(f"{KEY} kept changing during {ATTEMPTS} attempts to write it")


def record(store: Store, entry: Entry) -> None:
    """Adds the entry of a version just published, replacing any entry of its serial."""
    write(store, [entry], replace_existing=True)


def recover(store: Store, resolve: Callable[[str], str | None]) -> list[Entry]:
    """The entries the bucket can still show without `releases.json`: one per installer folder,
    and one per manifest a channel serves now. `resolve` turns a 12-digit commit prefix into the
    full hash, or returns None when it does not know it."""
    by_id: dict[tuple[str, int], Entry] = {}
    for platform in manifest.PLATFORMS:
        for key in store.list(f"installers/{platform}/"):
            match = _INSTALLER_KEY.fullmatch(key)
            if match is None:
                continue
            stat = store.stat(key)
            size, modified = stat if stat is not None else (None, None)
            entry = Entry(
                serial=int(match["serial"]),
                platform=platform,
                kind=INSTALLER,
                commit=resolve(match["sha"]) or match["sha"],
                built_at=_iso(modified),
                interface=None,
                save_format=None,
                download=None,
                installer=key,
                installer_size=size,
            )
            by_id[(platform, entry.serial)] = entry
        for m in manifest.served(store, "public", platform).values():
            # The manifest's fields are exact, so they win over what an installer folder implies.
            previous = patches.archived_before(store, platform, m.serial)
            exact = from_manifest(m, download_size(store, m, previous))
            folder = by_id.get((platform, m.serial))
            by_id[(platform, m.serial)] = (
                exact if folder is None else fill(exact, folder)
            )
    return list(by_id.values())


def _iso(http_date: str | None) -> str | None:
    """An HTTP `Last-Modified` date as `2026-12-10T14:04:36Z`, or None."""
    if not http_date:
        return None
    try:
        when = parsedate_to_datetime(http_date)
    except (TypeError, ValueError):
        return None
    return when.astimezone(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
