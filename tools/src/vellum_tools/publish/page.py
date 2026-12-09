"""Upload the static download page under `data/site/` to the bucket root."""

from __future__ import annotations

from pathlib import Path
from typing import Callable

from ..paths import REPO
from .store import Store

SITE_DIR: Path = REPO / "data" / "site"
CACHE_CONTROL: str = "public, max-age=300"

CONTENT_TYPES: dict[str, str] = {
    ".html": "text/html; charset=utf-8",
    ".css": "text/css; charset=utf-8",
    ".js": "application/javascript; charset=utf-8",
}

Print = Callable[[str], None]


def content_type_for(path: Path) -> str:
    """Returns the HTTP Content-Type for a static site file."""
    found = CONTENT_TYPES.get(path.suffix.lower())
    if found is None:
        raise ValueError(f"unsupported site file extension: {path.name}")
    return found


def site_files(site_dir: Path = SITE_DIR) -> list[tuple[str, Path, str]]:
    """Lists `(key, path, content_type)` for every file under `site_dir`."""
    if not site_dir.is_dir():
        raise FileNotFoundError(f"site directory does not exist: {site_dir}")
    entries: list[tuple[str, Path, str]] = []
    for path in sorted(p for p in site_dir.rglob("*") if p.is_file()):
        key = path.relative_to(site_dir).as_posix()
        entries.append((key, path, content_type_for(path)))
    return entries


def publish_page(
    store: Store | None,
    *,
    dry_run: bool = False,
    site_dir: Path = SITE_DIR,
    out: Print = print,
) -> list[tuple[str, int, str]]:
    """Uploads each file in `site_dir` to the bucket root, or prints keys and sizes on `--dry-run`."""
    uploaded: list[tuple[str, int, str]] = []
    for key, path, content_type in site_files(site_dir):
        data = path.read_bytes()
        size = len(data)
        if dry_run:
            out(f"{key} ({size} bytes, {content_type})")
        else:
            if store is None:
                raise ValueError("store is required when dry_run is False")
            store.put(key, data, content_type, CACHE_CONTROL)
            out(f"uploaded {key} ({size} bytes)")
        uploaded.append((key, size, content_type))
    return uploaded
