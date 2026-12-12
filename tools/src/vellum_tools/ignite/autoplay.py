"""List and run reproducible client autoplay checks for Ignite."""

from __future__ import annotations

import json
import os
import re
import secrets
import subprocess
import sys
import time
from collections import deque
from collections.abc import Callable
from concurrent.futures import FIRST_COMPLETED, Future, ThreadPoolExecutor, wait
from pathlib import Path

from .. import paths, system
from . import Listed, Result, listed, report

REGRESSION: str = "client-autoplay"
EXPLORE: str = "client-autoplay-explore"
COMPLETION: str = "client-completion"
# A completion check's candidate-count buckets: the count rounded up to the first of these it
# fits under, or "more" above the last.
BUCKETS: tuple[int, ...] = (3, 7, 15)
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


# Completion checks that find a real defect not yet fixed, each with what it finds. A listed check
# must pass, so the family leaves these out until the fix lands, and the fix removes its entry.
PENDING: dict[str, str] = {}


# The groups that also get a `/reorder` check: an order of items, and a split that arranges
# cards, whose one-row form orders them on the library. The completer drags only where the
# prompt is such an order, so a two-pile arrange group's `/reorder` finishes as its plain check.
REORDERED: tuple[str, ...] = ("order/", "split/arrange/")


def bucket(candidates: int) -> str:
    """The smallest of `BUCKETS` that is at least `candidates`, or `more`."""
    return next((str(b) for b in BUCKETS if candidates <= b), "more")


def completion_checks(
    rows: list[dict[str, object]],
) -> dict[str, tuple[str, int, bool]]:
    """Each completion check's moment, seat and whether it reorders, from the lines of
    `vellum --completion-list`. Moments are grouped by `(shape, purpose, seat, bucket)` and the
    one whose name sorts first is the group's check, `completion/<shape>/<purpose>/<seat>/<bucket>`.
    An `order` group, and a `split/arrange` group (which holds the prompts that order a row of
    cards on the library, such as Doomsday's), also gets `/reorder`, which drags the first item
    last before finishing.
    """
    first: dict[str, tuple[str, int]] = {}
    for row in sorted(rows, key=lambda r: (str(r["name"]), int(str(r["seat"])))):
        key = "/".join(
            [
                str(row["shape"]),
                str(row["purpose"]),
                str(row["seat"]),
                bucket(int(str(row["candidates"]))),
            ]
        )
        first.setdefault(key, (str(row["name"]), int(str(row["seat"]))))
    checks: dict[str, tuple[str, int, bool]] = {}
    for key, (moment, seat) in sorted(first.items()):
        checks[f"{COMPLETION}:completion/{key}"] = (moment, seat, False)
        if key.startswith(REORDERED):
            checks[f"{COMPLETION}:completion/{key}/reorder"] = (moment, seat, True)
    return {check: play for check, play in checks.items() if check not in PENDING}


def completion_rows() -> list[dict[str, object]]:
    done = subprocess.run(
        [str(BINARY), "--completion-list"],
        cwd=paths.REPO / "client",
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        check=False,
    )
    if done.returncode:
        raise SystemExit(
            done.stderr.strip() or f"vellum --completion-list: exit {done.returncode}"
        )
    return [json.loads(line) for line in done.stdout.splitlines() if line.strip()]


def completion_list() -> list[Listed]:
    from .client import cards_by_recording

    cards = cards_by_recording()
    return [
        Listed(check, cards.get(moment, []))
        for check, (moment, _, _) in completion_checks(completion_rows()).items()
    ]


# The seed of a completion run. A scenario run takes no random actions, so it has no effect.
COMPLETION_SEED: int = 1


