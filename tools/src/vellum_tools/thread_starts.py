"""The thread-starts check: the client's threads are started through the registry.

`vellum_threads::spawn_named` records each thread's name and join handle, so that a host can list
the threads a library still runs and wait for them before it loads another. A direct
`std::thread::spawn` or `thread::Builder::new` in the client's crates starts a thread that
nothing records.

`data/thread-starts-allowlist.json` lists every file that still starts threads directly, with
how many starts and why. The conversions remove entries, so the list may only shrink: the check
fails on a file with more starts than its entry, and on an entry that is higher than the file's
count or names a file with none. Test code (a `tests` directory, `tests.rs`, and a module after `#[cfg(test)]`) is exempt, and so are scoped threads
(`thread::scope`), which the scope joins before it returns.
"""

from __future__ import annotations

import json
import re
import sys
from pathlib import Path

from . import paths

ALLOWLIST = "data/thread-starts-allowlist.json"
# The crates whose threads the client's close must stop: the client closure.
CRATES = (
    "client/crates/vellum_client",
    "client/crates/vellum_host",
    "client/crates/vellum_assets",
    "client/crates/vellum_render",
    "engine/crates/vellum_art",
    "engine/crates/vellum_session",
    "engine/crates/vellum_table_session",
    "engine/crates/vellum_link",
    "engine/crates/vellum_link_iroh",
    "engine/crates/vellum_search",
)
START: re.Pattern[str] = re.compile(r"\bthread::(?:spawn\s*\(|Builder::new\b)")
WHY = (
    "start threads with `vellum_threads::spawn_named` (`vellum_host::spawn_named` in the "
    f"client), which records them; {ALLOWLIST} lists the starts that predate it and may "
    "only shrink"
)


def starts(root: Path) -> dict[str, int]:
    """The direct thread starts in each in-scope source file under `root`, by path."""
    found: dict[str, int] = {}
    for crate in CRATES:
        for path in sorted((root / crate / "src").rglob("*.rs")):
            rel = path.relative_to(root).as_posix()
            if path.name == "tests.rs" or "tests" in path.relative_to(root).parts:
                continue
            # An inline test module is at the end of its file, after a column-0 attribute.
            text = re.split(
                r"^#\[cfg\(test\)\]", path.read_text(), maxsplit=1, flags=re.M
            )[0]
            count = sum(
                1 for line in text.splitlines() if START.search(line.split("//", 1)[0])
            )
            if count:
                found[rel] = count
    return found


def check(root: Path) -> list[str]:
    allowed: dict[str, dict[str, object]] = json.loads((root / ALLOWLIST).read_text())[
        "files"
    ]
    found: list[str] = []
    have = starts(root)
    for path, count in sorted(have.items()):
        entry = allowed.get(path)
        if entry is None:
            found.append(f"{path}: {count} direct thread start(s): {WHY}")
        elif count > int(str(entry["count"])):
            found.append(
                f"{path}: {count} direct thread starts, up from {entry['count']}: {WHY}"
            )
    for path, entry in sorted(allowed.items()):
        count = have.get(path, 0)
        if count < int(str(entry["count"])):
            found.append(
                f"{ALLOWLIST}: {path} has {count} direct thread starts, below its "
                f"entry's {entry['count']}: lower the count or remove the entry"
            )
    return found


def step(*_args: str) -> int:
    """The `thread-starts` check."""
    found = check(paths.REPO)
    for line in found:
        print(f"thread-starts: {line}")
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(step(*sys.argv[1:]))
