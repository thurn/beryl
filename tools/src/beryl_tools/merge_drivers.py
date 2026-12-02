"""Names the repository's git merge drivers in its config, so that git uses them.

Each driver merges one data file that concurrent changes edit at the same place, where
git's text merge would stop on a conflict: `efficiency_merge.py` for
`data/efficiency-changes.json` and `client/levels_merge.py` for `data/client/levels.json`.
.gitattributes names the driver of each file. Git ignores the `merge=` attribute of a
driver its config does not name and merges the file as text, so a machine where `by` never
ran merges as before.
"""

from __future__ import annotations

import subprocess
import sys
from pathlib import Path

from beryl_tools import efficiency_merge
from beryl_tools.client import levels_merge

# Each driver's name in .gitattributes, its description and its script from the worktree's
# top folder, where git runs merge drivers.
DRIVERS: tuple[tuple[str, str, str], ...] = (
    (
        efficiency_merge.NAME,
        "Efficiency changes (efficiency_merge.py)",
        efficiency_merge.SCRIPT,
    ),
    (levels_merge.NAME, "Client levels counts (levels_merge.py)", levels_merge.SCRIPT),
)


def install(repo: Path) -> None:
    """Names each driver in `repo`'s git config, which every worktree of it shares, unless
    it is there already."""
    python = "python" if sys.platform == "win32" else "python3"

    def git(*args: str) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            ["git", "config", *args],
            cwd=repo,
            capture_output=True,
            text=True,
            check=False,
        )

    for name, description, script in DRIVERS:
        key = f"merge.{name}.driver"
        driver = f"{python} {script} %O %A %B %P"
        if git("--get", key).stdout.strip() == driver:
            continue
        git(f"merge.{name}.name", description)
        git(key, driver)