def run_completion(check: str, wanted: tuple[str, int, bool]) -> Result:
    moment, seat, reorder = wanted
    card, _, scenario = moment.partition("/")
    command = [
        str(BINARY),
        "--autoplay",
        str(COMPLETION_SEED),
        "--scenario",
        f"{card}/{scenario}",
        "--seat",
        str(seat),
        *(["--reorder"] if reorder else []),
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
        return Result(
            check, "fail", f"{output}\nrepeat: vellum {' '.join(command[1:])}"
        )
    return Result(check, "pass")


def run_completions(names: list[str]) -> bool:
    """Plays the named completion checks at the granted core count; returns whether any failed."""
    listed_checks = completion_checks(completion_rows())
    plays: dict[str, tuple[str, int, bool]] = {}
    for name in names:
        if name not in listed_checks:
            raise ValueError(f"unknown completion check: {name}")
        plays[name] = listed_checks[name]
    return run_all(names, lambda name: run_completion(name, plays[name]))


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
    """Return the core count Ignite grants now, or the host CPU count outside Ignite."""
    cores_file = os.environ.get("IGNITE_CORES_FILE")
    if cores_file:
        try:
            return max(1, int(Path(cores_file).read_text(encoding="utf-8").strip()))
        except (OSError, ValueError):
            pass
    return max(1, int(os.environ.get("IGNITE_CORES") or os.cpu_count() or 1))


# How often, in seconds, `run_all` rereads the grant while every running game is unfinished.
GRANT_POLL: float = 1.0


def run_all(
    checks: list[str],
    play: Callable[[str], Result] = run,
    granted: Callable[[], int] = _cores,
    poll: float = GRANT_POLL,
) -> bool:
    """Plays `checks` with as many games at once as Ignite grants cores, and reports each result
    as its game ends. Returns whether any failed.

    The family says `grows = true`, so Ignite raises the grant in `IGNITE_CORES_FILE` as cores
    free up. A pool sized once at the start kept the grant it began with: in a 4-core cloud
    container, a landing gate that started the family while builds held the other cores ran the
    325 pinned games one at a time and was killed at Ignite's 15-minute hang limit, though no
    game hung. So the grant is read again whenever a game ends and every `poll` seconds.
    Reporting in completion order, not list order, means a run that is killed still reports
    every game that finished.

    Each game that ends also prints a line to stderr, which Ignite's supervisor writes to the
    command's output log. Ignite ends a check command as hung when that log has not grown for
    its hang limit (at least 15 minutes), and the results go to a separate file, so a run whose
    games all passed wrote nothing to the log from start to end. Its limit then measured the
    whole run, not one stalled game. In a 4-core cloud container the gate's run of the 325
    pinned games outlasted that limit, and the 63 games it had not yet played were reported
    as hung, though each passed when rerun alone. The line restarts that timer, so only a stretch
    with no game ending, as when every running game waits forever, counts as a hang. Each line
    gives the game's wall time, so the saved output shows which games were slow.
    """
    pending = deque(checks)
    running: set[Future[tuple[Result, float]]] = set()
    failed = False
    ended = 0

    def timed(check: str) -> tuple[Result, float]:
        began = time.monotonic()
        result = play(check)
        return result, time.monotonic() - began

    # The pool makes a thread only when no idle one is free, so it holds about as many threads
    # as the largest grant, not one per check.
    with ThreadPoolExecutor(max_workers=max(1, len(checks))) as pool:
        while pending or running:
            while pending and len(running) < granted():
                running.add(pool.submit(timed, pending.popleft()))
            done, running = wait(running, timeout=poll, return_when=FIRST_COMPLETED)
            for future in done:
                result, seconds = future.result()
                report([result])
                ended += 1
                print(
                    f"{result.check}: {result.outcome} in {seconds:.1f} s "
                    f"({ended} of {len(checks)})",
                    file=sys.stderr,
                    flush=True,
                )
                failed |= result.outcome == "fail"
    return failed


def main(args: list[str]) -> int:
    match args:
        case [family, "list"] if family == REGRESSION:
            listed(pinned())
        case [family, "list"] if family == EXPLORE:
            listed([])
        case [family, "next"] if family == EXPLORE:
            listed(next_checks(paths.cache_root() / "ignite/autoplay.json"))
        case [family, "list"] if family == COMPLETION:
            listed(completion_list())
        case [family, "run", *checks] if family == COMPLETION:
            return int(run_completions(checks))
        case [family, "run", *checks] if family in (REGRESSION, EXPLORE):
            return int(run_all(checks))
        case _:
            print("usage: autoplay <family> list|next|run [checks...]", file=sys.stderr)
            return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
