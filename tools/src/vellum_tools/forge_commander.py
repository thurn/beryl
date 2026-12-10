"""What the Forge exporter says about Commander games (CR 903) that Forge's GameState can't
take from the scenario's players directly."""

from __future__ import annotations

from typing import cast

JsonObject = dict[str, object]


class CommanderMark:
    """Marks a player's commander in GameState text. GameState designates a commander by an
    `IsCommander` flag on the card wherever it starts, and the flag goes on one card only.
    """

    def __init__(self, commander: str | None) -> None:
        self.pending = commander

    def mark(self, text: str, name: str | None = None) -> str:
        """`text`, a card or permanent line of the card `name` (default `text`), flagged as the
        commander if it is the commander and no earlier card was."""
        if self.pending is not None and (name or text) == self.pending:
            self.pending = None
            return f"{text}|IsCommander"
        return text


def commander_setup(setup: JsonObject) -> JsonObject | None:
    """What GameState cannot say about a Commander game: how many times each seat has cast its
    commander (`casts`, by seat, which sets the tax of CR 903.8) and the combat damage dealt to
    each player by each seat's commander (`damage`, as `[victim, commander, amount]`).
    """
    if setup.get("format") != "Commander":
        return None
    players = cast(list[JsonObject], setup["players"])
    damage = [
        [victim, cast(int, dealt["commander"]), cast(int, dealt["damage"])]
        for victim, player in enumerate(players)
        for dealt in cast(list[JsonObject], player.get("commander_damage", []))
    ]
    return {
        "casts": [cast(int, p.get("commander_casts", 0)) for p in players],
        "damage": damage,
    }
