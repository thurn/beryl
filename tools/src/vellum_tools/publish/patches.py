"""Patches from the versions a channel served before: `files/<sha256>.from-<base sha256>`, the zstd
frame that makes a file from the file at the same path in an earlier version (its base).

An installed copy that runs one of those versions holds the base in its store, so the updater
downloads the patch instead of the file's `.zst` copy (`patch` in `vellum_update`). Between two
Windows releases five commits apart, the game library's patch was 3.9 MB where its `.zst` copy
was 25.4 MB. The manifest lists no patch, so a missing one costs only the fallback to the copy.

A channel file names only the newest version, so `publish` also keeps each manifest it publishes
at `manifests/<platform>/<serial>.json`, where a later push finds the versions to patch from.
"""

from __future__ import annotations

import hashlib
import os
import re
from collections.abc import Callable, Iterable
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass
from pathlib import Path

from . import manifest
from .manifest import FileEntry
from .store import Store

# Patches are made from the files of this many of the newest versions published before, so an
# install up to that many versions behind still downloads patches.
BASES: int = 3
# Smaller files are not worth a patch: each is one more request and one more object, to save
# little. The game library and the card store are tens of megabytes.
MIN_SIZE: int = 64 << 10
# zstd level 19, the level `.zst` copies use. Lower levels made the library's patch about twice
# as large (level 17: 7.6 MB, level 12: 8.6 MB, against 4.6 MB from the zstd command line).
LEVEL: int = 19
# At most this many patches are made at once, which holds the memory they take to about 2 GB.
PARALLEL: int = 4
# What a patch's object says it holds, and for how long a client may cache it.
CONTENT_TYPE: str = "application/zstd"
IMMUTABLE: str = "public, max-age=31536000, immutable"  # as `release.IMMUTABLE`

_ARCHIVED: re.Pattern[str] = re.compile(
    r"manifests/[a-z0-9-]+/(?P<serial>[0-9]+)\.json"
)


def archive_key(platform: str, serial: int) -> str:
    return f"manifests/{platform}/{serial}.json"


def archive(store: Store, m: manifest.Manifest, body: bytes) -> None:
    """Keeps the manifest `body` of `m` for later pushes to patch from."""
    store.put(archive_key(m.platform, m.serial), body, "application/json", IMMUTABLE)


def archived_before(
    store: Store, platform: str, serial: int
) -> manifest.Manifest | None:
    """The archived manifest of the version of `platform` published just before `serial`, or None
    when the archive does not hold it readably."""
    keys = [
        (int(match["serial"]), key)
        for key in store.list(f"manifests/{platform}/")
        if (match := _ARCHIVED.fullmatch(key)) and int(match["serial"]) < serial
    ]
    if not keys:
        return None
    found = store.get(max(keys)[1])
    if found is None:
        return None
    try:
        return manifest.parse(found[0])
    except manifest.ManifestError:
        return None


def recent(
    store: Store, platform: str, served: Iterable[manifest.Manifest]
) -> list[manifest.Manifest]:
    """The `BASES` newest versions of `platform` published before: the archived manifests and
    those the channel serves now, which a push from before the archive left only there.
    """
    by_serial = {m.serial: m for m in served}
    keys = [
        (int(match["serial"]), key)
        for key in store.list(f"manifests/{platform}/")
        if (match := _ARCHIVED.fullmatch(key))
    ]
    for serial, key in sorted(keys, reverse=True)[:BASES]:
        if serial in by_serial:
            continue
        found = store.get(key)
        if found is not None:
            try:
                by_serial[serial] = manifest.parse(found[0])
            except manifest.ManifestError:
                continue
    return [by_serial[s] for s in sorted(by_serial, reverse=True)[:BASES]]


@dataclass(frozen=True)
class Wanted:
    """A patch to make: the file `new` from the earlier file `base` at the same path."""

    new: FileEntry
    base: FileEntry

    @property
    def key(self) -> str:
        return f"files/{self.new.sha256}.from-{self.base.sha256}"


