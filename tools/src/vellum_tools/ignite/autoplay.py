"""List and run reproducible client autoplay checks for Ignite."""

from __future__ import annotations

import concurrent.futures
import json
import os
import re
import secrets
import subprocess
import sys
from pathlib import Path

from .. import paths, system
from . import Listed, Result, listed, report

REGRESSION: str = "client-autoplay"
EXPLORE: str = "client-autoplay-explore"
DECKS: tuple[str, ...] = (
    "dimir-hogaak",
    "legacy-omni-aluren",
    "legacy-jeskai-control",
    "legacy-deadguy-ale",
    "legacy-eldrazi-aggro",
    "legacy-lands",
    "legacy-badgermole-elves",
    "legacy-doomsday",
    "forgetful-fish",
)
SEEDS: Path = paths.REPO / "data/client/autoplay-seeds.json"
BINARY: Path = system.exe(paths.REPO / "client/target/debug/vellum")
BATCH: int = 2 * len(DECKS)  # every deck on both seats, once


def name(family: str, seed: int, deck: str, seat: int) -> str:
    return f"{family}:{seed}/{deck}/{seat}"


def pinned() -> list[Listed]:
    entries = json.loads(SEEDS.read_text(encoding="utf-8"))
    return [
        Listed(name(REGRESSION, entry["seed"], entry["deck"], entry["seat"]))
        for entry in entries
    ]


def next_checks(state: Path) -> list[Listed]:
    """Reserve seeds before returning them so interrupted batches are never reused."""
    state.parent.mkdir(parents=True, exist_ok=True)
    with system.file_lock(state.with_suffix(".lock")):
        start = (
            int(json.loads(state.read_text())["next"])
            if state.is_file()
            else (secrets.randbits(32) + 1) * (1 << 24)
        )
        state.write_text(json.dumps({"next": start + BATCH}) + "\n")
    return [
        Listed(name(EXPLORE, start + i, DECKS[(i // 2) % len(DECKS)], i % 2))
        for i in range(BATCH)
    ]


def run(check: str) -> Result:
    match = re.fullmatch(r"(client-autoplay(?:-explore)?):(\d+)/([a-z-]+)/(0|1)", check)
    if not match or match[3] not in DECKS or int(match[2]) >= 2**64:
        raise ValueError(f"invalid autoplay check: {check}")
    command = [
        str(BINARY),
        "--autoplay",
        match[2],
        "--deck",
        match[3],
        "--seat",
        match[4],
    ]
    result = subprocess.run(
        command,
        cwd=paths.REPO / "client",
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        check=False,
    )
    if result.returncode:
        output = (result.stderr + result.stdout).strip()
        return Result(check, "fail", output or f"Command failed: {' '.join(command)}")
    return Result(check, "pass")


def _cores() -> int:
    """Return the core count granted by Ignite, or the host CPU count."""
    cores_file = os.environ.get("IGNITE_CORES_FILE")
    if cores_file:
        try:
            return max(1, int(Path(cores_file).read_text(encoding="utf-8").strip()))
        except (OSError, ValueError):
            pass
    return max(1, int(os.environ.get("IGNITE_CORES") or os.cpu_count() or 1))


def main(args: list[str]) -> int:
    match args:
        case [family, "list"] if family == REGRESSION:
            listed(pinned())
        case [family, "list"] if family == EXPLORE:
            listed([])
        case [family, "next"] if family == EXPLORE:
            listed(next_checks(paths.cache_root() / "ignite/autoplay.json"))
        case [family, "run", *checks] if family in (REGRESSION, EXPLORE):
            failed = False
            with concurrent.futures.ThreadPoolExecutor(max_workers=_cores()) as pool:
                for result in pool.map(run, checks):
                    report([result])
                    if result.outcome == "fail":
                        failed = True
            return int(failed)
        case _:
            print("usage: autoplay <family> list|next|run [checks...]", file=sys.stderr)
            return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
