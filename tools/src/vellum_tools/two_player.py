"""The two-player check: rules, search and session code never name the other player of two.

`Seat` has no `opponent` and no `BOTH`. Rules code asks the state who the opponents are, and
the search and session crates do the same. This check refuses the old shortcut names
(`TwoPlayerSeat`, `Seat::BOTH`) and the deleted `two_player` module in the rules, search and
session crates, and says what to ask the state instead.
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

from . import paths

# Where the rules live: the rules' modules, the facade in front of them, which is held as
# they are so that no rule is written there, and the card definitions.
RULES = (
    "engine/crates/vellum_rules/src",
    "engine/crates/vellum_engine/src",
    "engine/crates/vellum_cards/src",
    "engine/crates/vellum_card_shared/src",
    "engine/cards",
)
# The search and session crates are not rules, but they ask the state too: they are scanned
# for the same shortcut names.
ALSO_SCANNED = (
    "engine/crates/vellum_search/src",
    "engine/crates/vellum_session/src",
)
# The facade other crates import the kernel through re-exports the module, and the rules'
# tests set up tables of two.
EXEMPT = ("engine/crates/vellum_engine/src/lib.rs",)
SKIPPED_DIRECTORIES = {"tests"}
NAMED: re.Pattern[str] = re.compile(r"\btwo_player\b|\bTwoPlayerSeat\b|\bSeat::BOTH\b")
ADVICE = (
    "ask the state the question the rule asks: opponents_of, defending_players, "
    'next_player, players_in_turn_order (vellum_kernel\'s contract, "Players")'
)


def exempt(rel: str) -> bool:
    parts = rel.split("/")
    return (
        rel in EXEMPT
        or parts[-1] == "tests.rs"
        or bool(SKIPPED_DIRECTORIES.intersection(parts[:-1]))
    )


def check(root: Path) -> list[str]:
    """Each line of rules, search or session code under `root` that names a two-seat shortcut."""
    found = []
    for directory in (*RULES, *ALSO_SCANNED):
        base = root / directory
        for path in sorted(base.rglob("*.rs")) if base.is_dir() else []:
            rel = path.relative_to(root).as_posix()
            if exempt(rel):
                continue
            for number, line in enumerate(path.read_text().splitlines(), 1):
                if NAMED.search(line):
                    found.append(f"{rel}:{number}: names a two-seat shortcut: {ADVICE}")
    return found


def step(*_args: str) -> int:
    """The `two-player` check."""
    found = check(paths.REPO)
    for line in found:
        print(f"two-player: {line}")
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(step(*sys.argv[1:]))
