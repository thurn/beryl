"""Where The client's files are."""

from __future__ import annotations

import hashlib
from pathlib import Path

from .. import paths

# Where Cargo runs for the client's Cargo workspace, with its lock file, Cargo configuration and
# build directory. Its root manifest is the checkout's `Cargo.toml`, one level up.
WORKSPACE: Path = paths.REPO / "client"
DATA: Path = paths.REPO / "data" / "client"
FIXTURE_DEFINITIONS = "data/client/fixtures.json"


def cache() -> Path:
    """The client's part of the per-machine cache, `$VELLUM_CACHE/b3d`."""
    path = paths.cache_root() / "b3d"
    path.mkdir(parents=True, exist_ok=True)
    return path


def build_lock() -> Path:
    """The lock under which one build at a time runs in this checkout's the client build
    directory (`cargo.build`). It lives in the cache, named for the workspace's path, so that it
    adds no file to the checkout."""
    digest = hashlib.sha256(str(WORKSPACE.resolve()).encode()).hexdigest()[:16]
    return cache() / f"build-{digest}.lock"
