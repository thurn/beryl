"""The names the oracle exporters read from a scenario dump: the cards each scenario names, and
the Oracle text and toughness of the tokens they create."""

from __future__ import annotations

from collections.abc import Iterable
from typing import cast

Json = dict[str, object]


def token_combat_facts(tokens: Iterable[Json]) -> dict[str, tuple[str, str]]:
    """Oracle text and toughness when the linked printings of a token name agree."""
    by_name: dict[str, set[tuple[str, str]]] = {}
    for token in tokens:
        for face in cast(list[Json], token["faces"]):
            name = cast(str, face["name"])
            text = cast(str, face.get("oracle_text", ""))
            toughness = cast(str, face.get("toughness", ""))
            by_name.setdefault(name, set()).add((text, toughness))
    return {
        name: next(iter(facts)) for name, facts in by_name.items() if len(facts) == 1
    }


def named_cards(entries: Iterable[Json]) -> list[str]:
    """The distinct card names the oracle exporters need, including cards in starting zones."""
    names: set[str] = set()
    for e in entries:
        names.update(cast(Json, e.get("cards", {})))
        for setup in cast(
            list[Json], cast(Json, e.get("setup", {})).get("players", [])
        ):
            for zone in ("hand", "graveyard", "exile", "library"):
                names.update(cast(list[str], setup.get(zone, [])))
            names.update(
                cast(str, permanent["card"])
                for permanent in cast(list[Json], setup.get("battlefield", []))
            )
    return sorted(names)
