"""Download optional script font groups into $VELLUM_CACHE/fonts and copy them to data/fonts/.

Each group in `data/fonts.json` records its upstream release URLs and SHA-256 digests, with
its licence file committed beside the manifest. Downloaded font files live under
`data/fonts/<group>/` (git-ignored) so the static developer binary can register them at
startup; shipped builds receive the same files through the update manifest's optional group
(for example `font-ja`).
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import shutil
import sys
import urllib.request
from pathlib import Path
from typing import cast

from . import paths, scryfall

MANIFEST: Path = paths.REPO / "data" / "fonts.json"
CHUNK_SIZE: int = 1 << 20

Json = dict[str, object]


def cache_dir() -> Path:
    path = paths.cache_root() / "fonts"
    path.mkdir(parents=True, exist_ok=True)
    return path


def sha256_of(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        while chunk := handle.read(CHUNK_SIZE):
            digest.update(chunk)
    return digest.hexdigest()


def download(
    url: str, destination: Path, expected_sha256: str, *, refresh: bool = False
) -> Path:
    """Downloads `url` into `destination`, checking its SHA-256 against `expected_sha256`.

    Reuses an existing file at `destination` when `refresh` is false and its digest matches.
    """
    destination.parent.mkdir(parents=True, exist_ok=True)
    if not refresh and destination.exists():
        if sha256_of(destination) == expected_sha256:
            return destination
    print(f"fonts: downloading {url}", file=sys.stderr)
    partial = destination.with_suffix(f".{os.getpid()}.partial")
    digest = hashlib.sha256()
    request = urllib.request.Request(url, headers={"User-Agent": scryfall.user_agent()})
    try:
        with urllib.request.urlopen(request, timeout=600) as response:
            with partial.open("wb") as out:
                while chunk := response.read(CHUNK_SIZE):
                    digest.update(chunk)
                    out.write(chunk)
        actual = digest.hexdigest()
        if actual != expected_sha256:
            partial.unlink(missing_ok=True)
            raise ValueError(
                f"{destination.name}: SHA-256 mismatch: expected {expected_sha256}, got {actual}"
            )
        partial.replace(destination)
    except BaseException:
        partial.unlink(missing_ok=True)
        raise
    return destination


def install_group(
    group: str,
    *,
    manifest_path: Path = MANIFEST,
    target_root: Path | None = None,
    cache_root: Path | None = None,
    refresh: bool = False,
) -> list[Path]:
    """Downloads every file of `group` into the cache, verifies its SHA-256, and copies it
    into `data/fonts/<group>/` (or `target_root/<group>/`)."""
    manifest = cast(Json, json.loads(manifest_path.read_text(encoding="utf-8")))
    groups = cast(dict[str, Json], manifest["groups"])
    if group not in groups:
        known = ", ".join(sorted(groups))
        raise KeyError(f"unknown font group {group!r} (known: {known})")
    entry = groups[group]
    files = cast(list[Json], entry["files"])
    cache_group = (cache_root if cache_root is not None else cache_dir()) / group
    target_group = (
        target_root if target_root is not None else paths.REPO / "data" / "fonts"
    ) / group
    target_group.mkdir(parents=True, exist_ok=True)
    installed: list[Path] = []
    for file_entry in files:
        name = str(file_entry["name"])
        url = str(file_entry["url"])
        expected = str(file_entry["sha256"]).lower()
        cached = download(url, cache_group / name, expected, refresh=refresh)
        target = target_group / name
        if not target.exists() or sha256_of(target) != expected:
            partial = target.with_suffix(f".{os.getpid()}.partial")
            try:
                shutil.copyfile(cached, partial)
                if sha256_of(partial) != expected:
                    raise ValueError(
                        f"{name}: SHA-256 mismatch while copying from cache"
                    )
                partial.replace(target)
            except BaseException:
                partial.unlink(missing_ok=True)
                raise
        installed.append(target)
    return installed


def run(args: argparse.Namespace) -> int:
    try:
        installed = install_group(args.group, refresh=args.refresh)
    except (KeyError, ValueError, OSError) as error:
        print(f"fonts: {error}", file=sys.stderr)
        return 1
    for path in installed:
        print(path)
    return 0


def register(subparsers: argparse._SubParsersAction[argparse.ArgumentParser]) -> None:
    parser = subparsers.add_parser(
        "fonts",
        help="Download an optional script font group into $VELLUM_CACHE/fonts and data/fonts/",
    )
    parser.add_argument("group", help="Font group name from data/fonts.json (e.g. ja)")
    parser.add_argument(
        "--refresh",
        action="store_true",
        help="Re-download even when the cached file already matches the recorded SHA-256",
    )
    parser.set_defaults(func=run)