def wanted(
    files: Iterable[FileEntry], bases: Iterable[manifest.Manifest]
) -> list[Wanted]:
    """Every patch worth making for `files` from the `bases`: one per file of at least `MIN_SIZE`
    bytes and earlier file at its path with other bytes, also of at least `MIN_SIZE`."""
    found: dict[str, Wanted] = {}
    files = list(files)
    for base in bases:
        by_path = {f.path: f for f in base.files}
        for new in files:
            old = by_path.get(new.path)
            if (
                old is not None
                and old.sha256 != new.sha256
                and min(old.size, new.size) >= MIN_SIZE
            ):
                patch = Wanted(new, old)
                found.setdefault(patch.key, patch)
    return sorted(found.values(), key=lambda w: w.key)


def make(base: bytes, data: bytes) -> bytes:
    """The zstd frame that makes `data` from `base`, as `zstd --patch-from` makes it: `base` is a
    raw content prefix, and the window is the smallest power of two above both sizes, so that
    every byte of `base` stays in reach. The updater refuses a window of twice the larger size or
    more."""
    # Pyre's stubs predate Python 3.14's `compression` module.
    from compression import zstd  # pyre-ignore[21]

    option = zstd.CompressionParameter
    window_log = max(len(base), len(data), 1 << 10).bit_length()
    return zstd.compress(
        data,
        options={option.compression_level: LEVEL, option.window_log: window_log},
        zstd_dict=zstd.ZstdDict(base, is_raw=True).as_prefix,
    )


def base_bytes(store: Store, cache: Path, entry: FileEntry) -> bytes | None:
    """The bytes of the earlier file `entry`, from `cache` or else the bucket, which leaves a
    copy in `cache`. None when neither has bytes of its size and SHA-256."""
    path = cache / entry.sha256
    if path.is_file():
        data = path.read_bytes()
        if hashlib.sha256(data).hexdigest() == entry.sha256:
            return data
    found = store.get(f"files/{entry.sha256}")
    if found is None or hashlib.sha256(found[0]).hexdigest() != entry.sha256:
        return None
    cache.mkdir(parents=True, exist_ok=True)
    path.write_bytes(found[0])
    return found[0]


def put_patches(
    store: Store,
    patches: list[Wanted],
    read: Callable[[FileEntry], bytes],
    cache: Path,
    step: Callable[[str], None],
) -> int:
    """Makes and uploads each patch the bucket does not hold yet, when it is smaller than the
    file's `.zst` copy (or, with no copy, than the file). `read` gives the new file's bytes.
    Reports each patch's size beside the copy's and returns how many were uploaded."""
    todo = [w for w in patches if not store.exists(w.key)]

    def build(w: Wanted) -> tuple[Wanted, bytes | None]:
        base = base_bytes(store, cache, w.base)
        return w, None if base is None else make(base, read(w.new))

    uploaded = 0
    # Each patch of the game library takes about 80 seconds on one core and 440 MB of memory,
    # and zstd releases the interpreter lock while it compresses.
    cores = int(os.environ.get("IGNITE_CORES") or os.cpu_count() or 1)
    workers = max(1, min(len(todo), cores, PARALLEL))
    with ThreadPoolExecutor(max_workers=workers) as pool:
        for w, patch in pool.map(build, todo):
            name = f"{w.new.path} from {w.base.sha256[:12]}"
            if patch is None:
                step(f"patch {name}: the base is not in the bucket")
                continue
            copy = store.stat(f"files/{w.new.sha256}.zst")
            rival = copy[0] if copy is not None else w.new.size
            if len(patch) >= rival:
                step(f"patch {name}: {len(patch)} bytes, not smaller than {rival}")
                continue
            store.put(w.key, patch, CONTENT_TYPE, IMMUTABLE)
            uploaded += 1
            step(f"patch {name}: {len(patch)} bytes (copy {rival})")
    return uploaded
