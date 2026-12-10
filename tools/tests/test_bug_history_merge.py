"""The repository's `.gitattributes` lets two branches that each add a `docs/bugs.md` entry
rebase onto each other with no conflict.

Every rules engine fix adds an entry at the top of the bug history. Before the file had a merge
attribute, the second of two such landings stopped at a rebase conflict, and the worker
resolved it by hand and ran the landing gate again."""

from __future__ import annotations

import shutil
import subprocess
from pathlib import Path

ROOT: Path = Path(__file__).resolve().parents[2]

HEADER: str = "# Bug history\n\nNewest first.\n\n"
OLD: str = "- **An old bug.**\n  Its guard.\n"


def git(repo: Path, *args: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        ["git", *args], cwd=repo, capture_output=True, text=True, check=False
    )


def entry(name: str) -> str:
    return f"- **Bug {name}.**\n  Guard {name}.\n\n"


def test_two_new_entries_rebase_with_both_kept(tmp_path: Path) -> None:
    repo = tmp_path
    git(repo, "init", "-q", "-b", "staging")
    git(repo, "config", "user.email", "test@example.com")
    git(repo, "config", "user.name", "Test")
    shutil.copy(ROOT / ".gitattributes", repo / ".gitattributes")
    bugs = repo / "docs" / "bugs.md"
    bugs.parent.mkdir()
    bugs.write_text(HEADER + OLD)
    git(repo, "add", ".")
    git(repo, "commit", "-q", "-m", "base")
    git(repo, "checkout", "-q", "-b", "one")
    bugs.write_text(HEADER + entry("one") + OLD)
    git(repo, "commit", "-q", "-am", "one")
    git(repo, "checkout", "-q", "staging")
    bugs.write_text(HEADER + entry("two") + OLD)
    git(repo, "commit", "-q", "-am", "two")
    git(repo, "checkout", "-q", "one")

    rebase = git(repo, "rebase", "staging")

    assert rebase.returncode == 0, rebase.stdout + rebase.stderr
    assert bugs.read_text() == HEADER + entry("two") + entry("one") + OLD
